use crate::connectors::apps::extract_website_open_request;
use crate::connectors::asmonux::AsmonuxAction;
use crate::connectors::calendar::CalendarAction;
use crate::connectors::notifications::parse_os_notification_command;
use crate::connectors::office::{parse_create_document_command, CreateDocumentSpec};
use crate::connectors::timers::{classify_timer_action, TimerAction};
use crate::math_eval::try_evaluate_math_batch;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FastIntent {
    SystemTelemetry,
    CurrentDateTime,
    Timer { action: TimerAction },
    OsNotification { title: String, message: String },
    CreateDocument { spec: CreateDocumentSpec },
    OpenWebsite { url: String, browser: Option<String> },
    MathCalculation { expression: String },
    Calendar { action: CalendarAction },
    Asmonux { action: AsmonuxAction },
    OpenDefaultBrowser,
    OpenTarget { target: String },
    CloseApp { target: String },
    WebSearchPrompt { query: String },
    ListOpenWindows,
    ListInstalledApps,
    DetectSystemAndApps { refresh: bool, filter: Option<String> },
    QueryFileMemory { query: String },
    CollectAndMermaid { url: Option<String>, use_active_tab: bool },
    TerminalCommand { command: String },
    ConversationalLlm,
}

/// Deterministic fast-intent classifier (< 10ms) that routes latency-critical actions
/// without waiting for LLM boot/generation, guaranteeing SLA <= 5s.
pub fn classify_intent(input: &str) -> FastIntent {
    let trimmed = input.trim();
    let lower = trimmed.to_lowercase();

    // 0. Close a running app ("feche o Excel"): starts with the verb, so it can't clash with the rest.
    if let Some(target) = verb_request(trimmed, CLOSE_VERBS) {
        return FastIntent::CloseApp { target };
    }

    // 0b. Instant offline math calculation (single or batch: "2+2", "2+2; 15*4", "soma 10 e 20", "15% de 200")
    if try_evaluate_math_batch(trimmed).is_some() {
        return FastIntent::MathCalculation {
            expression: trimmed.to_string(),
        };
    }

    // 0b1. Current date/time ("que horas são?", "que dia é hoje?", "hora atual")
    if is_datetime_query(&lower) {
        return FastIntent::CurrentDateTime;
    }

    // 0b1a. Explicit OS desktop notification ("enviar aviso para o sistema: ...", "notificar o sistema: ...")
    if let Some((title, message)) = parse_os_notification_command(trimmed, &lower) {
        return FastIntent::OsNotification { title, message };
    }

    // 0b1b. Countdown timers and alarms ("alarme para 10 minutos", "me avise em 5 min", "cancelar alarme")
    if let Some(action) = classify_timer_action(trimmed, &lower) {
        return FastIntent::Timer { action };
    }

    // 0b1c. Create real documents (.docx, .xlsx, .pptx, .md, .txt)
    if let Some(spec) = parse_create_document_command(trimmed, &lower) {
        return FastIntent::CreateDocument { spec };
    }

    // 0b1d. Direct website / URL opening ("www.uol.com.br", "uol.com.br", "abra o site github.com", "ir para youtube.com")
    if let Some((url, browser)) = extract_website_open_request(trimmed) {
        return FastIntent::OpenWebsite { url, browser };
    }

    // 0b2. Calendar actions (open calendar, add appointment, list appointments)
    if let Some(action) = classify_calendar_action(trimmed, &lower) {
        return FastIntent::Calendar { action };
    }

    // 0c. Native Asmonux ecosystem actions (PZZ Tools, envars GUI/TUI, Painel do Hermes, Asmosys, hwcheck, status)
    if let Some(action) = classify_asmonux_action(&lower) {
        return FastIntent::Asmonux { action };
    }

    // 1. Collect page / Top 10 / Mermaid diagram
    if contains_any(
        &lower,
        &[
            "mermaid",
            "diagrama",
            "fluxograma",
            "grafico da pagina",
            "gráfico da página",
            "coletar pagina",
            "coletar página",
            "top 10",
            "aba aberta",
        ],
    ) {
        let url = extract_http_url(trimmed);
        return FastIntent::CollectAndMermaid {
            use_active_tab: url.is_none(),
            url,
        };
    }

    // 2. System Telemetry (RAM / CPU / Memory)
    if contains_any(
        &lower,
        &[
            "consumo de memoria",
            "consumo de memória",
            "uso de memoria",
            "uso de memória",
            "memoria ram",
            "memória ram",
            "quanto de ram",
            "uso de cpu",
            "status do sistema",
            "processos",
        ],
    ) {
        return FastIntent::SystemTelemetry;
    }

    // 3. Query file memory from interactions.txt
    if contains_any(
        &lower,
        &[
            "quais arquivos",
            "que arquivos",
            "arquivo que abri",
            "arquivos abertos recentemente",
            "arquivos alterados",
            "arquivos consumidos",
            "historico de arquivos",
            "histórico de arquivos",
        ],
    ) {
        return FastIntent::QueryFileMemory {
            query: trimmed.to_string(),
        };
    }

    // 4. List open windows/apps
    if contains_any(
        &lower,
        &[
            "aplicativos abertos",
            "apps abertos",
            "janelas abertas",
            "o que esta aberto",
            "o que está aberto",
        ],
    ) {
        return FastIntent::ListOpenWindows;
    }

    // 4b. Detect OS + rescan/list callable installed apps (with optional category filter)
    if let Some((refresh, filter)) = classify_detect_system_and_apps(&lower) {
        return FastIntent::DetectSystemAndApps { refresh, filter };
    }

    // 4c. List installed apps/tools
    if contains_any(
        &lower,
        &[
            "aplicativos instalados",
            "apps instalados",
            "programas instalados",
            "ferramentas instaladas",
            "listar aplicativos",
            "listar apps",
            "listar ferramentas",
            "listar programas",
            "o que tem instalado",
            "o que esta instalado",
            "o que está instalado",
            "quais ferramentas",
        ],
    ) {
        return FastIntent::ListInstalledApps;
    }

    // 5. Web search (must prompt user for search engines)
    for prefix in [
        "pesquisar na internet ",
        "pesquisar na web ",
        "pesquisar por ",
        "pesquisar ",
        "pesquise por ",
        "pesquise ",
        "buscar na internet ",
        "buscar na web ",
        "buscar ",
        "busque por ",
        "busque ",
        "search ",
    ] {
        if let Some(idx) = lower.find(prefix) {
            let query = trimmed[idx + prefix.len()..].trim().to_string();
            if !query.is_empty() {
                return FastIntent::WebSearchPrompt { query };
            }
        }
    }

    // 6. Terminal / Shell command execution ("shell ls -la", "$ df -h", "rodar no shell uptime", "bash: uname -a")
    for prefix in [
        "rodar comando ",
        "executar comando ",
        "rodar no shell ",
        "executar no shell ",
        "rodar no terminal ",
        "executar no terminal ",
        "usar no shell ",
        "comando no shell ",
        "comando shell ",
        "comando:",
        "comando ",
        "terminal:",
        "shell:",
        "bash:",
        "sh:",
        "cmd:",
        "powershell:",
        "shell ",
        "bash ",
        "$ ",
        "> ",
    ] {
        if lower.starts_with(prefix) {
            let command = trimmed[prefix.len()..].trim().to_string();
            if !command.is_empty() {
                return FastIntent::TerminalCommand { command };
            }
        }
    }

    // 6b. Direct default browser request ("internet", "navegador", "abrir internet", "abra o navegador padrão")
    if is_default_browser_request(&lower) {
        return FastIntent::OpenDefaultBrowser;
    }

    // 7. Open app or file ("abra o Excel", "pode abrir a calculadora pra mim?")
    if let Some(target) = verb_request(trimmed, OPEN_VERBS) {
        return FastIntent::OpenTarget { target };
    }

    FastIntent::ConversationalLlm
}

