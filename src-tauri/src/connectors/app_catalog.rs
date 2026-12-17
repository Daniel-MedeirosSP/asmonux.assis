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
    let mut apps = scan_installed_apps()?;
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps.dedup_by(|a, b| a.name == b.name);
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

/// Common names people use for apps whose real name is different.
const SYNONYMS: &[(&str, &str)] = &[
    ("configuracoes", "ajustes do sistema"),
    ("configuracoes do sistema", "ajustes do sistema"),
    ("preferencias", "ajustes do sistema"),
    ("preferencias do sistema", "ajustes do sistema"),
    ("ajustes", "ajustes do sistema"),
    ("settings", "system settings"),
    ("vscode", "visual studio code"),
    ("vs code", "visual studio code"),
    ("explorador de arquivos", "finder"),
    ("gerenciador de tarefas", "monitor de atividade"),
    ("monitor do sistema", "monitor de atividade"),
];

pub fn best_match<'a>(query: &str, apps: &'a [InstalledApp]) -> Option<&'a InstalledApp> {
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
    if let Some((_, target)) = SYNONYMS.iter().find(|(from, _)| *from == q) {
        queries.push(target.to_string());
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

/// Skips helper bundles shipped inside other apps and uninstallers.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn is_launchable_entry(path: &str, name: &str) -> bool {
    let lower = name.to_lowercase();
    let nested = path.trim_end_matches(".app").contains(".app/");
    !nested && !lower.starts_with("uninstall") && !lower.starts_with("desinstalar")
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
    let mut roots = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Ok(base) = std::env::var(var) {
            roots.push(Path::new(&base).join("Microsoft\\Windows\\Start Menu\\Programs"));
        }
    }
    let mut apps = Vec::new();
    for root in roots {
        collect_shortcuts(&root, 0, &mut apps);
    }
    Ok(apps)
}

#[cfg(target_os = "windows")]
fn collect_shortcuts(dir: &Path, depth: usize, apps: &mut Vec<InstalledApp>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 3 {
            collect_shortcuts(&path, depth + 1, apps);
        } else if path.extension().map(|e| e.eq_ignore_ascii_case("lnk")).unwrap_or(false) {
            let launch = path.display().to_string();
            let name = file_stem(&launch);
            if is_launchable_entry(&launch, &name) {
                apps.push(InstalledApp { name, aliases: Vec::new(), launch });
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn launch(app: &InstalledApp) -> Result<(), String> {
    // explorer abre o atalho sem passar o caminho por um shell.
    Command::new("explorer")
        .arg(&app.launch)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Falha ao abrir '{}': {}", app.name, e))
}

#[cfg(target_os = "linux")]
fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    let mut roots = vec![
        "/usr/share/applications".to_string(),
        "/usr/local/share/applications".to_string(),
        "/var/lib/flatpak/exports/share/applications".to_string(),
        "/var/lib/snapd/desktop/applications".to_string(),
    ];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".local/share/applications").display().to_string());
        roots.push(home.join(".local/share/flatpak/exports/share/applications").display().to_string());
    }
    let lang = std::env::var("LANG").unwrap_or_default();
    let full = lang.split('.').next().unwrap_or("").to_string();
    let short = full.split('_').next().unwrap_or("").to_string();
    let locales: Vec<&str> = [full.as_str(), short.as_str()].into_iter().filter(|l| !l.is_empty()).collect();

    let mut apps = Vec::new();
    for dir in roots {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e != "desktop").unwrap_or(true) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some((name, aliases)) = parse_desktop_entry(&text, &locales) {
                apps.push(InstalledApp { name, aliases, launch: path.display().to_string() });
            }
        }
    }
    Ok(apps)
}

#[cfg(target_os = "linux")]
fn launch(app: &InstalledApp) -> Result<(), String> {
    let id = file_stem(&app.launch);
    let launched = Command::new("gtk-launch")
        .arg(&id)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        || Command::new("gio")
            .args(["launch", &app.launch])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    if launched {
        Ok(())
    } else {
        Err(format!("Não consegui abrir '{}' (instale gtk-launch ou gio).", app.name))
    }
}

/// Reads the `[Desktop Entry]` group of a `.desktop` file: (name, aliases), or `None` for hidden entries.
/// Prefers the localized `Name[pt_BR]`/`Name[pt]` and keeps the plain `Name` and `GenericName` as aliases.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_desktop_entry(text: &str, locales: &[&str]) -> Option<(String, Vec<String>)> {
    let mut in_entry = false;
    let mut kind = None;
    let mut name = None;
    let mut generic = None;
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
    let base = name?;
    let shown = localized_name.map(|(_, n)| n).unwrap_or_else(|| base.clone());
    let mut aliases = Vec::new();
    push_alias(&mut aliases, &shown, &base);
    for g in [localized_generic.map(|(_, g)| g), generic].into_iter().flatten() {
        push_alias(&mut aliases, &shown, &g);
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
                vec!["Firefox".to_string(), "Navegador".to_string(), "Web Browser".to_string()]
            ))
        );
        assert_eq!(parse_desktop_entry("[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n", &[]), None);
        assert_eq!(parse_desktop_entry("[Desktop Entry]\nType=Link\nName=Docs\n", &[]), None);
    }
}
