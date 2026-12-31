use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// An application installed on this machine that the assistant can launch by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledApp {
    /// Name shown to the user (localized when the OS provides it, e.g. "Calculadora").
    pub name: String,
    /// Other names that also match (bundle/file name, generic name).
    pub aliases: Vec<String>,
    /// What gets launched: `.app` bundle (macOS), `.lnk` shortcut (Windows) or `.desktop` entry (Linux).
    pub launch: String,
}

const CACHE_TTL: Duration = Duration::from_secs(120);
static CACHE: Mutex<Option<(Instant, Vec<InstalledApp>)>> = Mutex::new(None);

/// Installed apps, scanned at most every two minutes (a scan costs ~0.5 s on macOS).
pub fn installed_apps() -> Result<Vec<InstalledApp>, String> {
    if let Ok(cache) = CACHE.lock() {
        if let Some((at, apps)) = cache.as_ref() {
            if at.elapsed() < CACHE_TTL {
                return Ok(apps.clone());
            }
        }
    }
    refresh_installed_apps()
}

/// Forces an immediate rescan of installed apps on the current OS, updating the in-memory cache.
pub fn refresh_installed_apps() -> Result<Vec<InstalledApp>, String> {
    let mut apps = scan_installed_apps()?;
    apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.launch.cmp(&b.launch))
    });
    // Mescla aliases de entradas duplicadas com o mesmo nome (ex.: snap + deb), mantendo o melhor launch.
    let mut merged: Vec<InstalledApp> = Vec::with_capacity(apps.len());
    for app in apps {
        if let Some(prev) = merged.last_mut().filter(|p| p.name.eq_ignore_ascii_case(&app.name)) {
            for alias in app.aliases {
                push_alias(&mut prev.aliases, &prev.name, &alias);
            }
        } else {
            merged.push(app);
        }
    }
    let apps = merged;
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some((Instant::now(), apps.clone()));
    }
    Ok(apps)
}

/// Looks the query up among the installed apps and launches the best match.
/// `Ok(None)` means no installed app matches, so the caller can try other strategies.
pub fn open_installed_app(query: &str) -> Result<Option<String>, String> {
    let apps = installed_apps()?;
    let Some(app) = best_match(query, &apps) else {
        return Ok(None);
    };
    launch(app)?;
    Ok(Some(app.name.clone()))
}

/// Minimum match score for bare queries without a verb (e.g. typing just "calculadora", "gimp", "blender").
/// Uses a strict threshold (>= 80: exact name/alias/synonym, whole word or strong prefix) so normal chat never triggers an app.
pub const BARE_MATCH_MIN: u32 = 80;

/// Checks if a bare text input (without "abrir/abra") is a direct app name on this machine and launches it.
pub fn open_bare_app_query(query: &str) -> Result<Option<String>, String> {
    let trimmed = query.trim();
    if !looks_like_bare_app_query(trimmed) {
        return Ok(None);
    }
    let apps = installed_apps()?;
    if let Some(office_app) = resolve_office_suite_app(trimmed, &apps) {
        launch(office_app)?;
        return Ok(Some(office_app.name.clone()));
    }
    let Some((_, app)) = ranked(trimmed, &apps, BARE_MATCH_MIN).into_iter().next() else {
        return Ok(None);
    };
    launch(app)?;
    Ok(Some(app.name.clone()))
}

/// Returns true only when `text` looks like a direct app name / shortcut (not a question, greeting or sentence).
pub fn looks_like_bare_app_query(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.ends_with('?') {
        return false;
    }
    let norm = normalize(trimmed);
    if norm.len() < 3 && norm != "vm" {
        return false;
    }
    let words: Vec<&str> = norm.split_whitespace().collect();
    if words.is_empty() || words.len() > 4 {
        return false;
    }
    const NON_APP_STARTS: &[&str] = &[
        "oi", "ola", "bom", "boa", "tudo", "obrigado", "obrigada", "valeu", "tchau",
        "como", "qual", "quais", "por", "porque", "quando", "onde", "quem", "que",
        "explique", "explica", "fale", "me", "resuma", "escreva", "crie", "gere",
        "ajuda", "help", "sim", "nao", "ok", "certo", "beleza", "legal",
    ];
    if NON_APP_STARTS.contains(&words[0]) {
        return false;
    }
    true
}