const POLITE: &[&str] = &[
    "por favor", "por gentileza", "você pode", "voce pode", "você poderia", "voce poderia",
    "poderia", "pode", "consegue", "eu quero", "quero", "preciso", "gostaria de",
];
const OPEN_VERBS: &[&str] = &[
    "abrir", "abra", "abre",
    "iniciar", "inicie", "inicia",
    "rodar", "rode", "roda",
    "executar", "execute", "executa",
    "chamar", "chame", "chama",
    "lancar", "lançar", "lance",
    "open", "launch", "start", "run",
];
const CLOSE_VERBS: &[&str] = &[
    "fechar", "feche", "fecha", "encerrar", "encerre", "encerra", "finalizar", "finalize", "finaliza",
    "sair do", "sair da", "saia do", "saia da", "quit", "close",
];
// Artigos, preposições e tipos que vêm antes do nome ("o app de", "a ferramenta", "uma planilha").
const OPEN_FILLERS: &[&str] = &[
    "pra mim", "para mim", "o", "a", "os", "as", "um", "uma", "uns", "umas", "de", "do", "da",
    "dos", "das", "the", "an", "un", "una", "meu", "minha", "aplicativo", "app", "programa",
    "ferramenta", "software", "arquivo", "site", "página", "pagina", "endereço", "endereco",
    "url", "link",
];
// Tipos de arquivo que só são removidos quando precedem um nome específico (ex.: "abrir planilha orcamento.xlsx"),
// preservando pedidos genéricos como "abrir uma planilha nova" ou "abrir apresentação de slides".
const CONDITIONAL_DOC_FILLERS: &[&str] = &[
    "planilha", "documento", "apresentação", "apresentacao",
];
const GENERIC_DOC_QUALIFIERS: &[&str] = &[
    "nova", "novo", "em branco", "de calculo", "de cálculo", "de slides", "de texto", "vazia", "vazio",
];
const OPEN_TRAILERS: &[&str] = &["por favor", "pra mim", "para mim", "agora"];

