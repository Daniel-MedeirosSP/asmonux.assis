use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileActivity {
    pub opened: Vec<String>,
    pub modified: Vec<String>,
    pub consumed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractionLogEntry {
    pub timestamp: DateTime<Utc>,
    pub intent: String,
    pub user_input: String,
    pub assistant_response: String,
    pub llm_state: String,
    pub avatar_mood: String,
    pub latency_ms: u64,
    pub files: FileActivity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorLogEntry {
    pub timestamp: DateTime<Utc>,
    pub failed_action: String,
    pub module: String,
    pub error_code: String,
    pub details: String,
}

enum InteractionCommand {
    Write(InteractionLogEntry),
    Flush(oneshot::Sender<()>),
}

enum ErrorCommand {
    Write(ErrorLogEntry),
    Flush(oneshot::Sender<()>),
}

/// Parallel dual-channel logger writing strictly separated `.txt` files:
/// - `interactions.txt` via Worker 1, which also writes the human-readable daily log
///   `daily/AAAA-MM-DD.txt` (one line per action: data hora - ação - prompt - resultado)
/// - `errors.txt` via Worker 2
#[derive(Clone)]
pub struct DualAsyncLogger {
    interactions_tx: mpsc::UnboundedSender<InteractionCommand>,
    errors_tx: mpsc::UnboundedSender<ErrorCommand>,
    interactions_path: PathBuf,
    errors_path: PathBuf,
    daily_dir: PathBuf,
}

impl DualAsyncLogger {
    pub fn spawn(logs_dir: impl AsRef<Path>) -> std::io::Result<Self> {
        let dir = logs_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;

        let interactions_path = dir.join("interactions.txt");
        let errors_path = dir.join("errors.txt");
        let daily_dir = dir.join("daily");
        fs::create_dir_all(&daily_dir)?;

        if !interactions_path.exists() {
            fs::write(&interactions_path, "")?;
        }
        if !errors_path.exists() {
            fs::write(&errors_path, "")?;
        }

        let (interactions_tx, mut interactions_rx) = mpsc::unbounded_channel::<InteractionCommand>();
        let (errors_tx, mut errors_rx) = mpsc::unbounded_channel::<ErrorCommand>();

        let i_path = interactions_path.clone();
        let d_dir = daily_dir.clone();
        tokio::spawn(async move {
            while let Some(cmd) = interactions_rx.recv().await {
                match cmd {
                    InteractionCommand::Write(entry) => {
                        append_line(&i_path, &format_interaction_line(&entry));
                        append_line(&d_dir.join(daily_file_name(&entry.timestamp)), &format_daily_line(&entry));
                    }
                    InteractionCommand::Flush(ack) => {
                        let _ = ack.send(());
                    }
                }
            }
        });

        let e_path = errors_path.clone();
        tokio::spawn(async move {
            while let Some(cmd) = errors_rx.recv().await {
                match cmd {
                    ErrorCommand::Write(entry) => {
                        let formatted = format_error_line(&entry);
                        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&e_path) {
                            let _ = file.write_all(formatted.as_bytes());
                            let _ = file.flush();
                        }
                    }
                    ErrorCommand::Flush(ack) => {
                        let _ = ack.send(());
                    }
                }
            }
        });

        Ok(Self {
            interactions_tx,
            errors_tx,
            interactions_path,
            errors_path,
            daily_dir,
        })
    }

    /// Daily log of the given day (local date), e.g. `logs/daily/2026-12-08.txt`.
    pub fn daily_path(&self, day: &DateTime<Utc>) -> PathBuf {
        self.daily_dir.join(daily_file_name(day))
    }

    pub async fn read_daily_tail(&self, max_lines: usize) -> (PathBuf, Vec<String>) {
        self.flush().await;
        let path = self.daily_path(&Utc::now());
        let lines = read_tail(&path, max_lines);
        (path, lines)
    }

    pub fn interactions_path(&self) -> &Path {
        &self.interactions_path
    }

    pub fn errors_path(&self) -> &Path {
        &self.errors_path
    }

    pub fn log_interaction(&self, entry: InteractionLogEntry) {
        let _ = self.interactions_tx.send(InteractionCommand::Write(entry));
    }

    pub fn log_error(&self, entry: ErrorLogEntry) {
        let _ = self.errors_tx.send(ErrorCommand::Write(entry));
    }

    pub async fn flush(&self) {
        let (i_ack_tx, i_ack_rx) = oneshot::channel();
        let (e_ack_tx, e_ack_rx) = oneshot::channel();
        let _ = self.interactions_tx.send(InteractionCommand::Flush(i_ack_tx));
        let _ = self.errors_tx.send(ErrorCommand::Flush(e_ack_tx));
        let _ = tokio::join!(i_ack_rx, e_ack_rx);
    }

    pub async fn read_interactions_tail(&self, max_lines: usize) -> Vec<String> {
        self.flush().await;
        read_tail(&self.interactions_path, max_lines)
    }

    pub async fn read_errors_tail(&self, max_lines: usize) -> Vec<String> {
        self.flush().await;
        read_tail(&self.errors_path, max_lines)
    }
}

fn append_line(path: &Path, line: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
        let _ = file.flush();
    }
}