/// Detects and launches the system's real default web browser (Linux xdg-settings/xdg-mime, macOS, Windows).
pub fn open_default_browser() -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let desktop_id = detect_linux_default_browser_desktop();
        if let Some(ref id) = desktop_id {
            let apps = installed_apps().unwrap_or_default();
            let id_stem = id.strip_suffix(".desktop").unwrap_or(id);
            if let Some(app) = apps.iter().find(|a| {
                Path::new(&a.launch)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case(id) || n.strip_suffix(".desktop").map(|s| s.eq_ignore_ascii_case(id_stem)).unwrap_or(false))
                    .unwrap_or(false)
            }) {
                launch(app)?;
                return Ok(format!("Abrindo navegador padrão ({}).", app.name));
            }
            // Fallback direto via gtk-launch com o desktop id retornado pelo sistema
            let ok = Command::new("gtk-launch")
                .arg(id_stem)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                return Ok(format!("Abrindo navegador padrão ({}).", id_stem));
            }
        }
        // Último fallback: qualquer navegador instalado no catálogo
        if let Some(name) = open_installed_app("navegador")? {
            return Ok(format!("Abrindo navegador ({}).", name));
        }
        return Err("Não consegui detectar nenhum navegador padrão instalado.".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .arg("https://")
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            return Ok("Abrindo navegador padrão do macOS.".to_string());
        }
        if let Some(name) = open_installed_app("navegador")? {
            return Ok(format!("Abrindo navegador ({}).", name));
        }
        Err("Não consegui abrir o navegador padrão.".to_string())
    }

    #[cfg(target_os = "windows")]
    {
        // Abre o navegador padrão do Windows (Edge, Chrome, Firefox, etc.) via handler HTTP do Shell.
        let status = Command::new("cmd")
            .args(["/C", "start", "", "https://www.google.com"])
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok("Abrindo navegador padrão do Windows.".to_string())
        } else {
            Err("Não consegui abrir o navegador padrão.".to_string())
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Err("Abertura do navegador padrão ainda não implementada no mobile.".to_string())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    Ok(Vec::new())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn launch(_app: &InstalledApp) -> Result<(), String> {
    Err("Abertura de aplicativos ainda não implementada no mobile.".to_string())
}

#[cfg(target_os = "linux")]
fn detect_linux_default_browser_desktop() -> Option<String> {
    for (prog, args) in [
        ("xdg-settings", &["get", "default-web-browser"][..]),
        ("xdg-mime", &["query", "default", "x-scheme-handler/https"][..]),
        ("xdg-mime", &["query", "default", "x-scheme-handler/http"][..]),
    ] {
        if let Ok(out) = Command::new(prog).args(args).output() {
            if out.status.success() {
                let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !val.is_empty() && val.ends_with(".desktop") {
                    return Some(val);
                }
            }
        }
    }
    None
}

/// Up to `limit` installed app names that look like the query, for "did you mean" replies.
pub fn similar_app_names(query: &str, limit: usize) -> Vec<String> {
    let Ok(apps) = installed_apps() else {
        return Vec::new();
    };
    ranked(query, &apps, SUGGEST_MIN)
        .into_iter()
        .take(limit)
        .map(|(_, app)| app.name.clone())
        .collect()
}

// --------------------------------------------------------------------------- matching

pub const MATCH_MIN: u32 = 45;
const SUGGEST_MIN: u32 = 30;

/// Common names people use for apps whose real name is different (cross-platform: Linux, macOS & Windows).
/// A single query can map to multiple targets so the same Portuguese phrase works on any OS.
const SYNONYMS: &[(&str, &str)] = &[
    // Sistema e utilitários (macOS + GNOME/Linux + Windows)
    ("configuracoes", "ajustes do sistema"),
    ("configuracoes", "settings"),
    ("configuracoes", "gnome control center"),
    ("configuracoes do sistema", "ajustes do sistema"),
    ("configuracoes do sistema", "settings"),
    ("preferencias", "ajustes do sistema"),
    ("preferencias", "settings"),
    ("preferencias do sistema", "ajustes do sistema"),
    ("preferencias do sistema", "settings"),
    ("ajustes", "ajustes do sistema"),
    ("ajustes", "settings"),
    ("ajustes do sistema", "settings"),
    ("settings", "system settings"),
    ("calculadora", "calculator"),
    ("calculadora", "gnome calculator"),
    ("calendario", "calendar"),
    ("agenda", "calendar"),
    ("relogio", "clocks"),
    ("relogios", "clocks"),
    ("alarme", "clocks"),
    ("cronometro", "clocks"),
    ("camera", "snapshot"),
    ("webcam", "camera"),
    ("webcam", "snapshot"),
    ("arquivos", "files"),
    ("arquivos", "nautilus"),
    ("arquivos", "finder"),
    ("pastas", "files"),
    ("pastas", "finder"),
    ("explorador de arquivos", "finder"),
    ("explorador de arquivos", "files"),
    ("explorador de arquivos", "nautilus"),
    ("gerenciador de arquivos", "files"),
    ("gerenciador de arquivos", "nautilus"),
    ("gerenciador de arquivos", "finder"),
    ("gerenciador de tarefas", "monitor de atividade"),
    ("gerenciador de tarefas", "resources"),
    ("gerenciador de tarefas", "system monitor indicator"),
    ("monitor do sistema", "monitor de atividade"),
    ("monitor do sistema", "resources"),
    ("monitor do sistema", "system monitor indicator"),
    ("monitor de recursos", "resources"),
    ("discos", "disks"),
    ("uso de disco", "disk usage analyzer"),
    ("espaco em disco", "disk usage analyzer"),
    ("analisador de disco", "disk usage analyzer"),
    ("backup", "backups"),
    ("atualizacoes", "software updater"),
    ("atualizador", "software updater"),
    ("loja", "centro de aplicativos"),
    ("loja de aplicativos", "centro de aplicativos"),
    ("loja de apps", "centro de aplicativos"),
    ("senhas", "keepassxc"),
    ("cofre de senhas", "keepassxc"),
    ("chaves", "passwords and keys"),
    ("compactador", "file roller"),
    ("scanner", "document scanner"),
    ("digitalizar", "document scanner"),
    ("leitor de pdf", "document viewer"),
    ("leitor de pdf", "evince"),
    ("pdf", "document viewer"),
    ("imagens", "image viewer"),
    ("visualizador de imagens", "image viewer"),
    ("fotos", "shotwell"),
    ("editor de texto", "text editor"),
    ("editor de texto", "gedit"),
    ("bloco de notas", "text editor"),
    ("bloco de notas", "notepad"),
    ("bloco de notas", "gedit"),
    ("notas", "obsidian"),
    ("notas", "gnote"),
    ("terminal", "gnome terminal"),
    ("terminal", "ptyxis"),
    // Office (Equivalência completa Pacote Microsoft Office <-> LibreOffice <-> OnlyOffice/WPS/iWork — PT/EN/ES)
    ("office", "libreoffice"),
    ("office", "microsoft office"),
    ("office", "microsoft 365"),
    ("office", "onlyoffice"),
    ("office", "wps office"),
    ("pacote office", "libreoffice"),
    ("pacote office", "microsoft office"),
    ("pacote office", "microsoft 365"),
    ("pacote office", "onlyoffice"),
    ("pacote office", "wps office"),
    ("suite office", "libreoffice"),
    ("suite office", "microsoft office"),
    ("microsoft office", "libreoffice"),
    ("microsoft office", "microsoft 365"),
    ("libreoffice", "microsoft office"),
    ("libreoffice", "microsoft 365"),
    ("libre office", "libreoffice"),
    ("libre office", "microsoft office"),
    ("excel", "microsoft excel"),
    ("excel", "libreoffice calc"),
    ("excel", "numbers"),
    ("excel", "onlyoffice"),
    ("calc", "libreoffice calc"),
    ("calc", "microsoft excel"),
    ("calc", "numbers"),
    ("planilha", "libreoffice calc"),
    ("planilha", "microsoft excel"),
    ("planilha", "numbers"),
    ("planilha", "gnumeric"),
    ("planilhas", "libreoffice calc"),
    ("planilhas", "microsoft excel"),
    ("planilhas", "numbers"),
    ("planilha de calculo", "libreoffice calc"),
    ("planilha de calculo", "microsoft excel"),
    ("folha de calculo", "libreoffice calc"),
    ("folha de calculo", "microsoft excel"),
    ("spreadsheet", "libreoffice calc"),
    ("spreadsheet", "microsoft excel"),
    ("spreadsheets", "libreoffice calc"),
    ("spreadsheets", "microsoft excel"),
    ("hoja de calculo", "libreoffice calc"),
    ("hoja de calculo", "microsoft excel"),
    ("numbers", "libreoffice calc"),
    ("numbers", "microsoft excel"),
    ("word", "microsoft word"),
    ("word", "libreoffice writer"),
    ("word", "pages"),
    ("writer", "libreoffice writer"),
    ("writer", "microsoft word"),
    ("writer", "pages"),
    ("documento", "libreoffice writer"),
    ("documento", "microsoft word"),
    ("documento", "pages"),
    ("documentos", "libreoffice writer"),
    ("documentos", "microsoft word"),
    ("editor de documentos", "libreoffice writer"),
    ("editor de documentos", "microsoft word"),
    ("processador de texto", "libreoffice writer"),
    ("processador de texto", "microsoft word"),
    ("pages", "libreoffice writer"),
    ("pages", "microsoft word"),
    ("powerpoint", "microsoft powerpoint"),
    ("powerpoint", "libreoffice impress"),
    ("powerpoint", "keynote"),
    ("power point", "microsoft powerpoint"),
    ("power point", "libreoffice impress"),
    ("ppt", "microsoft powerpoint"),
    ("ppt", "libreoffice impress"),
    ("pptx", "microsoft powerpoint"),
    ("pptx", "libreoffice impress"),
    ("impress", "libreoffice impress"),
    ("impress", "microsoft powerpoint"),
    ("impress", "keynote"),
    ("slide", "libreoffice impress"),
    ("slide", "microsoft powerpoint"),
    ("slides", "libreoffice impress"),
    ("slides", "microsoft powerpoint"),
    ("slides", "keynote"),
    ("apresentacao", "libreoffice impress"),
    ("apresentacao", "microsoft powerpoint"),
    ("apresentacao", "keynote"),
    ("apresentacoes", "libreoffice impress"),
    ("apresentacoes", "microsoft powerpoint"),
    ("apresentacoes", "keynote"),
    ("apresentacao de slides", "libreoffice impress"),
    ("apresentacao de slides", "microsoft powerpoint"),
    ("presentation", "libreoffice impress"),
    ("presentation", "microsoft powerpoint"),
    ("presentation", "keynote"),
    ("presentations", "libreoffice impress"),
    ("presentations", "microsoft powerpoint"),
    ("presentations", "keynote"),
    ("presentacion", "libreoffice impress"),
    ("presentacion", "microsoft powerpoint"),
    ("presentaciones", "libreoffice impress"),
    ("presentaciones", "microsoft powerpoint"),
    ("keynote", "libreoffice impress"),
    ("keynote", "microsoft powerpoint"),
    ("visio", "libreoffice draw"),
    ("visio", "microsoft visio"),
    ("publisher", "libreoffice draw"),
    ("publisher", "microsoft publisher"),
    ("draw", "libreoffice draw"),
    ("draw", "microsoft visio"),
    ("desenho vetorial", "libreoffice draw"),
    ("access", "microsoft access"),
    ("access", "libreoffice base"),
    ("base", "libreoffice base"),
    ("base", "microsoft access"),
    ("math", "libreoffice math"),
    ("editor de formulas", "libreoffice math"),
    ("outlook", "microsoft outlook"),
    ("outlook", "thunderbird"),
    // Navegadores e comunicação
    ("navegador", "google chrome"),
    ("navegador", "firefox"),
    ("navegador", "vivaldi"),
    ("navegador", "chromium"),
    ("browser", "google chrome"),
    ("browser", "firefox"),
    ("email", "thunderbird"),
    ("e mail", "thunderbird"),
    ("correio", "thunderbird"),
    // Desenvolvimento, IA, Bancos e DevOps
    ("vscode", "visual studio code"),
    ("vs code", "visual studio code"),
    ("code", "visual studio code"),
    ("agy", "antigravity"),
    ("antigravity", "antigravity"),
    ("intellij", "intellij idea"),
    ("idea", "intellij idea"),
    ("android", "android studio"),
    ("dbeaver", "dbeaver ce"),
    ("sqlite", "db browser for sqlite"),
    ("mongo", "mongodb compass"),
    ("mongodb", "mongodb compass"),
    ("compass", "mongodb compass"),
    ("mysql", "mysql workbench"),
    ("workbench", "mysql workbench"),
    ("squirrel", "squirrel sql"),
    ("podman", "podman desktop"),
    ("containers", "podman desktop"),
    ("virtualbox", "oracle virtualbox"),
    ("vm", "oracle virtualbox"),
    ("acesso remoto", "remmina"),
    ("rdp", "remmina"),
    ("pzz", "pzz tools"),
    ("voicestudio", "voicestudio"),
    ("voice studio", "voicestudio"),
    // Mídia, 3D, Áudio e Jogos
    ("gimp", "programa de manipulacao de imagem do gnu"),
    ("gimp", "gnu image manipulation program"),
    ("editor de imagens", "gimp"),
    ("editor de imagens", "programa de manipulacao de imagem do gnu"),
    ("obs", "obs studio"),
    ("gravador de tela", "obs studio"),
    ("editor de video", "openshot video editor"),
    ("openshot", "openshot video editor"),
    ("audio", "audacity"),
    ("editor de audio", "audacity"),
    ("player de video", "vlc"),
    ("player de video", "video player"),
    ("videos", "vlc"),
    ("musica", "rhythmbox"),
    ("musica", "vlc"),
    ("torrent", "transmission"),
    ("torrent", "utorrent"),
    ("utorrent", "utorrent"),
    ("sims", "the sims 4"),
    ("the sims", "the sims 4"),
    ("minecraft", "minecraft launcher"),
    ("guitarra", "tuxguitar"),
];

/// Papéis equivalentes entre Pacote Microsoft Office, LibreOffice, OnlyOffice, WPS e Apple iWork.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficeRole {
    Suite,
    Spreadsheet,
    Document,
    Presentation,
    Drawing,
    Database,
    Formula,
}