/// Extracts what to open/close from a request that starts with one of `verbs`
/// (after polite words); `None` when the text is not such a request.
fn verb_request(text: &str, verbs: &[&str]) -> Option<String> {
    let mut s = text.trim();
    while let Some(rest) = strip_word(s, POLITE) {
        s = rest;
    }
    s = strip_word(s, verbs)?;
    loop {
        if let Some(rest) = strip_word(s, OPEN_FILLERS) {
            s = rest;
            continue;
        }
        if let Some(rest) = strip_word(s, CONDITIONAL_DOC_FILLERS) {
            let rest_lower = rest.to_lowercase();
            let is_generic = GENERIC_DOC_QUALIFIERS
                .iter()
                .any(|q| rest_lower == *q || rest_lower.starts_with(&format!("{} ", q)));
            if !is_generic {
                s = rest;
                continue;
            }
        }
        break;
    }
    loop {
        let before = s;
        s = s.trim_end_matches(['?', '!', '.', ',', ' ']);
        for trailer in OPEN_TRAILERS {
            if let Some(rest) = strip_suffix_ci(s, trailer) {
                if rest.ends_with([' ', ',']) {
                    s = rest;
                }
            }
        }
        if s == before {
            break;
        }
    }
    (!s.is_empty()).then(|| s.to_string())
}

/// Removes one of `words` from the start when it is a whole word (followed by space or comma).
fn strip_word<'a>(s: &'a str, words: &[&str]) -> Option<&'a str> {
    words.iter().find_map(|w| {
        let rest = strip_prefix_ci(s, w)?;
        rest.starts_with([' ', ',']).then(|| rest.trim_start_matches([' ', ',']))
    })
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let n = prefix.len();
    (s.len() >= n && s.is_char_boundary(n) && s[..n].to_lowercase() == prefix).then(|| &s[n..])
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let at = s.len().checked_sub(suffix.len())?;
    (s.is_char_boundary(at) && s[at..].to_lowercase() == suffix).then(|| &s[..at])
}