/// One file per local day, so the log rolls over at midnight on its own.
pub fn daily_file_name(ts: &DateTime<Utc>) -> String {
    format!("{}.txt", ts.with_timezone(&Local).format("%Y-%m-%d"))
}

/// Readable name of what was done, from the routing intent.
pub fn action_label(intent: &str) -> String {
    match intent {
        "system_telemetry" => "Consultar sistema",
        "open_target" => "Abrir aplicativo/arquivo",
        "close_app" => "Fechar aplicativo",
        "web_search_prompt" => "Pedir pesquisa web",
        "web_search_executed" => "Pesquisar na web",
        "list_open_windows" => "Listar apps abertos",
        "query_file_memory" => "Consultar memória de arquivos",
        "collect_and_mermaid" | "collect_mermaid" => "Gerar diagrama",
        "export_mermaid" => "Exportar diagrama",
        "terminal_command" => "Pedir comando no terminal",
        "terminal_executed" => "Executar no terminal",
        "conversational_llm" => "Conversar",
        "office_read" => "Ler documento",
        "office_write" => "Criar documento",
        "quick_mem" => "Ver memória",
        "quick_cpu" => "Ver CPU",
        "quick_ar" => "Ver apps em execução",
        other => return other.replace('_', " "),
    }
    .to_string()
}