fn detect_office_role(norm_query: &str) -> Option<(OfficeRole, Option<&'static str>)> {
    // 1. Papel de Planilha (Microsoft Excel <-> LibreOffice Calc <-> Numbers <-> OnlyOffice/WPS)
    if matches!(
        norm_query,
        "planilha"
            | "planilhas"
            | "uma planilha"
            | "planilha nova"
            | "nova planilha"
            | "planilha em branco"
            | "planilha de calculo"
            | "folha de calculo"
            | "spreadsheet"
            | "spreadsheets"
            | "hoja de calculo"
            | "hojas de calculo"
            | "app de planilha"
            | "app de planilhas"
            | "programa de planilha"
            | "programa de planilhas"
            | "editor de planilhas"
            | "xlsx"
            | "xls"
    ) {
        return Some((OfficeRole::Spreadsheet, None));
    }
    if matches!(norm_query, "excel" | "microsoft excel" | "ms excel") {
        return Some((OfficeRole::Spreadsheet, Some("excel")));
    }
    if matches!(norm_query, "calc" | "libreoffice calc" | "libre office calc") {
        return Some((OfficeRole::Spreadsheet, Some("calc")));
    }
    if norm_query == "numbers" {
        return Some((OfficeRole::Spreadsheet, Some("numbers")));
    }

    // 2. Papel de Documento / Processador de texto (Microsoft Word <-> LibreOffice Writer <-> Pages)
    if matches!(
        norm_query,
        "documento"
            | "documentos"
            | "um documento"
            | "documento novo"
            | "novo documento"
            | "documento em branco"
            | "documento de texto"
            | "editor de documentos"
            | "processador de texto"
            | "processador de textos"
            | "word processor"
            | "docx"
            | "doc"
    ) {
        return Some((OfficeRole::Document, None));
    }
    if matches!(norm_query, "word" | "microsoft word" | "ms word") {
        return Some((OfficeRole::Document, Some("word")));
    }
    if matches!(norm_query, "writer" | "libreoffice writer" | "libre office writer") {
        return Some((OfficeRole::Document, Some("writer")));
    }
    if norm_query == "pages" {
        return Some((OfficeRole::Document, Some("pages")));
    }

    // 3. Papel de Apresentação / Slides (Microsoft PowerPoint <-> LibreOffice Impress <-> Keynote)
    if matches!(
        norm_query,
        "apresentacao"
            | "apresentacoes"
            | "uma apresentacao"
            | "apresentacao nova"
            | "nova apresentacao"
            | "apresentacao de slides"
            | "apresentacao em branco"
            | "slide"
            | "slides"
            | "presentation"
            | "presentations"
            | "presentacion"
            | "presentaciones"
            | "app de apresentacao"
            | "app de apresentacoes"
            | "programa de apresentacao"
            | "programa de apresentacoes"
            | "pptx"
            | "ppt"
    ) {
        return Some((OfficeRole::Presentation, None));
    }
    if matches!(norm_query, "powerpoint" | "power point" | "microsoft powerpoint" | "ms powerpoint") {
        return Some((OfficeRole::Presentation, Some("powerpoint")));
    }
    if matches!(norm_query, "impress" | "libreoffice impress" | "libre office impress") {
        return Some((OfficeRole::Presentation, Some("impress")));
    }
    if norm_query == "keynote" {
        return Some((OfficeRole::Presentation, Some("keynote")));
    }

    // 4. Desenho / Diagramas (Visio / Publisher <-> LibreOffice Draw)
    if matches!(norm_query, "visio" | "microsoft visio" | "publisher" | "microsoft publisher") {
        return Some((OfficeRole::Drawing, Some("visio")));
    }
    if matches!(norm_query, "draw" | "libreoffice draw" | "desenho vetorial") {
        return Some((OfficeRole::Drawing, Some("draw")));
    }

    // 5. Banco de Dados Office (Microsoft Access <-> LibreOffice Base)
    if matches!(norm_query, "access" | "microsoft access") {
        return Some((OfficeRole::Database, Some("access")));
    }
    if matches!(norm_query, "base" | "libreoffice base") {
        return Some((OfficeRole::Database, Some("base")));
    }

    // 6. Editor de Fórmulas (LibreOffice Math)
    if matches!(norm_query, "libreoffice math" | "editor de formulas") {
        return Some((OfficeRole::Formula, Some("math")));
    }

    // 7. Suíte completa (Pacote Office <-> LibreOffice <-> Microsoft 365 <-> OnlyOffice/WPS)
    if matches!(
        norm_query,
        "office"
            | "pacote office"
            | "suite office"
            | "suite de escritorio"
            | "pacote de escritorio"
    ) {
        return Some((OfficeRole::Suite, None));
    }
    if matches!(norm_query, "microsoft office" | "ms office" | "office 365" | "microsoft 365") {
        return Some((OfficeRole::Suite, Some("microsoft")));
    }
    if matches!(norm_query, "libreoffice" | "libre office") {
        return Some((OfficeRole::Suite, Some("libreoffice")));
    }

    None
}

fn app_matches_office_candidate(app: &InstalledApp, candidate: &str) -> bool {
    let n = normalize(&app.name);
    if n == candidate || n.contains(candidate) {
        return true;
    }
    app.aliases.iter().any(|a| {
        let an = normalize(a);
        an == candidate || an.contains(candidate)
    })
}

/// Resolve qualquer pedido Office (genérico como "planilha"/"documento"/"apresentação"/"pacote office"
/// ou de marca cruzada como "excel" no Linux ou "calc" no Windows) para o aplicativo equivalente
/// da suíte REALMENTE instalada nesta máquina!
pub fn resolve_office_suite_app<'a>(
    query: &str,
    apps: &'a [InstalledApp],
) -> Option<&'a InstalledApp> {
    let norm = normalize(query);
    let (role, preferred_brand) = detect_office_role(&norm)?;

    let role_candidates: &[&str] = match role {
        OfficeRole::Spreadsheet => &[
            "libreoffice calc",
            "microsoft excel",
            "numbers",
            "onlyoffice",
            "wps spreadsheets",
            "gnumeric",
            "calc",
            "excel",
        ],
        OfficeRole::Document => &[
            "libreoffice writer",
            "microsoft word",
            "pages",
            "onlyoffice",
            "wps writer",
            "abiword",
            "writer",
            "word",
        ],
        OfficeRole::Presentation => &[
            "libreoffice impress",
            "microsoft powerpoint",
            "keynote",
            "onlyoffice",
            "wps presentation",
            "impress",
            "powerpoint",
        ],
        OfficeRole::Drawing => &[
            "libreoffice draw",
            "microsoft visio",
            "microsoft publisher",
            "draw",
        ],
        OfficeRole::Database => &["libreoffice base", "microsoft access"],
        OfficeRole::Formula => &["libreoffice math"],
        OfficeRole::Suite => &[
            "libreoffice",
            "microsoft 365",
            "microsoft office",
            "onlyoffice",
            "wps office",
            "libreoffice writer",
            "microsoft word",
        ],
    };

    // 1. Se o usuário pediu explicitamente uma marca e ELA está instalada, abre essa exata.
    if let Some(brand) = preferred_brand {
        let exact_match = apps.iter().find(|app| {
            let n = normalize(&app.name);
            let brand_hit = match brand {
                "excel" => n.contains("excel"),
                "calc" => n.contains("calc") && n.contains("libreoffice"),
                "numbers" => n == "numbers",
                "word" => n.contains("word") && !n.contains("password"),
                "writer" => n.contains("writer"),
                "pages" => n == "pages",
                "powerpoint" => n.contains("powerpoint"),
                "impress" => n.contains("impress"),
                "keynote" => n == "keynote",
                "visio" => n.contains("visio") || n.contains("publisher"),
                "draw" => n.contains("draw") && n.contains("libreoffice"),
                "access" => n.contains("access") && n.contains("microsoft"),
                "base" => n.contains("base") && n.contains("libreoffice"),
                "math" => n.contains("math") && n.contains("libreoffice"),
                "microsoft" => n.contains("microsoft office") || n.contains("microsoft 365"),
                "libreoffice" => n == "libreoffice",
                _ => false,
            };
            brand_hit
        });
        if exact_match.is_some() {
            return exact_match;
        }
    }

    // 2. Caso contrário, escolhe automaticamente o equivalente da suíte instalada na máquina!
    for candidate in role_candidates {
        // Para `OfficeRole::Suite`, prefere a entrada exata do start center ("libreoffice") antes de sub-apps.
        if role == OfficeRole::Suite && *candidate == "libreoffice" {
            if let Some(app) = apps.iter().find(|a| normalize(&a.name) == "libreoffice") {
                return Some(app);
            }
        }
        if let Some(app) = apps
            .iter()
            .find(|app| app_matches_office_candidate(app, candidate))
        {
            return Some(app);
        }
    }

    None
}

/// Resume qual suíte Office está instalada (LibreOffice, Microsoft Office, OnlyOffice, WPS, Apple iWork)
/// para o contexto dinâmico da IA e relatórios de ambiente.
pub fn describe_installed_office_suite(apps: &[InstalledApp]) -> Option<String> {
    let has_lo = apps.iter().any(|a| normalize(&a.name).contains("libreoffice"));
    let has_ms = apps.iter().any(|a| {
        let n = normalize(&a.name);
        n.contains("microsoft excel")
            || n.contains("microsoft word")
            || n.contains("microsoft powerpoint")
            || n.contains("microsoft 365")
            || n.contains("microsoft office")
    });
    let has_only = apps.iter().any(|a| normalize(&a.name).contains("onlyoffice"));
    let has_iwork = apps
        .iter()
        .any(|a| matches!(normalize(&a.name).as_str(), "numbers" | "pages" | "keynote"));

    let mut suites = Vec::new();
    if has_lo {
        suites.push("LibreOffice (Calc=Planilha/Excel, Writer=Documento/Word, Impress=Apresentação/PowerPoint, Draw=Visio)");
    }
    if has_ms {
        suites.push("Microsoft Office (Excel=Planilha/Calc, Word=Documento/Writer, PowerPoint=Apresentação/Impress)");
    }
    if has_only {
        suites.push("OnlyOffice");
    }
    if has_iwork {
        suites.push("Apple iWork (Numbers=Planilha, Pages=Documento, Keynote=Apresentação)");
    }
    if suites.is_empty() {
        None
    } else {
        Some(suites.join(" + "))
    }
}

pub fn best_match<'a>(query: &str, apps: &'a [InstalledApp]) -> Option<&'a InstalledApp> {
    if let Some(office) = resolve_office_suite_app(query, apps) {
        return Some(office);
    }
    ranked(query, apps, MATCH_MIN).into_iter().next().map(|(_, app)| app)
}

fn ranked<'a>(query: &str, apps: &'a [InstalledApp], min: u32) -> Vec<(u32, &'a InstalledApp)> {
    rank_by(query, apps, min, |app| {
        std::iter::once(app.name.as_str()).chain(app.aliases.iter().map(String::as_str)).collect()
    })
}