fn classify_calendar_action(trimmed: &str, lower: &str) -> Option<CalendarAction> {
    // Adicionar / agendar / marcar / incluir compromisso ou evento (prioridade sobre "minha agenda")
    let has_add_verb = contains_any(
        lower,
        &[
            "adicionar",
            "adicione",
            "adiciona",
            "adicionado",
            "incluir",
            "inclua",
            "inclui",
            "incluido",
            "incluído",
            "colocar",
            "coloque",
            "coloca",
            "criar ",
            "crie ",
            "novo ",
            "agendar",
            "agende",
            "marcar",
            "marque",
            "registrar",
            "anotar",
            "add ",
            "schedule ",
            "añadir",
            "agregar",
        ],
    );
    let has_calendar_noun = contains_any(
        lower,
        &[
            "compromisso",
            "evento",
            "reuniao",
            "reunião",
            "agenda",
            "calendario",
            "calendário",
            "appointment",
            "meeting",
            "calendar",
            "cita",
        ],
    );
    let is_add = (has_add_verb && has_calendar_noun)
        || contains_any(lower, &["agendar ", "agende "]);
    if is_add {
        return Some(CalendarAction::AddEvent {
            raw_text: trimmed.to_string(),
        });
    }

    // Listar compromissos / ver agenda
    if contains_any(
        lower,
        &[
            "meus compromissos",
            "listar compromissos",
            "ver compromissos",
            "quais compromissos",
            "proximos compromissos",
            "próximos compromissos",
            "compromissos de hoje",
            "compromissos da semana",
            "minha agenda",
            "ver agenda",
        ],
    ) {
        return Some(CalendarAction::ListEvents);
    }

    // Abrir calendário diretamente ("calendário", "agenda", "abrir calendário", "abra a agenda")
    let clean = lower.trim().trim_end_matches(['?', '!', '.', ',', ' ']).trim();
    if matches!(clean, "calendario" | "calendário" | "agenda") {
        return Some(CalendarAction::OpenCalendar { date: None });
    }
    if let Some(target) = verb_request(clean, OPEN_VERBS) {
        let t = target.to_lowercase();
        if matches!(t.as_str(), "calendario" | "calendário" | "agenda" | "calendar") {
            return Some(CalendarAction::OpenCalendar { date: None });
        }
    }
    None
}

fn is_default_browser_request(lower: &str) -> bool {
    let cleaned = lower
        .trim()
        .trim_end_matches(['?', '!', '.', ',', ' '])
        .trim();
    if matches!(
        cleaned,
        "internet"
            | "navegador"
            | "navegador padrao"
            | "navegador padrão"
            | "navegador web"
            | "browser"
            | "default browser"
    ) {
        return true;
    }
    if let Some(target) = verb_request(cleaned, OPEN_VERBS) {
        let t = target.to_lowercase();
        if matches!(
            t.as_str(),
            "internet"
                | "navegador"
                | "navegador padrao"
                | "navegador padrão"
                | "navegador web"
                | "browser"
                | "default browser"
        ) {
            return true;
        }
    }
    false
}

