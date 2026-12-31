use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Stdio};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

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

    // Se a LLM ou o usuário passou "<navegador> [-new-tab] <url>" (ex.: "firefox -new-tab https://get.adobe.com/reader/"),
    // extrai o navegador + URL e abre a aba corretamente em vez de abrir o navegador em branco!
    if !is_existing_path && !is_url {
        if let Some((url, browser_opt)) = extract_browser_and_url_command(trimmed) {
            let used = open_url_in_browser(&url, browser_opt.as_deref())?;
            return Ok(format!("Abrindo {} no {} (nova aba).", url, used));
        }
    }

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
        if is_url {
            let safe_url = effective_target.replace('\'', "''");
            let status = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    &format!("Start-Process -FilePath '{safe_url}'"),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                return Ok(format!("Aberto no Windows: {}", effective_target));
            }
            return Err(not_found());
        }
        let mapped = if is_existing_path {
            effective_target
        } else {
            map_friendly_app_name(trimmed)
        };
        // `start` roda dentro do cmd: texto livre com & | < > ^ % viraria outro comando.
        if mapped.chars().any(|c| "&|<>^%\"".contains(c)) {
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
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (is_existing_path, effective_target, not_found);
        Err("Abertura de aplicativos/arquivos ainda não implementada no mobile.".to_string())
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserKind {
    Chrome,
    Chromium,
    Brave,
    Edge,
    Vivaldi,
    Firefox,
    Opera,
    Safari,
    Arc,
}

impl BrowserKind {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Chromium => "Chromium",
            Self::Brave => "Brave",
            Self::Edge => "Microsoft Edge",
            Self::Vivaldi => "Vivaldi",
            Self::Firefox => "Firefox",
            Self::Opera => "Opera",
            Self::Safari => "Safari",
            Self::Arc => "Arc",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.trim().to_lowercase();
        if lower.contains("chrome") && !lower.contains("chromium") {
            Some(Self::Chrome)
        } else if lower.contains("chromium") {
            Some(Self::Chromium)
        } else if lower.contains("brave") {
            Some(Self::Brave)
        } else if lower.contains("edge") {
            Some(Self::Edge)
        } else if lower.contains("vivaldi") {
            Some(Self::Vivaldi)
        } else if lower.contains("firefox") {
            Some(Self::Firefox)
        } else if lower.contains("opera") {
            Some(Self::Opera)
        } else if lower.contains("safari") {
            Some(Self::Safari)
        } else if lower == "arc" {
            Some(Self::Arc)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
struct DetectedBrowser {
    kind: BrowserKind,
    extra_args: Vec<String>,
}

/// Detecta se já existe um navegador aberto no desktop (Chrome, Brave, Edge, Firefox, Vivaldi, Safari, etc.),
/// ignorando processos auxiliares do Electron/Crashpad/IDE para jamais confundir outro app com o Chrome.
fn detect_running_browser() -> Option<DetectedBrowser> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet),
    );

    let mut best: Option<(u8, DetectedBrowser)> = None;
    for proc in sys.processes().values() {
        let name = proc.name().to_string_lossy().to_lowercase();
        let exe = proc
            .exe()
            .map(|p| p.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let cmd_list: Vec<String> = proc
            .cmd()
            .iter()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        let cmd_joined = cmd_list.join(" ").to_lowercase();

        // Ignora subprocessos (renderer/gpu/zygote/utility/crashpad) e apps Electron (Claude, VS Code, etc.)
        if cmd_joined.contains("--type=")
            || name.contains("crashpad")
            || exe.contains("crashpad")
            || exe.contains("claude")
            || exe.contains("antigravity")
            || exe.contains("vscode")
            || exe.contains("/code")
            || exe.contains("electron")
            || exe.contains("slack")
            || exe.contains("discord")
            || exe.contains("spotify")
        {
            continue;
        }

        let candidate: Option<(u8, BrowserKind)> =
            if exe.contains("google/chrome/chrome")
                || exe.contains("google\\chrome\\application\\chrome.exe")
                || exe.contains("google chrome.app")
                || name == "google-chrome"
                || name == "google-chrome-stable"
                || (name == "chrome" && exe.contains("google"))
                || (name == "chrome.exe" && (exe.is_empty() || exe.contains("google")))
            {
                Some((1, BrowserKind::Chrome))
            } else if exe.contains("brave") || name.starts_with("brave") {
                Some((2, BrowserKind::Brave))
            } else if exe.contains("microsoft-edge")
                || exe.contains("msedge")
                || exe.contains("microsoft edge.app")
                || name.starts_with("msedge")
                || name.starts_with("microsoft-edge")
            {
                Some((3, BrowserKind::Edge))
            } else if exe.contains("vivaldi") || name.starts_with("vivaldi") {
                Some((4, BrowserKind::Vivaldi))
            } else if exe.contains("chromium") || name.starts_with("chromium") {
                Some((5, BrowserKind::Chromium))
            } else if exe.contains("firefox") || name == "firefox" || name == "firefox-bin" || name == "firefox.exe" || name == "firefox-esr" {
                Some((6, BrowserKind::Firefox))
            } else if exe.contains("opera") || name == "opera" || name == "opera.exe" {
                Some((7, BrowserKind::Opera))
            } else if exe.contains("safari.app") || name == "safari" {
                Some((8, BrowserKind::Safari))
            } else if exe.contains("arc.app") || name == "arc.exe" {
                Some((9, BrowserKind::Arc))
            } else {
                None
            };

        if let Some((prio, kind)) = candidate {
            // Preserva --user-data-dir / --profile-directory se a instância aberta usar perfil customizado
            let mut extra_args = Vec::new();
            for arg in &cmd_list {
                if arg.starts_with("--user-data-dir=") || arg.starts_with("--profile-directory=") {
                    extra_args.push(arg.clone());
                }
            }
            if best.as_ref().map(|(p, _)| prio < *p).unwrap_or(true) {
                best = Some((prio, DetectedBrowser { kind, extra_args }));
            }
        }
    }
    best.map(|(_, b)| b)
}

fn spawn_browser_with_url(kind: BrowserKind, url: &str, extra_args: &[String]) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let (candidates, use_new_tab_flag): (&[&str], bool) = match kind {
            BrowserKind::Chrome => (
                &["google-chrome", "google-chrome-stable", "/opt/google/chrome/chrome"],
                false,
            ),
            BrowserKind::Chromium => (&["chromium", "chromium-browser", "/snap/bin/chromium"], false),
            BrowserKind::Brave => (&["brave-browser", "brave"], false),
            BrowserKind::Edge => (&["microsoft-edge", "microsoft-edge-stable"], false),
            BrowserKind::Vivaldi => (&["vivaldi-stable", "vivaldi"], false),
            BrowserKind::Firefox => (&["firefox", "firefox-esr"], true),
            BrowserKind::Opera => (&["opera"], false),
            BrowserKind::Safari | BrowserKind::Arc => (&[], false),
        };
        for bin in candidates {
            let mut cmd = Command::new(bin);
            for arg in extra_args {
                cmd.arg(arg);
            }
            if use_new_tab_flag {
                cmd.arg("--new-tab");
            }
            cmd.arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if cmd.spawn().is_ok() {
                return Ok(kind.display_name().to_string());
            }
        }
        return Err(format!("Não consegui enviar a URL para {}.", kind.display_name()));
    }

    #[cfg(target_os = "windows")]
    {
        let (exe, use_new_tab): (&str, bool) = match kind {
            BrowserKind::Chrome => ("chrome", false),
            BrowserKind::Chromium => ("chromium", false),
            BrowserKind::Brave => ("brave", false),
            BrowserKind::Edge => ("msedge", false),
            BrowserKind::Vivaldi => ("vivaldi", false),
            BrowserKind::Firefox => ("firefox", true),
            BrowserKind::Opera => ("opera", false),
            BrowserKind::Arc => ("arc", false),
            BrowserKind::Safari => ("", false),
        };
        if !exe.is_empty() {
            // Usa Start-Process do PowerShell com aspas simples para não quebrar URLs com `&` (query strings)!
            let mut arg_list: Vec<String> = extra_args
                .iter()
                .map(|a| format!("'{}'", a.replace('\'', "''")))
                .collect();
            if use_new_tab {
                arg_list.push("'-new-tab'".to_string());
            }
            arg_list.push(format!("'{}'", url.replace('\'', "''")));
            let ps = format!(
                "Start-Process -FilePath '{exe}' -ArgumentList @({})",
                arg_list.join(",")
            );
            if Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
            {
                return Ok(kind.display_name().to_string());
            }
        }
        return Err(format!("Não consegui enviar a URL para {}.", kind.display_name()));
    }

    #[cfg(target_os = "macos")]
    {
        let _ = extra_args;
        let app_name = match kind {
            BrowserKind::Chrome => "Google Chrome",
            BrowserKind::Chromium => "Chromium",
            BrowserKind::Brave => "Brave Browser",
            BrowserKind::Edge => "Microsoft Edge",
            BrowserKind::Vivaldi => "Vivaldi",
            BrowserKind::Firefox => "Firefox",
            BrowserKind::Opera => "Opera",
            BrowserKind::Safari => "Safari",
            BrowserKind::Arc => "Arc",
        };
        let status = Command::new("open")
            .args(["-a", app_name, url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(kind.display_name().to_string());
        }
        return Err(format!("Não consegui enviar a URL para {}.", kind.display_name()));
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (kind, url, extra_args);
        Err("Abertura de navegador ainda não implementada no mobile.".to_string())
    }
}