/// Ranks any list of named items against the query (installed apps, running apps...).
/// `names` returns the item's main name first, then its aliases.
pub fn rank_by<'a, T>(query: &str, items: &'a [T], min: u32, names: impl Fn(&T) -> Vec<&str>) -> Vec<(u32, &'a T)> {
    let q = normalize(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut queries = vec![q.clone()];
    for (_, target) in SYNONYMS.iter().filter(|(from, _)| *from == q) {
        if !queries.iter().any(|existing| existing == target) {
            queries.push((*target).to_string());
        }
    }
    let mut scored: Vec<(u32, usize, &T)> = items
        .iter()
        .filter_map(|item| {
            let all = names(item);
            let best = all
                .iter()
                .flat_map(|alias| {
                    let a = normalize(alias);
                    queries.iter().map(move |q| score(q, &a))
                })
                .max()
                .unwrap_or(0);
            let main_len = all.first().map(|n| n.len()).unwrap_or(0);
            (best >= min).then_some((best, main_len, item))
        })
        .collect();
    // Higher score first; among equals, the shorter (more specific) name.
    scored.sort_by(|(sa, la, _), (sb, lb, _)| sb.cmp(sa).then(la.cmp(lb)));
    scored.into_iter().map(|(score, _, item)| (score, item)).collect()
}

/// How well an app name matches what was asked (both already normalized).
fn score(q: &str, name: &str) -> u32 {
    if name.is_empty() {
        return 0;
    }
    if q == name {
        return 100;
    }
    let words: Vec<&str> = name.split(' ').collect();
    let q_words: Vec<&str> = q.split(' ').collect();
    if words.contains(&q) {
        return 85; // "excel" -> "microsoft excel"
    }
    if name.starts_with(q) && q.len() >= 2 {
        return 80;
    }
    if q.len() >= 3 && words.iter().any(|w| w.starts_with(q)) {
        return 70;
    }
    if q.len() >= 3 && name.contains(q) {
        return 60;
    }
    if q_words.len() > 1 && q_words.iter().all(|qw| words.contains(qw)) {
        return 58;
    }
    if name.len() >= 4 && levenshtein(q, name) <= (q.len().max(name.len()) / 6).max(1) {
        return 55; // erro de digitação: "calculdora"
    }
    if q.len() >= 5
        && words
            .iter()
            .any(|w| w.len() >= 5 && levenshtein(q, w) <= 1)
    {
        return 50;
    }
    if name.len() >= 4 && q_words.len() > 1 && q.contains(name) {
        return 45; // "app da calculadora" -> "calculadora"
    }
    let prefix3 = |w: &str| -> Option<String> {
        let p: String = w.chars().take(3).collect();
        (p.chars().count() == 3).then_some(p)
    };
    let shares_prefix = q_words.iter().filter_map(|qw| prefix3(qw)).any(|qp| {
        words.iter().filter_map(|w| prefix3(w)).any(|wp| wp == qp)
    });
    if shares_prefix {
        return 30;
    }
    0
}

/// Lowercase, no accents, only letters/digits separated by single spaces, without a trailing ".app".
pub fn normalize(s: &str) -> String {
    let lower = s.trim().to_lowercase();
    let lower = lower.strip_suffix(".app").unwrap_or(&lower);
    let mut out = String::with_capacity(lower.len());
    for c in lower.chars().map(fold_accent) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') && !out.is_empty() {
            out.push(' ');
        }
    }
    out.trim_end().to_string()
}

fn fold_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

fn push_alias(aliases: &mut Vec<String>, name: &str, alias: &str) {
    let alias = alias.trim();
    if !alias.is_empty() && alias != name && !aliases.iter().any(|a| a == alias) {
        aliases.push(alias.to_string());
    }
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Skips helper bundles shipped inside other apps, uninstallers, updaters and docs.
pub fn is_launchable_entry(path: &str, name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    let nested = path.trim_end_matches(".app").contains(".app/");
    if nested || lower.is_empty() {
        return false;
    }
    const SKIP_PREFIXES: &[&str] = &[
        "uninstall",
        "desinstalar",
        "unins",
        "setup",
        "install",
        "update",
        "updater",
        "crashpad",
        "crashreport",
        "elevate",
        "squirrel",
        "vcredist",
        "readme",
        "leia-me",
        "release notes",
        "website",
        "visit ",
    ];
    if SKIP_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return false;
    }
    !lower.contains("uninstall") && !lower.contains("desinstalar") && !lower.ends_with("helper")
}

// --------------------------------------------------------------------------- scan + launch

#[cfg(target_os = "macos")]
fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    let mut roots = vec!["/Applications".to_string(), "/System/Applications".to_string()];
    if let Some(home) = dirs::home_dir() {
        let user_apps = home.join("Applications");
        if user_apps.exists() {
            roots.push(user_apps.display().to_string());
        }
    }

    // Spotlight lists the bundles in ~0.3 s; without it (index disabled) fall back to reading the folders.
    let mut cmd = Command::new("mdfind");
    cmd.arg("kMDItemContentType == 'com.apple.application-bundle'");
    for dir in &roots {
        cmd.arg("-onlyin").arg(dir);
    }
    let mut paths: Vec<String> = cmd
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect())
        .unwrap_or_default();
    if paths.is_empty() {
        for dir in &roots {
            paths.extend(read_app_dir(Path::new(dir)));
            paths.extend(read_app_dir(&Path::new(dir).join("Utilities")));
        }
    }
    let finder = "/System/Library/CoreServices/Finder.app";
    if Path::new(finder).exists() {
        paths.push(finder.to_string());
    }
    paths.retain(|p| p.ends_with(".app") && is_launchable_entry(p, &file_stem(p)));
    paths.sort();
    paths.dedup();
    if paths.is_empty() {
        return Ok(Vec::new());
    }

    // Localized names ("Calculadora", "Ajustes do Sistema") come NUL-separated, one per path.
    let display: Vec<String> = Command::new("mdls")
        .args(["-name", "kMDItemDisplayName", "-raw"])
        .args(&paths)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).split('\0').map(str::to_string).collect())
        .unwrap_or_default();
    let localized = display.len() == paths.len();

    Ok(paths
        .into_iter()
        .enumerate()
        .map(|(i, path)| {
            let stem = file_stem(&path);
            let shown = if localized {
                let d = display[i].trim();
                let d = d.strip_suffix(".app").unwrap_or(d);
                if d.is_empty() || d == "(null)" {
                    stem.clone()
                } else {
                    d.to_string()
                }
            } else {
                stem.clone()
            };
            let mut aliases = Vec::new();
            push_alias(&mut aliases, &shown, &stem);
            InstalledApp { name: shown, aliases, launch: path }
        })
        .collect())
}

#[cfg(target_os = "macos")]
fn read_app_dir(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path().display().to_string())
                .filter(|p| p.ends_with(".app"))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn launch(app: &InstalledApp) -> Result<(), String> {
    let status = Command::new("open")
        .arg(&app.launch)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("O macOS não conseguiu abrir '{}'.", app.name))
    }
}

#[cfg(target_os = "windows")]
fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    let mut apps = Vec::new();

    // 1. Get-StartApps (PowerShell): captura TODOS os apps UWP/Microsoft Store/MSIX e Win32 com nomes localizados!
    if let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-Command", "Get-StartApps | ConvertTo-Json -Compress"])
        .output()
    {
        if out.status.success() {
            let json_str = String::from_utf8_lossy(&out.stdout);
            apps.extend(parse_windows_start_apps_json(&json_str));
        }
    }

    // 2. Atalhos do Menu Iniciar (.lnk, .url, .appref-ms, .bat, .cmd)
    for var in ["ProgramData", "APPDATA"] {
        if let Ok(base) = std::env::var(var) {
            let start_dir = Path::new(&base).join("Microsoft\\Windows\\Start Menu\\Programs");
            collect_windows_shortcuts_in_dir(&start_dir, 0, &mut apps);
        }
    }

    // 3. Programas portáteis / por usuário (%LOCALAPPDATA%\Programs e Scoop shims)
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        collect_windows_portable_exes_in_dir(&Path::new(&local_app_data).join("Programs"), 0, &mut apps);
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        collect_windows_portable_exes_in_dir(&Path::new(&user_profile).join("scoop\\shims"), 0, &mut apps);
    }

    // 4. Fallbacks nativos UWP/sistema do Windows 10/11 (caso Get-StartApps esteja restrito)
    let builtins: &[(&str, &[&str], &str)] = &[
        ("Calculadora", &["Calculator", "calc"], "calc.exe"),
        ("Configurações", &["Settings", "Configuracoes", "Ajustes"], "ms-settings:"),
        ("Explorador de Arquivos", &["File Explorer", "Arquivos", "Explorer"], "explorer.exe"),
        ("Bloco de Notas", &["Notepad", "Editor de Texto"], "notepad.exe"),
        ("Gerenciador de Tarefas", &["Task Manager", "Monitor do Sistema"], "taskmgr.exe"),
        ("Paint", &["mspaint"], "mspaint.exe"),
        ("Terminal", &["Windows Terminal", "PowerShell", "wt"], "powershell.exe"),
        ("Prompt de Comando", &["cmd", "Command Prompt"], "cmd.exe"),
        ("Calendário", &["Calendar", "Agenda"], "outlookcal:"),
        ("Microsoft Edge", &["Edge", "msedge"], "msedge.exe"),
        ("envars", &["Variáveis de Ambiente"], "envars.exe"),
        ("PZZ Tools", &["pzz", "pzz-tools"], "pzz-tools.exe"),
    ];
    for (name, aliases, launch) in builtins {
        let norm = normalize(name);
        if !apps.iter().any(|a| normalize(&a.name) == norm) {
            apps.push(InstalledApp {
                name: (*name).to_string(),
                aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
                launch: (*launch).to_string(),
            });
        }
    }
    Ok(apps)
}

/// Faz parse da saída JSON de `Get-StartApps | ConvertTo-Json -Compress` no Windows (array ou objeto único).
/// Compilado em todos os S.O.s para permitir testes automatizados cross-platform.
pub fn parse_windows_start_apps_json(json_str: &str) -> Vec<InstalledApp> {
    let trimmed = json_str.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return Vec::new();
    };
    let entries: Vec<&serde_json::Value> = match &val {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        obj @ serde_json::Value::Object(_) => vec![obj],
        _ => return Vec::new(),
    };
    let mut apps = Vec::new();
    for entry in entries {
        let Some(name) = entry.get("Name").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        let Some(app_id) = entry.get("AppID").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if name.is_empty() || app_id.is_empty() || !is_launchable_entry(app_id, name) {
            continue;
        }
        let mut aliases = Vec::new();
        // Extrai dicas úteis do AppID (ex.: "Microsoft.WindowsCalculator_...!" -> "WindowsCalculator", "Code.exe" -> "Code")
        if let Some(last) = app_id.rsplit(['\\', '/', '.']).next() {
            let clean = last
                .split(['_', '!'])
                .next()
                .unwrap_or(last)
                .trim_end_matches(".exe");
            if clean.len() >= 3 && !clean.eq_ignore_ascii_case("App") {
                push_alias(&mut aliases, name, clean);
            }
        }
        apps.push(InstalledApp {
            name: name.to_string(),
            aliases,
            launch: format!("shell:AppsFolder\\{}", app_id),
        });
    }
    apps
}