fn classify_detect_system_and_apps(lower: &str) -> Option<(bool, Option<String>)> {
    if contains_any(
        lower,
        &[
            "detectar sistema",
            "detectar so",
            "detectar s.o",
            "analisar sistema",
            "analisar aplicativos",
            "escanear aplicativos",
            "escanear apps",
            "recarregar aplicativos",
            "recarregar apps",
            "atualizar aplicativos",
            "atualizar lista de apps",
            "qual meu sistema",
            "qual o meu sistema",
            "qual meu so",
            "qual meu s.o",
            "informacoes do sistema",
            "informações do sistema",
        ],
    ) {
        return Some((true, None));
    }

    // Filtros por categoria ("quais navegadores instalados?", "quais apps de desenvolvimento?")
    let asks_apps = contains_any(lower, &["quais ", "listar ", "que ", "mostrar "])
        && contains_any(lower, &["app", "aplicativo", "ferramenta", "programa", "navegador", "jogo"]);
    if asks_apps {
        for (kw, cat) in [
            ("desenvolvimento", "Desenvolvimento"),
            ("dev", "Desenvolvimento"),
            ("navegador", "Navegadores"),
            ("browser", "Navegadores"),
            ("escritorio", "Escritório"),
            ("escritório", "Escritório"),
            ("midia", "Mídia & 3D"),
            ("mídia", "Mídia & 3D"),
            ("3d", "Mídia & 3D"),
            ("jogo", "Jogos"),
            ("comunicacao", "Comunicação"),
            ("comunicação", "Comunicação"),
            ("utilitario", "Sistema & Utilitários"),
            ("utilitário", "Sistema & Utilitários"),
        ] {
            if lower.contains(kw) {
                return Some((false, Some(cat.to_string())));
            }
        }
    }
    None
}

fn classify_asmonux_action(lower: &str) -> Option<AsmonuxAction> {
    // Perguntas conceituais ("o que é o envars?", "como funciona o pzz tools?") vão para o LLM com contexto Asmonux!
    if contains_any(
        lower,
        &[
            "o que e ",
            "o que é ",
            "como funciona",
            "para que serve",
            "pra que serve",
            "explique ",
            "me fale sobre",
            "como usar",
            "como configurar",
        ],
    ) {
        return None;
    }

    // Status completo do ecossistema Asmonux
    if contains_any(
        lower,
        &[
            "status do asmonux",
            "ecossistema asmonux",
            "aplicacoes asmonux",
            "aplicações asmonux",
            "apps do asmonux",
            "apps asmonux",
            "ferramentas asmonux",
            "ferramentas do asmonux",
        ],
    ) {
        return Some(AsmonuxAction::Status);
    }

    // envars (TUI no terminal ou GUI)
    if lower.contains("envars")
        || contains_any(lower, &["variaveis de ambiente", "variáveis de ambiente"])
    {
        if lower.contains("tui") || lower.contains("terminal") {
            return Some(AsmonuxAction::OpenEnvarsTui);
        }
        return Some(AsmonuxAction::OpenEnvarsGui);
    }

    // PZZ Tools (status de config ou abertura direta)
    if lower.contains("pzz") || contains_any(lower, &["diagnostico de rede", "diagnóstico de rede"]) {
        if contains_any(lower, &["status", "config", "alvos", "dominios", "domínios"]) {
            return Some(AsmonuxAction::PzzStatus);
        }
        return Some(AsmonuxAction::OpenPzzTools);
    }

    // Painel do Hermes & Hermes Agent
    if lower.contains("hermes") {
        if lower.contains("dashboard") {
            return Some(AsmonuxAction::OpenHermesDashboard);
        }
        if contains_any(lower, &["extensoes", "extensões", "plugin", "plugins", "skills"]) {
            return Some(AsmonuxAction::OpenHermesPanel {
                tab: Some("extensoes".to_string()),
            });
        }
        if contains_any(lower, &["seguranca", "segurança", "approvals"]) {
            return Some(AsmonuxAction::OpenHermesPanel {
                tab: Some("seguranca".to_string()),
            });
        }
        if contains_any(lower, &["ferramentas", "voz", "toolsets"]) {
            return Some(AsmonuxAction::OpenHermesPanel {
                tab: Some("ferramentas".to_string()),
            });
        }
        if lower.contains("painel") || lower.contains("geral") || lower.contains("config") {
            let tab = if lower.contains("geral") {
                Some("geral".to_string())
            } else {
                None
            };
            return Some(AsmonuxAction::OpenHermesPanel { tab });
        }
        if contains_any(lower, &["abrir", "abra", "abre", "iniciar", "inicie", "rodar", "rode", "chame", "terminal"]) {
            return Some(AsmonuxAction::OpenHermesAgent);
        }
    }

    // Asmosys Companion Electron
    if lower.contains("asmosys")
        && contains_any(
            lower,
            &["abrir", "abra", "abre", "iniciar", "inicie", "rodar", "rode", "chame", "executar", "execute", "start", "open"],
        )
    {
        return Some(AsmonuxAction::OpenAsmosys);
    }

    // Hardware check e atualização do Asmonux OS
    if contains_any(lower, &["hwcheck", "checar hardware asmonux", "verificar hardware asmonux"]) {
        return Some(AsmonuxAction::HardwareCheck);
    }
    if contains_any(lower, &["asmonux-update", "asmonux update", "atualizar asmonux"]) {
        return Some(AsmonuxAction::UpdateGuide);
    }

    None
}

