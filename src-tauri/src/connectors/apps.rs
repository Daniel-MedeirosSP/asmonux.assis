use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;
use sysinfo::System;

use super::app_catalog::{normalize, open_default_browser, open_installed_app, similar_app_names};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub total_memory_mb: u64,
    pub used_memory_mb: u64,
    pub available_memory_mb: u64,
    pub ram_usage_percent: f32,
    pub cpu_usage_percent: f32,
    /// Uso de cada núcleo lógico, na ordem do sistema.
    pub cpu_cores_percent: Vec<f32>,
    pub os_name: String,
    pub top_processes: Vec<ProcessSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessSummary {
    pub pid: u32,
    pub name: String,
    pub memory_mb: u64,
}

pub fn collect_telemetry() -> TelemetrySnapshot {
    // Leitura seletiva: só memória, CPU e a memória dos processos (nada de discos, redes ou usuários).
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_cpu_usage();
    // O uso de CPU é a diferença entre duas leituras: sem o intervalo mínimo a segunda sai distorcida.
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_usage();
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_memory(),
    );

    let total_memory_mb = sys.total_memory() / (1024 * 1024);
    let used_memory_mb = sys.used_memory() / (1024 * 1024);
    let available_memory_mb = sys.available_memory() / (1024 * 1024);
    let ram_usage_percent = if total_memory_mb > 0 {
        (used_memory_mb as f32 / total_memory_mb as f32) * 100.0
    } else {
        0.0
    };
    let cpu_usage_percent = sys.global_cpu_usage();
    let cpu_cores_percent = sys.cpus().iter().map(|c| c.cpu_usage()).collect();

    let mut procs: Vec<ProcessSummary> = sys
        .processes()
        .iter()
        .map(|(pid, p)| ProcessSummary {
            pid: pid.as_u32(),
            name: p.name().to_string_lossy().to_string(),
            memory_mb: p.memory() / (1024 * 1024),
        })
        .collect();
    procs.sort_by(|a, b| b.memory_mb.cmp(&a.memory_mb));
    procs.truncate(5);

    TelemetrySnapshot {
        total_memory_mb,
        used_memory_mb,
        available_memory_mb,
        ram_usage_percent,
        cpu_usage_percent,
        cpu_cores_percent,
        os_name: System::name().unwrap_or_else(|| std::env::consts::OS.to_string()),
        top_processes: procs,
    }
}

/// Cross-platform fast app/file/URL launcher (< 200ms; the first app lookup scans the installed apps).
pub fn open_target(target: &str) -> Result<String, String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Alvo vazio para abertura.".to_string());
    }

    let expanded = expand_tilde(trimmed);
    let is_existing_path = Path::new(&expanded).exists();
    let normalized_url = normalize_web_url(trimmed);
    let is_url = normalized_url.is_some();
    let effective_target = normalized_url.as_deref().unwrap_or(&expanded);

    // "internet" / "navegador" / "navegador padrão" / "browser" sempre abrem o navegador padrão real do S.O.!
    if !is_existing_path && !is_url {
        let norm = normalize(trimmed);
        if matches!(
            norm.as_str(),
            "internet" | "navegador" | "navegador padrao" | "navegador web" | "browser" | "default browser"
        ) {
            return open_default_browser();
        }
        if let Some(name) = open_installed_app(trimmed)? {
            return Ok(format!("Abrindo {}.", name));
        }
    }
    let not_found = || {
        let similar = similar_app_names(trimmed, 3);
        if similar.is_empty() {
            format!("Não encontrei o aplicativo '{}' instalado.", trimmed)
        } else {
            format!("Não encontrei '{}'. Você quis dizer: {}?", trimmed, similar.join(", "))
        }
    };

    #[cfg(target_os = "macos")]
    {
        if is_existing_path || is_url {
            let status = Command::new("open")
                .arg(effective_target)
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                return Ok(format!("Aberto no macOS: {}", effective_target));
            }
            return Err(format!("Falha ao abrir '{}'", effective_target));
        }

        let mapped_app = map_friendly_app_name(trimmed);
        let status = Command::new("open")
            .arg("-a")
            .arg(mapped_app)
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(format!("Aplicativo '{}' iniciado.", mapped_app));
        }
        return Err(not_found());
    }

    #[cfg(target_os = "windows")]
    {
        let mapped = if is_existing_path || is_url {
            effective_target
        } else {
            map_friendly_app_name(trimmed)
        };
        // `start` roda dentro do cmd: texto livre com & | < > ^ % viraria outro comando.
        if !is_url && mapped.chars().any(|c| "&|<>^%\"".contains(c)) {
            return Err(not_found());
        }
        let status = Command::new("cmd")
            .args(["/C", "start", "", mapped])
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(format!("Aberto no Windows: {}", mapped));
        }
        return Err(not_found());
    }

    #[cfg(target_os = "linux")]
    {
        if is_existing_path || is_url {
            let status = Command::new("xdg-open")
                .arg(effective_target)
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                return Ok(format!("Aberto no Linux: {}", effective_target));
            }
            return Err(format!("Falha ao abrir '{}'", effective_target));
        }
        let mapped = map_friendly_app_name(trimmed).to_lowercase();
        let child = Command::new(&mapped).spawn().map_err(|_| not_found())?;
        return Ok(format!("Aplicativo '{}' iniciado (PID {}).", mapped, child.id()));
    }
}