/// Coleta atalhos Windows (`.lnk`, `.url`, `.appref-ms`, `.bat`, `.cmd`) recursivamente.
pub fn collect_windows_shortcuts_in_dir(dir: &Path, depth: usize, apps: &mut Vec<InstalledApp>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 3 {
            collect_windows_shortcuts_in_dir(&path, depth + 1, apps);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_low = ext.to_lowercase();
            if matches!(ext_low.as_str(), "lnk" | "url" | "appref-ms" | "bat" | "cmd") {
                let launch = path.display().to_string();
                let name = file_stem(&launch);
                if is_launchable_entry(&launch, &name) {
                    apps.push(InstalledApp {
                        name,
                        aliases: Vec::new(),
                        launch,
                    });
                }
            }
        }
    }
}

/// Coleta executáveis portáteis `.exe` em pastas de programas do usuário no Windows (ex.: `%LOCALAPPDATA%\Programs`).
pub fn collect_windows_portable_exes_in_dir(dir: &Path, depth: usize, apps: &mut Vec<InstalledApp>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 2 {
            collect_windows_portable_exes_in_dir(&path, depth + 1, apps);
        } else if path.extension().map(|e| e.eq_ignore_ascii_case("exe")).unwrap_or(false) {
            let launch = path.display().to_string();
            let stem = file_stem(&launch);
            if !is_launchable_entry(&launch, &stem) {
                continue;
            }
            let parent_name = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let mut aliases = Vec::new();
            // Se a pasta pai tem nome mais amigável (ex.: `Microsoft VS Code\Code.exe`), usa ambos.
            let display_name = if !parent_name.is_empty()
                && !matches!(parent_name.to_lowercase().as_str(), "programs" | "shims" | "bin")
            {
                push_alias(&mut aliases, parent_name, &stem);
                parent_name.to_string()
            } else {
                stem.clone()
            };
            apps.push(InstalledApp {
                name: display_name,
                aliases,
                launch,
            });
        }
    }
}

#[cfg(target_os = "windows")]
fn launch(app: &InstalledApp) -> Result<(), String> {
    // `explorer` abre .lnk, .url, .appref-ms, .exe, URIs (ms-settings:, outlookcal:) e shell:AppsFolder\<AppID> sem shell injection.
    Command::new("explorer")
        .arg(&app.launch)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Falha ao abrir '{}': {}", app.name, e))
}

/// Calcula todos os diretórios `.desktop` válidos em qualquer distribuição Linux
/// (Debian/Ubuntu/Asmonux, Fedora, Arch, openSUSE, NixOS, Guix, Snap, Flatpak, Linuxbrew).
pub fn linux_desktop_search_dirs(
    home: Option<&Path>,
    xdg_data_home: Option<&str>,
    xdg_data_dirs: Option<&str>,
) -> Vec<std::path::PathBuf> {
    let mut dirs_out: Vec<std::path::PathBuf> = Vec::new();
    let mut push_unique = |p: std::path::PathBuf| {
        if !dirs_out.iter().any(|existing| existing == &p) {
            dirs_out.push(p);
        }
    };

    // 1. Overrides do usuário têm maior prioridade
    if let Some(xdh) = xdg_data_home.filter(|s| !s.trim().is_empty()) {
        push_unique(Path::new(xdh).join("applications"));
    } else if let Some(h) = home {
        push_unique(h.join(".local/share/applications"));
    }
    if let Some(h) = home {
        push_unique(h.join(".local/share/flatpak/exports/share/applications"));
        push_unique(h.join(".nix-profile/share/applications"));
        push_unique(h.join(".guix-profile/share/applications"));
    }

    // 2. Diretórios declarados pela distro em $XDG_DATA_DIRS
    if let Some(xdd) = xdg_data_dirs {
        for part in xdd.split(':') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                push_unique(Path::new(trimmed).join("applications"));
            }
        }
    }

    // 3. Diretórios padrão universais (APT/RPM/Pacman, Flatpak, Snap, NixOS, Linuxbrew)
    for fallback in [
        "/usr/local/share/applications",
        "/usr/share/applications",
        "/var/lib/flatpak/exports/share/applications",
        "/var/lib/snapd/desktop/applications",
        "/run/current-system/sw/share/applications",
        "/home/linuxbrew/.linuxbrew/share/applications",
    ] {
        push_unique(std::path::PathBuf::from(fallback));
    }

    dirs_out
}

/// Coleta arquivos `.desktop` recursivamente (suporta subpastas como `wine/Programs/` e `kde4/`).
pub fn collect_linux_desktop_entries_in_dir(
    dir: &Path,
    locales: &[&str],
    depth: usize,
    apps: &mut Vec<InstalledApp>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 3 {
            collect_linux_desktop_entries_in_dir(&path, locales, depth + 1, apps);
            continue;
        }
        if path.extension().map(|e| e != "desktop").unwrap_or(true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some((name, mut aliases)) = parse_desktop_entry(&text, locales) {
            for token in desktop_stem_aliases(&file_stem(&path.display().to_string())) {
                push_alias(&mut aliases, &name, &token);
            }
            apps.push(InstalledApp {
                name,
                aliases,
                launch: path.display().to_string(),
            });
        }
    }
}

/// Coleta aplicativos portáteis `.AppImage` em pastas do usuário/sistema (ex.: `~/Applications`, `~/Downloads`, `/opt`).
pub fn collect_linux_appimages_in_dir(dir: &Path, depth: usize, apps: &mut Vec<InstalledApp>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 1 {
            collect_linux_appimages_in_dir(&path, depth + 1, apps);
            continue;
        }
        let is_appimage = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("appimage"))
            .unwrap_or(false);
        if !is_appimage || !path.is_file() {
            continue;
        }
        let launch = path.display().to_string();
        let raw_stem = file_stem(&launch);
        let clean_name = clean_appimage_name(&raw_stem);
        if clean_name.is_empty() || !is_launchable_entry(&launch, &clean_name) {
            continue;
        }
        let mut aliases = Vec::new();
        push_alias(&mut aliases, &clean_name, &raw_stem);
        apps.push(InstalledApp {
            name: clean_name,
            aliases,
            launch,
        });
    }
}

/// Limpa nomes de `.AppImage` com versão/arquitetura (ex.: `Locally.Uncensored_3.0.10_amd64` -> `Locally Uncensored`).
pub fn clean_appimage_name(raw_stem: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for token in raw_stem.split(['_', '-', '.']) {
        let t = token.trim();
        if t.is_empty() {
            continue;
        }
        let low = t.to_lowercase();
        // Para ao encontrar versão numérica (ex.: 3.0.10, v1) ou arquitetura (x86_64, amd64, arm64)
        let is_version = t.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            || (low.starts_with('v') && low.len() >= 2 && low.as_bytes()[1].is_ascii_digit());
        let is_arch = matches!(low.as_str(), "amd64" | "x86" | "x64" | "x86_64" | "arm64" | "aarch64" | "linux");
        if (is_version || is_arch) && !parts.is_empty() {
            break;
        }
        parts.push(t.to_string());
    }
    parts.join(" ")
}

#[cfg(target_os = "linux")]
fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    let home = dirs::home_dir();
    let xdg_data_home = std::env::var("XDG_DATA_HOME").ok();
    let xdg_data_dirs = std::env::var("XDG_DATA_DIRS").ok();
    let roots = linux_desktop_search_dirs(
        home.as_deref(),
        xdg_data_home.as_deref(),
        xdg_data_dirs.as_deref(),
    );

    let lang = std::env::var("LANG").unwrap_or_default();
    let full = lang.split('.').next().unwrap_or("").to_string();
    let short = full.split('_').next().unwrap_or("").to_string();
    let locales: Vec<&str> = [full.as_str(), short.as_str()].into_iter().filter(|l| !l.is_empty()).collect();

    let mut apps = Vec::new();
    for dir in roots {
        collect_linux_desktop_entries_in_dir(&dir, &locales, 0, &mut apps);
    }

    // Descobre arquivos .AppImage portáteis em ~/Applications, ~/AppImages, ~/Downloads e /opt
    if let Some(ref h) = home {
        for sub in ["Applications", "AppImages", "Downloads"] {
            collect_linux_appimages_in_dir(&h.join(sub), 0, &mut apps);
        }
    }
    collect_linux_appimages_in_dir(Path::new("/opt"), 0, &mut apps);

    // Também descobre ferramentas standalone conhecidas em ~/.local/bin (ex.: VoiceStudio, jan, pzz-tools)
    if let Some(ref h) = home {
        let local_bin = h.join(".local/bin");
        if let Ok(entries) = std::fs::read_dir(&local_bin) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let standalone_known = matches!(
                    fname.to_lowercase().as_str(),
                    "voicestudio" | "jan" | "pzz-tools" | "agy"
                );
                if !standalone_known {
                    continue;
                }
                let norm = normalize(fname);
                let already_present = apps.iter().any(|a| {
                    normalize(&a.name) == norm || a.aliases.iter().any(|al| normalize(al) == norm)
                });
                if !already_present {
                    apps.push(InstalledApp {
                        name: fname.to_string(),
                        aliases: Vec::new(),
                        launch: path.display().to_string(),
                    });
                }
            }
        }
    }

    Ok(apps)
}