fn is_datetime_query(lower: &str) -> bool {
    let trimmed = lower.trim().trim_end_matches(|c: char| matches!(c, '?' | '!' | '.'));
    if matches!(
        trimmed,
        "horas"
            | "hora"
            | "hora atual"
            | "que horas"
            | "que horas sao"
            | "que horas são"
            | "que hora e"
            | "que hora é"
            | "que dia e hoje"
            | "que dia é hoje"
            | "data de hoje"
            | "data atual"
            | "data e hora"
            | "time"
            | "what time is it"
            | "current time"
            | "what day is today"
            | "what is today's date"
            | "date and time"
            | "que hora es"
            | "qué hora es"
            | "que dia es hoy"
            | "qué día es hoy"
            | "fecha y hora"
    ) {
        return true;
    }
    contains_any(
        lower,
        &[
            "que horas são",
            "que horas sao",
            "que hora é",
            "que hora e",
            "qual a hora",
            "qual é a hora",
            "qual e a hora",
            "me diz as horas",
            "me diga as horas",
            "me fala as horas",
            "horas agora",
            "hora agora",
            "hora atual",
            "que dia é hoje",
            "que dia e hoje",
            "qual a data de hoje",
            "qual é a data",
            "qual e a data",
            "data e hora atual",
            "what time is it",
            "tell me the time",
            "current time",
            "what's the time",
            "whats the time",
            "what day is today",
            "today's date",
            "qué hora es",
            "que hora es",
            "qué día es hoy",
            "que dia es hoy",
            "hora actual",
            "fecha de hoy",
        ],
    )
}

fn contains_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| text.contains(p))
}