/// Reconhece URLs com ou sem protocolo (`https://...`, `www.uol.com.br`, `github.com/user`, `localhost:3000`).
pub fn normalize_web_url(raw: &str) -> Option<String> {
    let s = raw
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '<' | '>' | ',' | ';' | '!' | '?'))
        .trim_end_matches('.');
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    let lower = s.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(s.to_string());
    }
    if lower.starts_with("localhost:") || lower.starts_with("127.0.0.1:") {
        return Some(format!("http://{}", s));
    }
    if lower.starts_with("www.") && lower.len() > 5 && lower[4..].contains('.') {
        return Some(format!("https://{}", s));
    }
    let host_and_port = lower.split('/').next().unwrap_or("");
    let host = host_and_port.split(':').next().unwrap_or("");
    const COMMON_TLDS: &[&str] = &[
        ".com", ".com.br", ".org", ".org.br", ".net", ".net.br", ".gov", ".gov.br", ".edu",
        ".edu.br", ".io", ".dev", ".app", ".ai", ".br", ".pt", ".es", ".uk", ".de", ".fr",
        ".co", ".me", ".tv", ".info", ".gg", ".xyz", ".tech", ".site", ".online", ".store",
        ".news", ".cloud", ".edu.pt",
    ];
    if host.len() >= 4
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && COMMON_TLDS.iter().any(|tld| host.ends_with(tld))
    {
        return Some(format!("https://{}", s));
    }
    None
}

/// Extrai uma URL quando o usuário digita um site diretamente ("www.uol.com.br", "github.com")
/// ou pede para abrir/acessar um site ("abra o site uol.com.br", "ir para youtube.com", "acessar g1.globo.com").
pub fn extract_website_open_request(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // 1. O usuário digitou diretamente o endereço do site ("www.uol.com.br", "uol.com.br", "https://...")
    if let Some(url) = normalize_web_url(trimmed) {
        return Some(url);
    }

    let lower = trimmed.to_lowercase();
    // Não interceptar pedidos de pesquisa na web ou coleta Mermaid
    if [
        "pesquis", "buscar ", "busque ", "procure ", "search ", "mermaid", "diagrama", "coletar ",
        "top 10",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return None;
    }

    // 2. Frase natural com verbo de navegação + URL/domínio ("abra o site www.uol.com.br", "ir para github.com")
    let nav_triggers = [
        "abrir ", "abra ", "abre ", "acessar ", "acesse ", "entrar ", "entre ", "ir para ",
        "ir pro ", "vai para ", "visitar ", "visite ", "carregar ", "carregue ", "navegar ",
        "site ", "página ", "pagina ", "url ", "link ",
        "open ", "visit ", "go to ", "goto ", "browse ", "website ",
        "ir a ", "sitio ",
    ];
    if nav_triggers.iter().any(|t| lower.contains(t)) {
        for token in trimmed.split_whitespace() {
            if let Some(url) = normalize_web_url(token) {
                return Some(url);
            }
        }
    }
    None
}

fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest).display().to_string();
        }
    }
    path.to_string()
}

fn map_friendly_app_name(input: &str) -> &str {
    let lower = input.to_lowercase();
    #[cfg(target_os = "macos")]
    {
        if lower.contains("excel") {
            return "Microsoft Excel";
        }
        if lower.contains("word") {
            return "Microsoft Word";
        }
        if lower.contains("powerpoint")
            || lower.contains("ppt")
            || lower.contains("impress")
            || lower.contains("apresenta")
            || lower.contains("slide")
            || lower.contains("presentation")
            || lower.contains("presentaci")
        {
            return "Microsoft PowerPoint";
        }
        if lower.contains("terminal") {
            return "Terminal";
        }
        if lower.contains("chrome") {
            return "Google Chrome";
        }
        if lower.contains("edge") {
            return "Microsoft Edge";
        }
        if lower.contains("firefox") {
            return "Firefox";
        }
        if lower.contains("safari") {
            return "Safari";
        }
        if lower.contains("vscode") || lower.contains("code") {
            return "Visual Studio Code";
        }
        return input;
    }

    #[cfg(target_os = "windows")]
    {
        if lower.contains("excel") {
            return "excel";
        }
        if lower.contains("word") {
            return "winword";
        }
        if lower.contains("powerpoint")
            || lower.contains("ppt")
            || lower.contains("impress")
            || lower.contains("apresenta")
            || lower.contains("slide")
            || lower.contains("presentation")
            || lower.contains("presentaci")
        {
            return "powerpnt";
        }
        if lower.contains("powershell") {
            return "powershell";
        }
        if lower.contains("cmd") || lower.contains("prompt") {
            return "cmd";
        }
        if lower.contains("chrome") {
            return "chrome";
        }
        if lower.contains("edge") {
            return "msedge";
        }
        if lower.contains("firefox") {
            return "firefox";
        }
        return input;
    }

    #[cfg(target_os = "linux")]
    {
        if lower.contains("excel") || lower.contains("calc") || lower.contains("planilha") {
            return "libreoffice";
        }
        if lower.contains("word") || lower.contains("writer") {
            return "libreoffice";
        }
        if lower.contains("powerpoint")
            || lower.contains("ppt")
            || lower.contains("impress")
            || lower.contains("apresenta")
            || lower.contains("slide")
            || lower.contains("presentation")
            || lower.contains("presentaci")
        {
            return "libreoffice";
        }
        if lower.contains("chrome") {
            return "google-chrome-stable";
        }
        if lower.contains("edge") {
            return "microsoft-edge";
        }
        if lower.contains("firefox") {
            return "firefox";
        }
        if lower.contains("vivaldi") {
            return "vivaldi-stable";
        }
        if lower.contains("vscode") || lower.contains("vs code") {
            return "code";
        }
        if lower.contains("calculadora") {
            return "gnome-calculator";
        }
        if lower.contains("terminal") {
            return "gnome-terminal";
        }
        if lower.contains("arquivos") || lower.contains("nautilus") {
            return "nautilus";
        }
        return input;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_web_urls_with_and_without_scheme() {
        assert_eq!(
            normalize_web_url("www.uol.com.br"),
            Some("https://www.uol.com.br".to_string())
        );
        assert_eq!(
            normalize_web_url("https://github.com"),
            Some("https://github.com".to_string())
        );
        assert_eq!(
            normalize_web_url("uol.com.br/esporte"),
            Some("https://uol.com.br/esporte".to_string())
        );
        assert_eq!(normalize_web_url("firefox"), None);
    }
}