/// Field of the daily log: a single line, without the " - " separator, shortened when long.
fn daily_field(value: &str, max_chars: usize) -> String {
    let flat = value
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
        .replace(" - ", " – ");
    if flat.is_empty() {
        return "-".to_string();
    }
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let cut: String = flat.chars().take(max_chars - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

/// `2026-12-08 11:54:03 - ação: Abrir aplicativo/arquivo - prompt: abra a calculadora - resultado: Abrindo Calculadora.`
pub fn format_daily_line(entry: &InteractionLogEntry) -> String {
    format!(
        "{} - ação: {} - prompt: {} - resultado: {}\n",
        entry.timestamp.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S"),
        action_label(&entry.intent),
        daily_field(&entry.user_input, 200),
        daily_field(&entry.assistant_response, 300),
    )
}

fn sanitize_field(value: &str) -> String {
    value.replace('\r', " ").replace('\n', "\\n").replace(" | ", " / ")
}

fn join_files(items: &[String]) -> String {
    if items.is_empty() {
        "-".to_string()
    } else {
        items
            .iter()
            .map(|s| sanitize_field(s))
            .collect::<Vec<_>>()
            .join(";")
    }
}

pub fn format_interaction_line(entry: &InteractionLogEntry) -> String {
    format!(
        "[{}] INTENT={} | LLM={} | MOOD={} | LATENCY_MS={} | OPENED={} | MODIFIED={} | CONSUMED={} | USER={} | ASSISTANT={}\n",
        entry.timestamp.to_rfc3339(),
        sanitize_field(&entry.intent),
        sanitize_field(&entry.llm_state),
        sanitize_field(&entry.avatar_mood),
        entry.latency_ms,
        join_files(&entry.files.opened),
        join_files(&entry.files.modified),
        join_files(&entry.files.consumed),
        sanitize_field(&entry.user_input),
        sanitize_field(&entry.assistant_response),
    )
}

pub fn format_error_line(entry: &ErrorLogEntry) -> String {
    format!(
        "[{}] MODULE={} | CODE={} | FAILED_ACTION={} | DETAILS={}\n",
        entry.timestamp.to_rfc3339(),
        sanitize_field(&entry.module),
        sanitize_field(&entry.error_code),
        sanitize_field(&entry.failed_action),
        sanitize_field(&entry.details),
    )
}

/// Lê só o final do arquivo (não o log inteiro) e devolve as últimas `max_lines` linhas.
fn read_tail(path: &Path, max_lines: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL_WINDOW: u64 = 256 * 1024;
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(TAIL_WINDOW);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let content = String::from_utf8_lossy(&bytes);
    // Se começamos no meio do arquivo, a primeira linha pode estar cortada.
    let content = if start > 0 {
        content.split_once('\n').map(|(_, rest)| rest).unwrap_or("")
    } else {
        &content
    };
    let lines: Vec<String> = content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.to_string())
        .collect();
    if lines.len() <= max_lines {
        lines
    } else {
        lines[lines.len() - max_lines..].to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn parallel_logs_stay_strictly_separated_and_track_files() {
        let dir = tempdir().unwrap();
        let logger = DualAsyncLogger::spawn(dir.path()).unwrap();

        let l1 = logger.clone();
        let l2 = logger.clone();

        let h1 = tokio::spawn(async move {
            for idx in 0..25 {
                l1.log_interaction(InteractionLogEntry {
                    timestamp: Utc::now(),
                    intent: "office_open".to_string(),
                    user_input: format!("abrir planilha {}", idx),
                    assistant_response: format!("Planilha {} aberta", idx),
                    llm_state: "off".to_string(),
                    avatar_mood: "smile".to_string(),
                    latency_ms: 42,
                    files: FileActivity {
                        opened: vec![format!("planilha_{}.xlsx", idx)],
                        modified: vec![format!("relatorio_{}.docx", idx)],
                        consumed: vec![format!("dados_{}.csv", idx)],
                    },
                });
            }
        });

        let h2 = tokio::spawn(async move {
            for idx in 0..15 {
                l2.log_error(ErrorLogEntry {
                    timestamp: Utc::now(),
                    failed_action: format!("abrir_site_bloqueado_{}", idx),
                    module: "web_guard".to_string(),
                    error_code: "POLICY_BLOCK".to_string(),
                    details: "Dominio bloqueado pela politica de seguranca".to_string(),
                });
            }
        });

        let _ = tokio::join!(h1, h2);
        logger.flush().await;

        let interactions_raw = fs::read_to_string(logger.interactions_path()).unwrap();
        let errors_raw = fs::read_to_string(logger.errors_path()).unwrap();

        assert_eq!(interactions_raw.lines().count(), 25);
        assert_eq!(errors_raw.lines().count(), 15);
        assert!(interactions_raw.contains("OPENED=planilha_24.xlsx"));
        assert!(interactions_raw.contains("MODIFIED=relatorio_24.docx"));
        assert!(interactions_raw.contains("CONSUMED=dados_24.csv"));
        assert!(!interactions_raw.contains("POLICY_BLOCK"));
        assert!(!errors_raw.contains("planilha_0.xlsx"));
        assert!(errors_raw.contains("FAILED_ACTION=abrir_site_bloqueado_14"));

        // Cada interação também vai para o log do dia; erros não.
        let daily_raw = fs::read_to_string(logger.daily_path(&Utc::now())).unwrap();
        assert_eq!(daily_raw.lines().count(), 25);
        assert!(!daily_raw.contains("abrir_site_bloqueado"));
    }

    #[test]
    fn daily_line_is_datetime_action_prompt_result_on_one_line() {
        let ts = DateTime::parse_from_rfc3339("2026-12-08T14:54:03Z").unwrap().with_timezone(&Utc);
        let entry = InteractionLogEntry {
            timestamp: ts,
            intent: "open_target".to_string(),
            user_input: "abra a calculadora".to_string(),
            assistant_response: "Abrindo Calculadora.\nPronto - já está aberta".to_string(),
            llm_state: "off".to_string(),
            avatar_mood: "smile".to_string(),
            latency_ms: 120,
            files: FileActivity::default(),
        };
        let local = ts.with_timezone(&Local);
        assert_eq!(
            format_daily_line(&entry),
            format!(
                "{} - ação: Abrir aplicativo/arquivo - prompt: abra a calculadora - resultado: Abrindo Calculadora. · Pronto – já está aberta\n",
                local.format("%Y-%m-%d %H:%M:%S")
            )
        );
        assert_eq!(daily_file_name(&ts), format!("{}.txt", local.format("%Y-%m-%d")));
        assert_eq!(action_label("quick_cpu"), "Ver CPU");
        assert_eq!(action_label("nova_acao"), "nova acao");
    }

    #[test]
    fn daily_fields_are_shortened_and_never_empty() {
        let long = "a".repeat(400);
        let field = daily_field(&long, 300);
        assert_eq!(field.chars().count(), 300);
        assert!(field.ends_with('…'));
        assert_eq!(daily_field("  \n ", 10), "-");
    }
}