#[cfg(target_os = "linux")]
fn launch(app: &InstalledApp) -> Result<(), String> {
    use std::process::Stdio;

    if !app.launch.ends_with(".desktop") {
        Command::new(&app.launch)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Falha ao iniciar '{}': {}", app.name, e))?;
        return Ok(());
    }

    let desktop_text = std::fs::read_to_string(&app.launch).unwrap_or_default();
    let exec_info = parse_desktop_exec(&desktop_text);

    // Se for aplicativo de terminal (ex.: Vim), abre dentro do emulador de terminal instalado.
    if exec_info.as_ref().map(|e| e.terminal).unwrap_or(false) {
        if let Some(info) = exec_info {
            return spawn_in_linux_terminal(&info.argv, info.work_dir.as_deref(), &app.name);
        }
    }

    // 1. Tenta gtk-launch para arquivos .desktop padrão sem espaço no nome (melhor integração GNOME/Wayland).
    let id = file_stem(&app.launch);
    if !id.contains(' ') {
        let ok = Command::new("gtk-launch")
            .arg(&id)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return Ok(());
        }
    }

    // 2. Fallback direto e determinístico usando o Exec= e Path= reais do arquivo .desktop
    //    (resolve arquivos com espaço como "The Sims 4.desktop", ~/.local/share/applications e snaps).
    if let Some(info) = exec_info {
        if let Some((prog, args)) = info.argv.split_first() {
            let mut cmd = Command::new(prog);
            cmd.args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Some(dir) = &info.work_dir {
                if Path::new(dir).is_dir() {
                    cmd.current_dir(dir);
                }
            }
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
    }

    // 3. Último recurso: gio launch (usando /usr/bin/gio ou PATH)
    let gio_bin = if Path::new("/usr/bin/gio").exists() { "/usr/bin/gio" } else { "gio" };
    let ok = Command::new(gio_bin)
        .args(["launch", &app.launch])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err(format!("Não consegui abrir '{}'.", app.name))
    }
}