/// Abre uma URL preferindo:
/// 1) O navegador explicitamente pedido pelo usuário (ex.: "no firefox" / "no chrome");
/// 2) O navegador que JÁ está aberto na sessão atual (reutilizando a mesma janela em uma nova aba!);
/// 3) O navegador padrão do sistema operacional como fallback.
pub fn open_url_in_browser(url: &str, explicit_browser: Option<&str>) -> Result<String, String> {
    if let Some(pref_name) = explicit_browser {
        if let Some(kind) = BrowserKind::from_name(pref_name) {
            let extra = detect_running_browser()
                .filter(|b| b.kind == kind)
                .map(|b| b.extra_args)
                .unwrap_or_default();
            if let Ok(name) = spawn_browser_with_url(kind, url, &extra) {
                return Ok(name);
            }
        }
    }

    if let Some(running) = detect_running_browser() {
        if let Ok(name) = spawn_browser_with_url(running.kind, url, &running.extra_args) {
            return Ok(name);
        }
    }

    open_target(url)?;
    Ok("navegador padrão".to_string())
}

/// Extrai uma URL (e opcionalmente um navegador específico) quando o usuário digita um site
/// diretamente ("www.uol.com.br", "github.com") ou pede para abrir/acessar um site
/// ("abra o site uol.com.br", "acesse www.uol.com.br", "abra uol.com.br no firefox").
pub fn extract_website_open_request(raw: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // 1. O usuário digitou diretamente o endereço do site ("www.uol.com.br", "uol.com.br", "https://...")
    if let Some(url) = normalize_web_url(trimmed) {
        return Some((url, None));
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

    // Detecta se o usuário pediu um navegador explícito ("no firefox", "pelo chrome", "in edge")
    let explicit_browser = [
        ("no chrome", "chrome"),
        ("pelo chrome", "chrome"),
        ("em chrome", "chrome"),
        ("in chrome", "chrome"),
        ("no firefox", "firefox"),
        ("pelo firefox", "firefox"),
        ("in firefox", "firefox"),
        ("no brave", "brave"),
        ("pelo brave", "brave"),
        ("in brave", "brave"),
        ("no edge", "edge"),
        ("pelo edge", "edge"),
        ("in edge", "edge"),
        ("no vivaldi", "vivaldi"),
        ("pelo vivaldi", "vivaldi"),
        ("no safari", "safari"),
        ("in safari", "safari"),
        ("no opera", "opera"),
        ("no chromium", "chromium"),
    ]
    .iter()
    .find(|(pat, _)| lower.contains(pat))
    .map(|(_, name)| (*name).to_string());

    // 2. Frase natural com verbo de navegação + URL/domínio ("abra o site www.uol.com.br", "acesse uol.com.br")
    let nav_triggers = [
        "abrir ", "abra ", "abre ", "acessar ", "acesse ", "acesso ", "acessa ", "entrar ",
        "entre ", "entra ", "ir para ", "ir pro ", "vai para ", "vai pro ", "visitar ", "visite ",
        "carregar ", "carregue ", "navegar ", "site ", "sie ", "página ", "pagina ", "url ",
        "link ", "open ", "visit ", "go to ", "goto ", "browse ", "website ", "ir a ", "sitio ",
    ];
    if nav_triggers.iter().any(|t| lower.contains(t)) {
        for token in trimmed.split_whitespace() {
            if let Some(url) = normalize_web_url(token) {
                return Some((url, explicit_browser));
            }
        }
        // Também reconhece nomes populares quando o usuário escreve "site da uol", "site da adobe", etc.
        const KNOWN_SITES: &[(&str, &str)] = &[
            ("uol", "https://www.uol.com.br"),
            ("globo", "https://www.globo.com"),
            ("g1", "https://g1.globo.com"),
            ("youtube", "https://www.youtube.com"),
            ("google", "https://www.google.com"),
            ("gmail", "https://mail.google.com"),
            ("github", "https://github.com"),
            ("adobe", "https://www.adobe.com"),
            ("wikipedia", "https://pt.wikipedia.org"),
            ("amazon", "https://www.amazon.com.br"),
            ("mercadolivre", "https://www.mercadolivre.com.br"),
            ("mercado livre", "https://www.mercadolivre.com.br"),
            ("netflix", "https://www.netflix.com"),
            ("whatsapp", "https://web.whatsapp.com"),
            ("chatgpt", "https://chatgpt.com"),
            ("reddit", "https://www.reddit.com"),
            ("linkedin", "https://www.linkedin.com"),
            ("instagram", "https://www.instagram.com"),
            ("spotify", "https://open.spotify.com"),
        ];
        if lower.contains("site ")
            || lower.contains("sie ")
            || lower.contains("página ")
            || lower.contains("pagina ")
            || lower.contains("acess")
            || explicit_browser.is_some()
        {
            for (keyword, url) in KNOWN_SITES {
                if lower.split_whitespace().any(|w| w.trim_matches(|c: char| !c.is_alphanumeric()) == *keyword)
                    || (keyword.contains(' ') && lower.contains(keyword))
                {
                    return Some(((*url).to_string(), explicit_browser));
                }
            }
        }
    }
    None
}

/// Extrai `(url, browser)` de comandos como `"firefox -new-tab https://get.adobe.com/reader/"`
/// ou `"google-chrome https://uol.com.br"` gerados pela LLM ou digitados pelo usuário.
fn extract_browser_and_url_command(raw: &str) -> Option<(String, Option<String>)> {
    let mut found_url: Option<String> = None;
    let mut found_browser: Option<String> = None;
    for token in raw.split_whitespace() {
        if found_url.is_none() {
            if let Some(u) = normalize_web_url(token) {
                found_url = Some(u);
                continue;
            }
        }
        if found_browser.is_none() {
            if let Some(kind) = BrowserKind::from_name(token) {
                found_browser = Some(kind.display_name().to_string());
            }
        }
    }
    found_url.map(|u| (u, found_browser))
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
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = lower;
        input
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
        assert_eq!(
            extract_browser_and_url_command("firefox -new-tab https://get.adobe.com/reader/"),
            Some((
                "https://get.adobe.com/reader/".to_string(),
                Some("Firefox".to_string()),
            ))
        );
        assert_eq!(
            extract_website_open_request("acesso o sie da adobe pelo firefox"),
            Some(("https://www.adobe.com".to_string(), Some("firefox".to_string())))
        );
        assert_eq!(
            extract_website_open_request("acessar o uol.com.br no firefox"),
            Some(("https://uol.com.br".to_string(), Some("firefox".to_string())))
        );
    }
}