fn extract_http_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|w| w.starts_with("http://") || w.starts_with("https://"))
        .map(|s| s.trim_end_matches(&[',', '.', ';', ')'][..]).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn fast_intent_routing_runs_in_microseconds_well_under_5s_sla() {
        let start = Instant::now();
        assert_eq!(
            classify_intent("Qual o consumo de memória agora?"),
            FastIntent::SystemTelemetry
        );
        assert_eq!(
            classify_intent("abrir planilha orcamento.xlsx"),
            FastIntent::OpenTarget {
                target: "orcamento.xlsx".to_string()
            }
        );
        assert_eq!(
            classify_intent("pesquisar arquitetura tauri rust"),
            FastIntent::WebSearchPrompt {
                query: "arquitetura tauri rust".to_string()
            }
        );
        assert_eq!(
            classify_intent("coletar pagina https://example.com/top10 e gerar mermaid"),
            FastIntent::CollectAndMermaid {
                url: Some("https://example.com/top10".to_string()),
                use_active_tab: false
            }
        );
        assert_eq!(
            classify_intent("quais arquivos eu alterei ontem?"),
            FastIntent::QueryFileMemory {
                query: "quais arquivos eu alterei ontem?".to_string()
            }
        );
        assert_eq!(
            classify_intent("explique como funciona memoria virtual"),
            FastIntent::ConversationalLlm
        );
        assert!(start.elapsed().as_millis() < 20);
    }

    #[test]
    fn understands_natural_requests_to_open_apps() {
        let open = |text: &str| match classify_intent(text) {
            FastIntent::OpenTarget { target } => Some(target),
            _ => None,
        };
        assert_eq!(open("abrir calculadora").as_deref(), Some("calculadora"));
        assert_eq!(open("Abra o Excel").as_deref(), Some("Excel"));
        assert_eq!(open("abre a calculadora pra mim").as_deref(), Some("calculadora"));
        assert_eq!(open("pode abrir o Slack?").as_deref(), Some("Slack"));
        assert_eq!(open("Por favor, abra o app Visual Studio Code.").as_deref(), Some("Visual Studio Code"));
        assert_eq!(open("você pode iniciar o Google Chrome por favor").as_deref(), Some("Google Chrome"));
        assert_eq!(open("abrir aplicativo Ajustes do Sistema").as_deref(), Some("Ajustes do Sistema"));
        assert_eq!(open("open Terminal").as_deref(), Some("Terminal"));
        assert_eq!(open("rode o Blender").as_deref(), Some("Blender"));
        assert_eq!(open("execute a ferramenta DBeaver").as_deref(), Some("DBeaver"));
        assert_eq!(open("chame a calculadora").as_deref(), Some("calculadora"));
        assert_eq!(classify_intent("quais ferramentas instaladas?"), FastIntent::ListInstalledApps);
        assert_eq!(classify_intent("listar aplicativos"), FastIntent::ListInstalledApps);
        assert_eq!(
            classify_intent("rodar comando ls -la"),
            FastIntent::TerminalCommand { command: "ls -la".to_string() }
        );
        assert_eq!(
            classify_intent("2+2"),
            FastIntent::MathCalculation { expression: "2+2".to_string() }
        );
        assert_eq!(
            classify_intent("quanto é 15% de 200?"),
            FastIntent::MathCalculation { expression: "quanto é 15% de 200?".to_string() }
        );
        assert_eq!(
            classify_intent("status do asmonux"),
            FastIntent::Asmonux { action: AsmonuxAction::Status }
        );
        assert_eq!(
            classify_intent("abrir envars tui"),
            FastIntent::Asmonux { action: AsmonuxAction::OpenEnvarsTui }
        );
        assert_eq!(
            classify_intent("abrir painel do hermes extensões"),
            FastIntent::Asmonux { action: AsmonuxAction::OpenHermesPanel { tab: Some("extensoes".to_string()) } }
        );
        assert_eq!(
            classify_intent("abrir asmosys"),
            FastIntent::Asmonux { action: AsmonuxAction::OpenAsmosys }
        );
        assert_eq!(
            classify_intent("o que é o envars?"),
            FastIntent::ConversationalLlm
        );
        assert_eq!(
            classify_intent("como funciona o pzz tools?"),
            FastIntent::ConversationalLlm
        );
        assert_eq!(
            classify_intent("detectar sistema e apps"),
            FastIntent::DetectSystemAndApps { refresh: true, filter: None }
        );
        assert_eq!(
            classify_intent("recarregar aplicativos"),
            FastIntent::DetectSystemAndApps { refresh: true, filter: None }
        );
        assert_eq!(
            classify_intent("quais apps de desenvolvimento?"),
            FastIntent::DetectSystemAndApps {
                refresh: false,
                filter: Some("Desenvolvimento".to_string())
            }
        );
        assert_eq!(classify_intent("internet"), FastIntent::OpenDefaultBrowser);
        assert_eq!(classify_intent("abrir internet"), FastIntent::OpenDefaultBrowser);
        assert_eq!(classify_intent("abra o navegador padrão"), FastIntent::OpenDefaultBrowser);
        assert_eq!(classify_intent("navegador"), FastIntent::OpenDefaultBrowser);
        assert_eq!(
            classify_intent("abrir calendário"),
            FastIntent::Calendar { action: CalendarAction::OpenCalendar { date: None } }
        );
        assert_eq!(
            classify_intent("calendário"),
            FastIntent::Calendar { action: CalendarAction::OpenCalendar { date: None } }
        );
        assert_eq!(
            classify_intent("adicionar compromisso Reunião amanhã às 14h"),
            FastIntent::Calendar {
                action: CalendarAction::AddEvent {
                    raw_text: "adicionar compromisso Reunião amanhã às 14h".to_string()
                }
            }
        );
        assert_eq!(
            classify_intent("meus compromissos"),
            FastIntent::Calendar { action: CalendarAction::ListEvents }
        );
        assert_eq!(
            classify_intent("shell ls -la"),
            FastIntent::TerminalCommand { command: "ls -la".to_string() }
        );
        assert_eq!(
            classify_intent("$ df -h"),
            FastIntent::TerminalCommand { command: "df -h".to_string() }
        );
        assert_eq!(
            classify_intent("rodar no shell uptime"),
            FastIntent::TerminalCommand { command: "uptime".to_string() }
        );
        // Busca e terminal continuam com prioridade; "abertos" não é pedido para abrir.
        assert_eq!(
            classify_intent("abra o navegador e pesquise por gatos"),
            FastIntent::WebSearchPrompt { query: "gatos".to_string() }
        );
        assert_eq!(classify_intent("quais aplicativos abertos?"), FastIntent::ListOpenWindows);
        assert_eq!(open("abrir"), None);
        assert_eq!(open("aberto o dia todo?"), None);
    }

    #[test]
    fn understands_requests_to_close_apps() {
        let close = |text: &str| match classify_intent(text) {
            FastIntent::CloseApp { target } => Some(target),
            _ => None,
        };
        assert_eq!(close("fechar calculadora").as_deref(), Some("calculadora"));
        assert_eq!(close("Feche o Excel").as_deref(), Some("Excel"));
        assert_eq!(close("pode fechar o Slack pra mim?").as_deref(), Some("Slack"));
        assert_eq!(close("encerre o app Microsoft Teams, por favor").as_deref(), Some("Microsoft Teams"));
        assert_eq!(close("sair do Spotify").as_deref(), Some("Spotify"));
        assert_eq!(close("fechar"), None);
        // "fechamento" não é o verbo "fechar".
        assert_eq!(close("fechamento do mês"), None);
        assert_eq!(classify_intent("abra o Excel"), FastIntent::OpenTarget { target: "Excel".to_string() });
        assert_eq!(classify_intent("abrir uma planilha"), FastIntent::OpenTarget { target: "planilha".to_string() });
        assert_eq!(classify_intent("abra uma planilha em branco"), FastIntent::OpenTarget { target: "planilha em branco".to_string() });
        assert_eq!(classify_intent("abra o pacote office"), FastIntent::OpenTarget { target: "pacote office".to_string() });
        assert_eq!(
            classify_intent("abra o site www.uol.com.br"),
            FastIntent::OpenWebsite {
                url: "https://www.uol.com.br".to_string(),
                browser: None,
            }
        );
        assert_eq!(
            classify_intent("www.uol.com.br"),
            FastIntent::OpenWebsite {
                url: "https://www.uol.com.br".to_string(),
                browser: None,
            }
        );
        assert_eq!(
            classify_intent("abra o uol.com.br no firefox"),
            FastIntent::OpenWebsite {
                url: "https://uol.com.br".to_string(),
                browser: Some("firefox".to_string()),
            }
        );
        assert_eq!(
            classify_intent("ir para github.com"),
            FastIntent::OpenWebsite {
                url: "https://github.com".to_string(),
                browser: None,
            }
        );
        assert!(matches!(
            classify_intent("adicione um compromisso na minha agenda dia 26/12/2026 as 12:00 am"),
            FastIntent::Calendar { action: CalendarAction::AddEvent { .. } }
        ));
        assert!(matches!(
            classify_intent("criar um documento chamado plano mensal"),
            FastIntent::CreateDocument { .. }
        ));
        assert_eq!(
            classify_intent("enviar aviso para o sistema: reunião em 5 minutos"),
            FastIntent::OsNotification {
                title: "Asmonux.Assis".to_string(),
                message: "reunião em 5 minutos".to_string(),
            }
        );
    }
}