#[cfg(target_os = "linux")]
fn spawn_in_linux_terminal(argv: &[String], work_dir: Option<&str>, app_name: &str) -> Result<(), String> {
    use std::process::Stdio;
    for (term, sep) in [
        ("alacritty", "-e"),
        ("kitty", "-e"),
        ("wezterm", "start"),
        ("xfce4-terminal", "-e"),
        ("ptyxis", "--"),
        ("gnome-terminal", "--"),
        ("konsole", "-e"),
        ("foot", "-e"),
        ("tilix", "-e"),
        ("mate-terminal", "-e"),
        ("lxterminal", "-e"),
        ("x-terminal-emulator", "-e"),
    ] {
        let mut cmd = Command::new(term);
        if term == "xfce4-terminal" {
            cmd.arg(sep).arg(argv.join(" "));
        } else {
            cmd.arg(sep).args(argv);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(dir) = work_dir {
            if Path::new(dir).is_dir() {
                cmd.current_dir(dir);
            }
        }
        if cmd.spawn().is_ok() {
            return Ok(());
        }
    }
    Err(format!("Não encontrei um emulador de terminal para abrir '{}'.", app_name))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
pub struct DesktopExec {
    pub argv: Vec<String>,
    pub work_dir: Option<String>,
    pub terminal: bool,
}

/// Extrai `Exec=`, `Path=` e `Terminal=` do grupo `[Desktop Entry]`, limpando códigos de campo (`%U`, `%f`, etc.).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_desktop_exec(text: &str) -> Option<DesktopExec> {
    let mut in_entry = false;
    let mut exec_raw = None;
    let mut work_dir = None;
    let mut terminal = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Exec" => exec_raw = Some(value.trim().to_string()),
            "Path" => {
                let v = value.trim();
                if !v.is_empty() {
                    work_dir = Some(v.to_string());
                }
            }
            "Terminal" => terminal = value.trim().eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    let raw = exec_raw?;
    let argv: Vec<String> = split_desktop_exec(&raw)
        .into_iter()
        .filter(|tok| !is_desktop_field_code(tok))
        .collect();
    if argv.is_empty() {
        return None;
    }
    Some(DesktopExec { argv, work_dir, terminal })
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_desktop_field_code(tok: &str) -> bool {
    matches!(
        tok,
        "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%i" | "%c" | "%k" | "%v" | "%m"
    )
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn split_desktop_exec(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) if c == '\\' => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '\\' => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            None if c.is_whitespace() => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn extract_exec_aliases(exec_raw: &str) -> Vec<String> {
    let tokens = split_desktop_exec(exec_raw);
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // Caso `env KEY=VAL /path/to/bin ...`: pula `env` e atribuições KEY=VAL
    let mut idx = 0;
    if tokens.first().map(|s| s.as_str()) == Some("env") {
        idx = 1;
        while idx < tokens.len() && tokens[idx].contains('=') {
            idx += 1;
        }
    }
    let Some(first) = tokens.get(idx) else {
        return out;
    };
    let bin = Path::new(first)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| first.clone());

    // Caso `flatpak run ... --command=<cmd> <app-id>`
    if bin == "flatpak" {
        for tok in &tokens[idx + 1..] {
            if let Some(cmd) = tok.strip_prefix("--command=") {
                let cmd_base = Path::new(cmd)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| cmd.to_string());
                if !matches!(cmd_base.as_str(), "electron-wrapper" | "run" | "sh" | "bash") {
                    out.push(cmd_base);
                }
            }
        }
        return out;
    }

    // Ignora wrappers genéricos de shell/runtime como alias de app
    if !matches!(
        bin.as_str(),
        "bash" | "sh" | "env" | "python" | "python3" | "java" | "false" | "true" | "steam"
    ) {
        out.push(bin.clone());
        if let Some(stripped) = bin.strip_prefix("gnome-") {
            out.push(stripped.to_string());
        }
    }
    out
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_stem_aliases(stem: &str) -> Vec<String> {
    let mut out = Vec::new();
    // Ex.: `gimp_gimp` -> `gimp`; `dbeaver-ce_dbeaver-ce` -> `dbeaver-ce`; `org.gnome.Nautilus` -> `Nautilus`
    if let Some((left, right)) = stem.split_once('_') {
        if left.eq_ignore_ascii_case(right) && left.len() >= 3 {
            out.push(left.to_string());
        }
    }
    if let Some(last) = stem.rsplit('.').next() {
        if stem.contains('.') && last.len() >= 3 && !last.eq_ignore_ascii_case("Application") {
            out.push(last.to_string());
        }
    }
    out
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_dummy_exec(exec_raw: &str) -> bool {
    let tokens = split_desktop_exec(exec_raw);
    let Some(first) = tokens.first() else {
        return true;
    };
    let bin = Path::new(first)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| first.clone());
    matches!(bin.as_str(), "false" | "true")
}

/// Extrai o nome executável principal de um `.desktop` para correlacionar processos em execução no Linux/Wayland.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn desktop_process_hints(app: &InstalledApp) -> Vec<String> {
    let mut hints = Vec::new();
    if app.launch.ends_with(".desktop") {
        if let Ok(text) = std::fs::read_to_string(&app.launch) {
            if let Some(exec) = parse_desktop_exec(&text) {
                for a in extract_exec_aliases(&exec.argv.join(" ")) {
                    hints.push(a.to_lowercase());
                }
            }
        }
    } else if let Some(bin) = Path::new(&app.launch).file_name().and_then(|s| s.to_str()) {
        hints.push(bin.to_lowercase());
    }
    hints.push(normalize(&app.name));
    for al in &app.aliases {
        hints.push(normalize(al));
    }
    hints
}

/// Reads the `[Desktop Entry]` group of a `.desktop` file: (name, aliases), or `None` for hidden/dummy entries.
/// Prefers the localized `Name[pt_BR]`/`Name[pt]` and keeps plain `Name`, `GenericName` and binary name as aliases.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_desktop_entry(text: &str, locales: &[&str]) -> Option<(String, Vec<String>)> {
    let mut in_entry = false;
    let mut kind = None;
    let mut name = None;
    let mut generic = None;
    let mut exec_raw = None;
    let mut localized_name: Option<(usize, String)> = None;
    let mut localized_generic: Option<(usize, String)> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim().to_string());
        match key {
            "Type" => kind = Some(value),
            "Name" => name = Some(value),
            "GenericName" => generic = Some(value),
            "Exec" => exec_raw = Some(value),
            "NoDisplay" | "Hidden" if value.eq_ignore_ascii_case("true") => return None,
            _ => {
                for (rank, locale) in locales.iter().enumerate() {
                    let slot = if key == format!("Name[{locale}]") {
                        &mut localized_name
                    } else if key == format!("GenericName[{locale}]") {
                        &mut localized_generic
                    } else {
                        continue;
                    };
                    if slot.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                        *slot = Some((rank, value.clone()));
                    }
                }
            }
        }
    }
    if kind.as_deref() != Some("Application") {
        return None;
    }
    if let Some(ref ex) = exec_raw {
        if is_dummy_exec(ex) {
            return None;
        }
    }
    let base = name?;
    let shown = localized_name.map(|(_, n)| n).unwrap_or_else(|| base.clone());
    let mut aliases = Vec::new();
    push_alias(&mut aliases, &shown, &base);
    for g in [localized_generic.map(|(_, g)| g), generic].into_iter().flatten() {
        push_alias(&mut aliases, &shown, &g);
    }
    if let Some(ref ex) = exec_raw {
        for bin in extract_exec_aliases(ex) {
            push_alias(&mut aliases, &shown, &bin);
        }
    }
    Some((shown, aliases))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, aliases: &[&str]) -> InstalledApp {
        InstalledApp {
            name: name.to_string(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            launch: format!("/Applications/{name}.app"),
        }
    }

    fn catalog() -> Vec<InstalledApp> {
        vec![
            app("Calculadora", &["Calculator"]),
            app("Ajustes do Sistema", &["System Settings"]),
            app("Monitor de Atividade", &["Activity Monitor"]),
            app("Microsoft Excel", &[]),
            app("Microsoft Word", &[]),
            app("WordPad", &[]),
            app("Google Chrome", &[]),
            app("Visual Studio Code", &[]),
            app("Terminal", &[]),
            app("Microsoft Teams", &[]),
            app("TV", &[]),
        ]
    }

    fn found(query: &str) -> Option<String> {
        best_match(query, &catalog()).map(|a| a.name.clone())
    }

    #[test]
    fn matches_installed_apps_by_localized_name_alias_word_or_typo() {
        assert_eq!(found("calculadora").as_deref(), Some("Calculadora"));
        assert_eq!(found("Calculator").as_deref(), Some("Calculadora"));
        assert_eq!(found("calculdora").as_deref(), Some("Calculadora"));
        assert_eq!(found("Excel").as_deref(), Some("Microsoft Excel"));
        // A palavra inteira vence o começo de outro nome.
        assert_eq!(found("word").as_deref(), Some("Microsoft Word"));
        assert_eq!(found("chrome").as_deref(), Some("Google Chrome"));
        assert_eq!(found("teams").as_deref(), Some("Microsoft Teams"));
        assert_eq!(found("terminal.app").as_deref(), Some("Terminal"));
    }

    #[test]
    fn understands_common_names_and_accents() {
        assert_eq!(found("configurações").as_deref(), Some("Ajustes do Sistema"));
        assert_eq!(found("Preferências do Sistema").as_deref(), Some("Ajustes do Sistema"));
        assert_eq!(found("vs code").as_deref(), Some("Visual Studio Code"));
        assert_eq!(found("gerenciador de tarefas").as_deref(), Some("Monitor de Atividade"));
    }

    #[test]
    fn does_not_guess_when_nothing_is_close() {
        assert_eq!(found("xpto"), None);
        assert_eq!(found(""), None);
        // Nome curto ("TV") não casa com qualquer frase que contenha "tv".
        assert_eq!(found("tvz"), None);
        let apps = catalog();
        let similar = ranked("micro", &apps, SUGGEST_MIN);
        assert!(!similar.is_empty());
        assert!(similar.iter().all(|(_, a)| a.name.starts_with("Microsoft")));
    }

    #[test]
    fn normalize_strips_accents_symbols_and_bundle_suffix() {
        assert_eq!(normalize("  Ajustes do Sistema.app "), "ajustes do sistema");
        assert_eq!(normalize("Configurações!"), "configuracoes");
        assert_eq!(normalize("Cisco Secure Client - DART"), "cisco secure client dart");
    }

    #[test]
    fn skips_helpers_and_uninstallers() {
        assert!(!is_launchable_entry("/Applications/Xcode.app/Contents/Applications/Instruments.app", "Instruments"));
        assert!(!is_launchable_entry("/Applications/Uninstall Foo.app", "Uninstall Foo"));
        assert!(is_launchable_entry("/Applications/Slack.app", "Slack"));
    }

    #[test]
    fn parses_localized_desktop_entries_and_skips_hidden_ones() {
        let firefox = "[Desktop Entry]\nType=Application\nName=Firefox\nName[pt_BR]=Navegador Firefox\nGenericName=Web Browser\nGenericName[pt]=Navegador\nExec=firefox %u\n[Desktop Action new-window]\nName=New Window\n";
        assert_eq!(
            parse_desktop_entry(firefox, &["pt_BR", "pt"]),
            Some((
                "Navegador Firefox".to_string(),
                vec![
                    "Firefox".to_string(),
                    "Navegador".to_string(),
                    "Web Browser".to_string(),
                    "firefox".to_string(),
                ]
            ))
        );
        assert_eq!(parse_desktop_entry("[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n", &[]), None);
        assert_eq!(parse_desktop_entry("[Desktop Entry]\nType=Link\nName=Docs\n", &[]), None);
        // Entradas dummy com Exec=/usr/bin/false (ex.: chromium_daemon.desktop) são ignoradas.
        assert_eq!(
            parse_desktop_entry("[Desktop Entry]\nType=Application\nName=Chromium\nExec=/usr/bin/false\n", &[]),
            None
        );
    }

    #[test]
    fn matches_linux_installed_tools_with_portuguese_aliases_and_exec_names() {
        let linux_apps = vec![
            app("Calculator", &["gnome-calculator"]),
            app("Files", &["nautilus"]),
            app("Settings", &["gnome-control-center"]),
            app("Resources", &["resources"]),
            app("Programa de manipulação de imagem do GNU", &["GNU Image Manipulation Program", "gimp"]),
            app("LibreOffice Calc", &["libreoffice"]),
            app("LibreOffice Writer", &["libreoffice"]),
            app("LibreOffice Impress", &["libreoffice"]),
            app("dbeaver-ce", &["dbeaver"]),
            app("OBS Studio", &["obs-studio"]),
            app("PZZ Tools", &["pzz-tools"]),
            app("The Sims™ 4", &[]),
            app("Oracle VirtualBox", &["VirtualBox"]),
            app("DB Browser for SQLite", &["sqlitebrowser"]),
            app("Podman Desktop", &[]),
        ];
        let pick = |q: &str| best_match(q, &linux_apps).map(|a| a.name.clone());
        assert_eq!(pick("calculadora").as_deref(), Some("Calculator"));
        assert_eq!(pick("arquivos").as_deref(), Some("Files"));
        assert_eq!(pick("configurações").as_deref(), Some("Settings"));
        assert_eq!(pick("gerenciador de tarefas").as_deref(), Some("Resources"));
        assert_eq!(pick("gimp").as_deref(), Some("Programa de manipulação de imagem do GNU"));
        assert_eq!(pick("excel").as_deref(), Some("LibreOffice Calc"));
        assert_eq!(pick("word").as_deref(), Some("LibreOffice Writer"));
        assert_eq!(pick("slides").as_deref(), Some("LibreOffice Impress"));
        assert_eq!(pick("apresentação").as_deref(), Some("LibreOffice Impress"));
        assert_eq!(pick("apresentações").as_deref(), Some("LibreOffice Impress"));
        assert_eq!(pick("apresentação de slides").as_deref(), Some("LibreOffice Impress"));
        assert_eq!(pick("presentation").as_deref(), Some("LibreOffice Impress"));
        assert_eq!(pick("powerpoint").as_deref(), Some("LibreOffice Impress"));
        assert_eq!(pick("impress").as_deref(), Some("LibreOffice Impress"));
        assert_eq!(pick("dbeaver").as_deref(), Some("dbeaver-ce"));
        assert_eq!(pick("obs").as_deref(), Some("OBS Studio"));
        assert_eq!(pick("pzz").as_deref(), Some("PZZ Tools"));
        assert_eq!(pick("the sims").as_deref(), Some("The Sims™ 4"));
        assert_eq!(pick("virtualbox").as_deref(), Some("Oracle VirtualBox"));
        assert_eq!(pick("sqlite").as_deref(), Some("DB Browser for SQLite"));
        assert_eq!(pick("podman").as_deref(), Some("Podman Desktop"));
    }

    #[test]
    fn parses_desktop_exec_quotes_field_codes_and_workdir() {
        let entry = "[Desktop Entry]\nType=Application\nName=vidIQ\nExec=/opt/google/chrome/google-chrome \"--profile-directory=Profile 1\" --app-id=abc %U\nPath=/tmp\nTerminal=false\n";
        let parsed = parse_desktop_exec(entry).unwrap();
        assert_eq!(
            parsed.argv,
            vec!["/opt/google/chrome/google-chrome", "--profile-directory=Profile 1", "--app-id=abc"]
        );
        assert_eq!(parsed.work_dir.as_deref(), Some("/tmp"));
        assert!(!parsed.terminal);
    }

    #[test]
    fn bare_app_query_matches_direct_app_names_and_rejects_chat_sentences() {
        assert!(looks_like_bare_app_query("calculadora"));
        assert!(looks_like_bare_app_query("Visual Studio Code"));
        assert!(looks_like_bare_app_query("gimp"));
        assert!(!looks_like_bare_app_query("oi"));
        assert!(!looks_like_bare_app_query("bom dia"));
        assert!(!looks_like_bare_app_query("explique memoria virtual"));
        assert!(!looks_like_bare_app_query("calculadora?"));
        assert!(!looks_like_bare_app_query("como funciona o linux no notebook"));

        let linux_apps = vec![
            app("Calculator", &["gnome-calculator"]),
            app("Programa de manipulação de imagem do GNU", &["gimp"]),
            app("Google Chrome", &["google-chrome-stable"]),
        ];
        assert_eq!(
            ranked("calculadora", &linux_apps, BARE_MATCH_MIN).first().map(|(_, a)| a.name.as_str()),
            Some("Calculator")
        );
        assert_eq!(
            ranked("gimp", &linux_apps, BARE_MATCH_MIN).first().map(|(_, a)| a.name.as_str()),
            Some("Programa de manipulação de imagem do GNU")
        );
        assert_eq!(
            ranked("chrome", &linux_apps, BARE_MATCH_MIN).first().map(|(_, a)| a.name.as_str()),
            Some("Google Chrome")
        );
    }

    #[test]
    fn discovers_all_linux_extensions_apt_snap_flatpak_nixos_wine_kde_and_appimage() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        // 1. Verifica resolução de caminhos para Debian/Ubuntu/Asmonux, Fedora, Arch, NixOS, Guix, Flatpak e Snap
        let search_dirs = linux_desktop_search_dirs(
            Some(root),
            None,
            Some("/run/current-system/sw/share:/usr/share/fedora:/var/lib/flatpak/exports/share"),
        );
        assert!(search_dirs.iter().any(|p| p.ends_with(".local/share/applications")));
        assert!(search_dirs.iter().any(|p| p.ends_with(".nix-profile/share/applications")));
        assert!(search_dirs.iter().any(|p| p.ends_with(".guix-profile/share/applications")));
        assert!(search_dirs.iter().any(|p| p == Path::new("/run/current-system/sw/share/applications")));
        assert!(search_dirs.iter().any(|p| p == Path::new("/usr/share/fedora/applications")));
        assert!(search_dirs.iter().any(|p| p == Path::new("/var/lib/snapd/desktop/applications")));

        // 2. Simula árvore completa de .desktop (APT/RPM/Pacman, Flatpak, Snap + dummy false, Wine subpasta, KDE subpasta)
        let apps_dir = root.join("applications");
        let wine_sub = apps_dir.join("wine/Programs/Finance");
        let kde_sub = apps_dir.join("kde4");
        std::fs::create_dir_all(&wine_sub).unwrap();
        std::fs::create_dir_all(&kde_sub).unwrap();

        std::fs::write(
            apps_dir.join("org.gnome.Calculator.desktop"),
            "[Desktop Entry]\nType=Application\nName=Calculator\nExec=gnome-calculator\n",
        ).unwrap();
        std::fs::write(
            apps_dir.join("com.jeffser.Alpaca.desktop"),
            "[Desktop Entry]\nType=Application\nName=Alpaca\nExec=/usr/bin/flatpak run --branch=stable --command=alpaca com.jeffser.Alpaca\n",
        ).unwrap();
        std::fs::write(
            apps_dir.join("gimp_gimp.desktop"),
            "[Desktop Entry]\nType=Application\nName=GNU Image Manipulation Program\nName[pt_BR]=Programa de manipulação de imagem do GNU\nExec=/snap/bin/gimp %U\n",
        ).unwrap();
        std::fs::write(
            apps_dir.join("chromium_daemon.desktop"),
            "[Desktop Entry]\nType=Application\nName=Chromium\nExec=/usr/bin/false\n",
        ).unwrap();
        std::fs::write(
            wine_sub.join("metatrader.desktop"),
            "[Desktop Entry]\nType=Application\nName=MetaTrader 5\nExec=env WINEPREFIX=/tmp/mt5 wine terminal64.exe\n",
        ).unwrap();
        std::fs::write(
            kde_sub.join("okular.desktop"),
            "[Desktop Entry]\nType=Application\nName=Okular\nGenericName[pt_BR]=Visualizador de documentos\nExec=okular %U\n",
        ).unwrap();

        let mut discovered = Vec::new();
        collect_linux_desktop_entries_in_dir(&apps_dir, &["pt_BR", "pt"], 0, &mut discovered);

        // 3. Simula AppImages em ~/Applications
        let appimg_dir = root.join("Applications");
        std::fs::create_dir_all(&appimg_dir).unwrap();
        std::fs::write(appimg_dir.join("Locally.Uncensored_3.0.10_amd64.AppImage"), b"bin").unwrap();
        std::fs::write(appimg_dir.join("Obsidian-1.7.7-x86_64.AppImage"), b"bin").unwrap();
        collect_linux_appimages_in_dir(&appimg_dir, 0, &mut discovered);

        // Validações
        assert_eq!(best_match("calculadora", &discovered).map(|a| a.name.as_str()), Some("Calculator"));
        assert_eq!(best_match("alpaca", &discovered).map(|a| a.name.as_str()), Some("Alpaca"));
        assert_eq!(
            best_match("gimp", &discovered).map(|a| a.name.as_str()),
            Some("Programa de manipulação de imagem do GNU")
        );
        assert_eq!(best_match("metatrader", &discovered).map(|a| a.name.as_str()), Some("MetaTrader 5"));
        assert_eq!(best_match("okular", &discovered).map(|a| a.name.as_str()), Some("Okular"));
        assert_eq!(best_match("locally uncensored", &discovered).map(|a| a.name.as_str()), Some("Locally Uncensored"));
        assert_eq!(best_match("obsidian", &discovered).map(|a| a.name.as_str()), Some("Obsidian"));
        // Dummy Exec=/usr/bin/false NÃO pode ser descoberto!
        assert!(best_match("chromium", &discovered).is_none());
    }

    #[test]
    fn discovers_all_windows_extensions_lnk_url_appref_portable_exe_and_uwp_start_apps() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        // 1. Start Menu (.lnk, .url, .appref-ms, .cmd e lixo Uninstall.lnk que deve ser filtrado)
        let start_menu = root.join("StartMenu");
        let steam_sub = start_menu.join("Steam");
        std::fs::create_dir_all(&steam_sub).unwrap();
        std::fs::write(start_menu.join("Google Chrome.lnk"), b"lnk").unwrap();
        std::fs::write(start_menu.join("Uninstall Chrome.lnk"), b"lnk").unwrap();
        std::fs::write(steam_sub.join("Counter-Strike 2.url"), b"[InternetShortcut]").unwrap();
        std::fs::write(start_menu.join("Azure Data Studio.appref-ms"), b"clickonce").unwrap();
        std::fs::write(start_menu.join("PZZ Tools.cmd"), b"@echo off").unwrap();

        // 2. Portable EXEs (%LOCALAPPDATA%\Programs + Scoop shims) + lixo que deve ser ignorado
        let programs = root.join("Programs");
        let vscode_dir = programs.join("Microsoft VS Code");
        std::fs::create_dir_all(&vscode_dir).unwrap();
        std::fs::write(vscode_dir.join("Code.exe"), b"mz").unwrap();
        std::fs::write(vscode_dir.join("unins000.exe"), b"mz").unwrap();
        std::fs::write(vscode_dir.join("Update.exe"), b"mz").unwrap();
        let scoop = root.join("shims");
        std::fs::create_dir_all(&scoop).unwrap();
        std::fs::write(scoop.join("envars.exe"), b"mz").unwrap();

        // 3. Get-StartApps JSON (UWP / Microsoft Store / MSIX apps)
        let start_apps_json = r#"[
            {"Name":"Calculadora","AppID":"Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"},
            {"Name":"Configurações","AppID":"windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"},
            {"Name":"WhatsApp","AppID":"5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"},
            {"Name":"Spotify","AppID":"SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"},
            {"Name":"Uninstall Helper","AppID":"Bad.Uninstaller"}
        ]"#;

        let mut discovered = parse_windows_start_apps_json(start_apps_json);
        collect_windows_shortcuts_in_dir(&start_menu, 0, &mut discovered);
        collect_windows_portable_exes_in_dir(&programs, 0, &mut discovered);
        collect_windows_portable_exes_in_dir(&scoop, 0, &mut discovered);

        // Validações de todos os formatos Windows!
        assert_eq!(best_match("calculadora", &discovered).map(|a| a.name.as_str()), Some("Calculadora"));
        assert!(best_match("calculadora", &discovered).unwrap().launch.starts_with("shell:AppsFolder\\Microsoft.WindowsCalculator"));
        assert_eq!(best_match("configurações", &discovered).map(|a| a.name.as_str()), Some("Configurações"));
        assert_eq!(best_match("whatsapp", &discovered).map(|a| a.name.as_str()), Some("WhatsApp"));
        assert_eq!(best_match("spotify", &discovered).map(|a| a.name.as_str()), Some("Spotify"));
        assert_eq!(best_match("chrome", &discovered).map(|a| a.name.as_str()), Some("Google Chrome"));
        assert_eq!(best_match("counter strike", &discovered).map(|a| a.name.as_str()), Some("Counter-Strike 2"));
        assert_eq!(best_match("azure data studio", &discovered).map(|a| a.name.as_str()), Some("Azure Data Studio"));
        assert_eq!(best_match("pzz", &discovered).map(|a| a.name.as_str()), Some("PZZ Tools"));
        assert_eq!(best_match("code", &discovered).map(|a| a.name.as_str()), Some("Microsoft VS Code"));
        assert_eq!(best_match("envars", &discovered).map(|a| a.name.as_str()), Some("envars"));

        // Desinstaladores / updaters NUNCA entram no catálogo
        assert!(!discovered.iter().any(|a| a.name.to_lowercase().contains("unins") || a.name.to_lowercase().contains("update")));
    }

    #[test]
    fn maps_libreoffice_and_microsoft_office_equivalents_by_installed_suite() {
        let mk = |name: &str| InstalledApp {
            name: name.to_string(),
            aliases: Vec::new(),
            launch: format!("/apps/{}", name),
        };

        // Máquina com LibreOffice (ex.: Linux/Asmonux/Windows sem MS Office)
        let lo_suite = vec![
            mk("LibreOffice"),
            mk("LibreOffice Calc"),
            mk("LibreOffice Writer"),
            mk("LibreOffice Impress"),
            mk("LibreOffice Draw"),
            mk("LibreOffice Base"),
        ];
        assert_eq!(best_match("planilha", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Calc"));
        assert_eq!(best_match("uma planilha", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Calc"));
        assert_eq!(best_match("excel", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Calc"));
        assert_eq!(best_match("word", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Writer"));
        assert_eq!(best_match("documento", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Writer"));
        assert_eq!(best_match("powerpoint", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Impress"));
        assert_eq!(best_match("apresentação", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Impress"));
        assert_eq!(best_match("visio", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Draw"));
        assert_eq!(best_match("access", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice Base"));
        assert_eq!(best_match("pacote office", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice"));
        assert_eq!(best_match("microsoft office", &lo_suite).map(|a| a.name.as_str()), Some("LibreOffice"));

        // Máquina com Pacote Microsoft Office (ex.: Windows/macOS sem LibreOffice)
        let ms_suite = vec![
            mk("Microsoft 365"),
            mk("Microsoft Excel"),
            mk("Microsoft Word"),
            mk("Microsoft PowerPoint"),
            mk("Microsoft Access"),
        ];
        assert_eq!(best_match("planilha", &ms_suite).map(|a| a.name.as_str()), Some("Microsoft Excel"));
        assert_eq!(best_match("calc", &ms_suite).map(|a| a.name.as_str()), Some("Microsoft Excel"));
        assert_eq!(best_match("writer", &ms_suite).map(|a| a.name.as_str()), Some("Microsoft Word"));
        assert_eq!(best_match("impress", &ms_suite).map(|a| a.name.as_str()), Some("Microsoft PowerPoint"));
        assert_eq!(best_match("base", &ms_suite).map(|a| a.name.as_str()), Some("Microsoft Access"));
        assert_eq!(best_match("libreoffice", &ms_suite).map(|a| a.name.as_str()), Some("Microsoft 365"));
        assert_eq!(best_match("pacote office", &ms_suite).map(|a| a.name.as_str()), Some("Microsoft 365"));

        // Máquina com AMBAS as suítes: pedido específico respeita a marca pedida!
        let both = [lo_suite.as_slice(), ms_suite.as_slice()].concat();
        assert_eq!(best_match("excel", &both).map(|a| a.name.as_str()), Some("Microsoft Excel"));
        assert_eq!(best_match("calc", &both).map(|a| a.name.as_str()), Some("LibreOffice Calc"));
        assert!(best_match("planilha", &both).is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn live_linux_host_discovery_finds_installed_apps_and_asmonux_tools() {
        let apps = refresh_installed_apps().unwrap();
        assert!(!apps.is_empty(), "deveria descobrir aplicativos instalados no Linux");
        // Se algum app comum estiver instalado neste host, garante que o matching funciona
        for candidate in ["calculadora", "arquivos", "configuracoes"] {
            if let Some(m) = best_match(candidate, &apps) {
                assert!(!m.launch.is_empty());
            }
        }
    }
}
