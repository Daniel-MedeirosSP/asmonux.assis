//! Detector automático de Sistema Operacional, ambiente gráfico, gerenciadores de pacotes
//! e catálogo de aplicativos/ferramentas chamáveis pelo Asmonux.Assis em qualquer máquina
//! (Linux/Asmonux/Ubuntu/Debian/Fedora/Arch, macOS ou Windows).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use super::app_catalog::{
    describe_installed_office_suite, installed_apps, normalize, refresh_installed_apps,
    InstalledApp,
};
use super::asmonux::inspect_asmonux_ecosystem;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsProfile {
    /// Família do S.O.: `"linux"`, `"macos"` ou `"windows"`.
    pub family: String,
    /// Nome legível da distro ou versão (ex.: `"Ubuntu 26.04"`, `"Asmonux OS"`, `"macOS"`, `"Windows"`).
    pub pretty_name: String,
    /// ID curto da distro no Linux (`"ubuntu"`, `"debian"`, `"asmonux"`, `"fedora"`, `"arch"`, etc.).
    pub distro_id: String,
    /// Arquitetura da CPU (`"x86_64"`, `"aarch64"`).
    pub arch: String,
    /// Ambiente gráfico detectado (`"GNOME"`, `"XFCE"`, `"KDE"`, `"Aqua"`, `"Win32"`, etc.).
    pub desktop_env: String,
    /// Servidor gráfico (`"wayland"`, `"x11"`, `"quartz"`, `"win32"`).
    pub display_server: String,
    /// Gerenciadores de pacotes disponíveis nesta máquina (`apt`, `flatpak`, `snap`, `brew`, `winget`, etc.).
    pub package_managers: Vec<String>,
    /// Emulador de terminal preferencial detectado.
    pub preferred_terminal: String,
    /// Lançador nativo detectado (`gtk-launch`, `gio`, `xdg-open`, `open`, `explorer`).
    pub native_launcher: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallableAppEntry {
    pub name: String,
    pub aliases: Vec<String>,
    pub category: String,
    pub launch: String,
    pub call_example: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemEnvironmentProfile {
    pub detected_at: DateTime<Utc>,
    pub os: OsProfile,
    pub total_apps: usize,
    pub categories: BTreeMap<String, usize>,
    pub apps: Vec<CallableAppEntry>,
}

static ENV_CACHE: Mutex<Option<SystemEnvironmentProfile>> = Mutex::new(None);

/// Detecta o S.O. atual e todos os aplicativos/ferramentas que o assistente consegue chamar.
/// Quando `force_refresh` é `true`, refaz a varredura do disco e atualiza o cache + arquivo de perfil.
pub fn detect_os_and_apps(
    force_refresh: bool,
    save_dir: Option<&Path>,
) -> Result<SystemEnvironmentProfile, String> {
    if !force_refresh {
        if let Ok(guard) = ENV_CACHE.lock() {
            if let Some(cached) = guard.as_ref() {
                return Ok(cached.clone());
            }
        }
    }

    let os = detect_os_profile();
    let raw_apps = if force_refresh {
        refresh_installed_apps()?
    } else {
        installed_apps()?
    };

    let mut apps = build_callable_entries(raw_apps);

    // Garante que as aplicações nativas do ecossistema Asmonux disponíveis também figurem no perfil chamável.
    let eco = inspect_asmonux_ecosystem();
    for a in eco.apps {
        if !a.available || a.id == "asmonux-os" || a.id == "asmonux-assis" {
            continue;
        }
        let norm_name = normalize(&a.name);
        let already = apps.iter().any(|e| {
            normalize(&e.name) == norm_name
                || e.aliases.iter().any(|al| normalize(al) == norm_name)
                || normalize(&e.name) == normalize(&a.id)
        });
        if !already {
            apps.push(CallableAppEntry {
                call_example: format!("abra o {}", a.name),
                name: a.name,
                aliases: vec![a.id],
                category: "Asmonux".to_string(),
                launch: a.path_or_endpoint,
            });
        }
    }

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let mut categories: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &apps {
        *categories.entry(entry.category.clone()).or_insert(0) += 1;
    }

    let profile = SystemEnvironmentProfile {
        detected_at: Utc::now(),
        os,
        total_apps: apps.len(),
        categories,
        apps,
    };

    if let Some(dir) = save_dir {
        let _ = save_profile(dir, &profile);
    }

    if let Ok(mut guard) = ENV_CACHE.lock() {
        *guard = Some(profile.clone());
    }

    Ok(profile)
}

fn save_profile(dir: &Path, profile: &SystemEnvironmentProfile) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("environment_profile.json");
    let json = serde_json::to_string_pretty(profile).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(())
}

fn build_callable_entries(raw_apps: Vec<InstalledApp>) -> Vec<CallableAppEntry> {
    raw_apps
        .into_iter()
        .map(|app| {
            let category = classify_app_category(&app.name, &app.aliases, &app.launch).to_string();
            let call_example = format!("abra o {}", app.name);
            CallableAppEntry {
                name: app.name,
                aliases: app.aliases,
                category,
                launch: app.launch,
                call_example,
            }
        })
        .collect()
}

pub fn classify_app_category(name: &str, aliases: &[String], launch: &str) -> &'static str {
    let joined = format!(
        "{} {} {}",
        normalize(name),
        aliases.iter().map(|a| normalize(a)).collect::<Vec<_>>().join(" "),
        launch.to_lowercase()
    );

    if contains_any(&joined, &["pzz", "envars", "hermes", "asmosys", "asmonux", "linuxtoys", "liberar porta"]) {
        return "Asmonux";
    }
    if contains_any(
        &joined,
        &[
            "chrome", "firefox", "chromium", "vivaldi", "opera", "librewolf", "mullvad",
            "safari", "edge", "brave", "tor browser", "browser", "navegador",
        ],
    ) {
        return "Navegadores";
    }
    if contains_any(
        &joined,
        &[
            "code", "vscode", "antigravity", "intellij", "android studio", "dbeaver",
            "sqlite", "mongodb", "mysql", "squirrel", "insomnia", "podman", "docker",
            "virtualbox", "vim", "neovim", "terminal", "ptyxis", "alacritty", "claude",
            "alpaca", "pinokio", "mobirise", "notepad", "gedit", "text editor", "obsidian",
            "super productivity", "sysprof", "jan",
        ],
    ) {
        return "Desenvolvimento";
    }
    if contains_any(
        &joined,
        &[
            "libreoffice", "excel", "word", "powerpoint", "writer", "impress",
            "document viewer", "evince", "papers", "mupdf", "calendar", "gnote", "scanner",
        ],
    ) {
        return "Escritório";
    }
    if contains_any(
        &joined,
        &[
            "blender", "gimp", "manipulacao de imagem", "obs", "audacity", "openshot",
            "vlc", "rhythmbox", "shotwell", "image viewer", "loupe", "video player",
            "showtime", "lmms", "tuxguitar", "zynaddsubfx", "plex", "voicestudio", "camera", "snapshot",
            "paint", "mspaint", "spotify", "fotos", "photos",
        ],
    ) {
        return "Mídia & 3D";
    }
    if contains_any(&joined, &["telegram", "thunderbird", "slack", "teams", "discord", "mail", "whatsapp", "outlook"]) {
        return "Comunicação";
    }
    if contains_any(&joined, &["steam", "sims", "minecraft", "proton", "wine", "sober", "vinegar", "game", "xbox"]) {
        return "Jogos";
    }
    if contains_any(
        &joined,
        &[
            "settings", "ajustes", "configuracoes", "calculator", "calculadora", "files", "nautilus", "finder", "explorer",
            "disks", "baobab", "resources", "monitor", "taskmgr", "task manager", "keepass", "seahorse", "remmina",
            "teamviewer", "backup", "deja dup", "software", "snap store", "microsoft store", "update", "firmware",
            "network", "clocks", "fonts", "logs", "file roller", "transmission", "utorrent", "powershell", "cmd",
        ],
    ) {
        return "Sistema & Utilitários";
    }
    "Outros"
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn bin_exists(name: &str) -> bool {
    #[cfg(target_os = "windows")]
    let candidates: Vec<String> = if name.contains('.') {
        vec![name.to_string()]
    } else {
        vec![
            format!("{}.exe", name),
            format!("{}.cmd", name),
            format!("{}.bat", name),
            name.to_string(),
        ]
    };
    #[cfg(not(target_os = "windows"))]
    let candidates: Vec<String> = vec![name.to_string()];

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for c in &candidates {
                if dir.join(c).is_file() {
                    return true;
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if Path::new("/usr/bin").join(name).is_file()
            || Path::new("/usr/local/bin").join(name).is_file()
        {
            return true;
        }
    }
    false
}

pub fn detect_os_profile() -> OsProfile {
    let family = std::env::consts::OS.to_string();
    let arch = std::env::consts::ARCH.to_string();

    #[cfg(target_os = "linux")]
    {
        let (pretty_name, distro_id) = read_linux_os_release();
        let desktop_env = std::env::var("XDG_CURRENT_DESKTOP")
            .or_else(|_| std::env::var("DESKTOP_SESSION"))
            .unwrap_or_else(|_| "Linux Desktop".to_string());
        let display_server = if std::env::var("WAYLAND_DISPLAY").map(|v| !v.is_empty()).unwrap_or(false)
            || std::env::var("XDG_SESSION_TYPE").map(|v| v.eq_ignore_ascii_case("wayland")).unwrap_or(false)
        {
            "wayland".to_string()
        } else if std::env::var("DISPLAY").map(|v| !v.is_empty()).unwrap_or(false) {
            "x11".to_string()
        } else {
            "headless".to_string()
        };

        let package_managers = [
            "apt", "dpkg", "flatpak", "snap", "dnf", "rpm", "pacman", "yay", "paru",
            "zypper", "apk", "nix-env", "emerge", "xbps-install", "brew",
        ]
            .into_iter()
            .filter(|b| bin_exists(b))
            .map(str::to_string)
            .collect();

        let preferred_terminal = [
            "alacritty", "kitty", "wezterm", "ghostty", "xfce4-terminal", "ptyxis",
            "gnome-terminal", "konsole", "foot", "tilix", "mate-terminal", "lxterminal",
            "x-terminal-emulator",
        ]
            .into_iter()
            .find(|b| bin_exists(b))
            .unwrap_or("x-terminal-emulator")
            .to_string();

        let native_launcher = ["gtk-launch", "gio", "xdg-open"]
            .into_iter()
            .find(|b| bin_exists(b))
            .unwrap_or("xdg-open")
            .to_string();

        OsProfile {
            family,
            pretty_name,
            distro_id,
            arch,
            desktop_env,
            display_server,
            package_managers,
            preferred_terminal,
            native_launcher,
        }
    }

    #[cfg(target_os = "macos")]
    {
        let package_managers = ["brew", "port"]
            .into_iter()
            .filter(|b| bin_exists(b))
            .map(str::to_string)
            .collect();
        OsProfile {
            family,
            pretty_name: "macOS".to_string(),
            distro_id: "macos".to_string(),
            arch,
            desktop_env: "Aqua".to_string(),
            display_server: "quartz".to_string(),
            package_managers,
            preferred_terminal: "Terminal".to_string(),
            native_launcher: "open".to_string(),
        }
    }

    #[cfg(target_os = "windows")]
    {
        let pretty_name = sysinfo::System::long_os_version()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "Windows".to_string());
        let package_managers = ["winget", "choco", "scoop"]
            .into_iter()
            .filter(|b| bin_exists(b))
            .map(str::to_string)
            .collect();
        let preferred_terminal = ["wt", "pwsh", "powershell", "cmd"]
            .into_iter()
            .find(|b| bin_exists(b))
            .unwrap_or("powershell")
            .to_string();
        OsProfile {
            family,
            pretty_name,
            distro_id: "windows".to_string(),
            arch,
            desktop_env: "Windows Shell".to_string(),
            display_server: "win32".to_string(),
            package_managers,
            preferred_terminal,
            native_launcher: "explorer".to_string(),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        OsProfile {
            family,
            pretty_name: "Android".to_string(),
            distro_id: "android".to_string(),
            arch,
            desktop_env: "Android".to_string(),
            display_server: "android".to_string(),
            package_managers: Vec::new(),
            preferred_terminal: "sh".to_string(),
            native_launcher: "intent".to_string(),
        }
    }
}

#[cfg(target_os = "linux")]
fn read_linux_os_release() -> (String, String) {
    let Ok(raw) = std::fs::read_to_string("/etc/os-release") else {
        return ("Linux".to_string(), "linux".to_string());
    };
    let mut pretty = String::new();
    let mut id = String::new();
    for line in raw.lines() {
        if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
            pretty = v.trim_matches('"').to_string();
        } else if let Some(v) = line.strip_prefix("ID=") {
            id = v.trim_matches('"').to_lowercase();
        }
    }
    if pretty.is_empty() {
        pretty = "Linux".to_string();
    }
    if id.is_empty() {
        id = "linux".to_string();
    }
    (pretty, id)
}

/// Formata um resumo legível do S.O. detectado e dos apps agrupados por categoria para responder no chat.
pub fn format_environment_report(profile: &SystemEnvironmentProfile, category_filter: Option<&str>) -> String {
    if let Some(cat_q) = category_filter {
        let q = normalize(cat_q);
        let matched: Vec<&CallableAppEntry> = profile
            .apps
            .iter()
            .filter(|a| {
                normalize(&a.category).contains(&q)
                    || normalize(&a.name).contains(&q)
                    || a.aliases.iter().any(|al| normalize(al).contains(&q))
            })
            .collect();
        if matched.is_empty() {
            return format!(
                "Nenhum aplicativo encontrado para \"{}\" em {} ({} apps detectados no total).",
                cat_q, profile.os.pretty_name, profile.total_apps
            );
        }
        let names: Vec<&str> = matched.iter().take(30).map(|a| a.name.as_str()).collect();
        let extra = if matched.len() > names.len() {
            format!(" (+{} outros)", matched.len() - names.len())
        } else {
            String::new()
        };
        return format!(
            "Aplicativos detectados para \"{}\" em {} ({}):\n{}{}\nDica: diga \"abra o <nome>\" para iniciar qualquer um.",
            cat_q,
            profile.os.pretty_name,
            matched.len(),
            names.join(", "),
            extra
        );
    }

    let pkgs = if profile.os.package_managers.is_empty() {
        "nenhum".to_string()
    } else {
        profile.os.package_managers.join(", ")
    };
    let mut cat_lines = Vec::new();
    for (cat, count) in &profile.categories {
        let samples: Vec<&str> = profile
            .apps
            .iter()
            .filter(|a| &a.category == cat)
            .take(5)
            .map(|a| a.name.as_str())
            .collect();
        cat_lines.push(format!("• {} ({}): {}", cat, count, samples.join(", ")));
    }

    format!(
        "Sistema detectado: **{}** ({} · {} · {})\nPacotes: {} | Terminal: `{}` | Lançador: `{}`\nAplicativos chamáveis mapeados ({}):\n{}\n\nChame qualquer um dizendo \"abra o <app>\" ou filtre com \"quais apps de desenvolvimento?\".",
        profile.os.pretty_name,
        profile.os.arch,
        profile.os.desktop_env,
        profile.os.display_server,
        pkgs,
        profile.os.preferred_terminal,
        profile.os.native_launcher,
        profile.total_apps,
        cat_lines.join("\n")
    )
}

/// Contexto compacto e dinâmico do S.O. + apps reais detectados para injetar no prompt da LLM local.
pub fn build_dynamic_os_prompt_context() -> String {
    let Ok(profile) = detect_os_and_apps(false, None) else {
        return String::new();
    };
    let pkgs = profile.os.package_managers.join(", ");
    let top_apps: Vec<&str> = profile.apps.iter().take(24).map(|a| a.name.as_str()).collect();
    let office_note = installed_apps()
        .ok()
        .and_then(|apps| describe_installed_office_suite(&apps))
        .map(|s| format!(" Suíte Office instalada: {}.", s))
        .unwrap_or_default();
    format!(
        "Ambiente desta máquina: {} ({}, {}, {}, pacotes: {}, terminal: {}, {} apps chamáveis — ex.: {}).{}",
        profile.os.pretty_name,
        profile.os.arch,
        profile.os.desktop_env,
        profile.os.display_server,
        pkgs,
        profile.os.preferred_terminal,
        profile.total_apps,
        top_apps.join(", "),
        office_note
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_apps_into_expected_categories() {
        assert_eq!(classify_app_category("PZZ Tools", &["pzz-tools".into()], ""), "Asmonux");
        assert_eq!(classify_app_category("envars", &[], ""), "Asmonux");
        assert_eq!(classify_app_category("Google Chrome", &[], ""), "Navegadores");
        assert_eq!(classify_app_category("Visual Studio Code", &["code".into()], ""), "Desenvolvimento");
        assert_eq!(classify_app_category("Blender", &[], ""), "Mídia & 3D");
        assert_eq!(classify_app_category("LibreOffice Calc", &[], ""), "Escritório");
        assert_eq!(classify_app_category("Calculator", &["gnome-calculator".into()], ""), "Sistema & Utilitários");
        assert_eq!(classify_app_category("Steam", &[], ""), "Jogos");
    }

    #[test]
    fn detects_current_os_and_callable_apps_and_saves_profile() {
        let dir = tempfile::tempdir().unwrap();
        let profile = detect_os_and_apps(true, Some(dir.path())).unwrap();
        assert!(!profile.os.family.is_empty());
        assert!(!profile.os.pretty_name.is_empty());
        assert!(!profile.os.native_launcher.is_empty());
        assert!(dir.path().join("environment_profile.json").is_file());
        let report = format_environment_report(&profile, None);
        assert!(report.contains("Sistema detectado:"));
    }
}
