use serde::{Deserialize, Serialize};
use std::process::Command;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use super::app_catalog::{desktop_process_hints, installed_apps, open_installed_app};
use super::app_catalog::{normalize, rank_by};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenWindowInfo {
    pub app_name: String,
    pub window_title: String,
    pub os_platform: String,
}

/// Lists running interactive applications / windows across Windows, macOS, and Linux.
pub fn list_open_windows() -> Result<Vec<OpenWindowInfo>, String> {
    #[cfg(target_os = "macos")]
    {
        let script = r#"
        tell application "System Events"
            set outList to {}
            repeat with p in (every process whose background only is false)
                set pName to name of p
                set wTitle to ""
                try
                    if (count of windows of p) > 0 then
                        set wTitle to name of front window of p
                    end if
                end try
                set end of outList to (pName & "|||" & wTitle)
            end repeat
            set AppleScript's text item delimiters to linefeed
            return outList as text
        end tell
        "#;
        let out = Command::new("osascript")
            .args(["-e", script])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).to_string();
            return Err(format!(
                "Permissão de Acessibilidade/Automação necessária no macOS: {}",
                err.trim()
            ));
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let items = stdout
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(2, "|||");
                let app = parts.next()?.trim().to_string();
                let title = parts.next().unwrap_or("").trim().to_string();
                if app.is_empty() {
                    None
                } else {
                    Some(OpenWindowInfo {
                        app_name: app,
                        window_title: title,
                        os_platform: "macos".to_string(),
                    })
                }
            })
            .collect();
        return Ok(items);
    }

    #[cfg(target_os = "windows")]
    {
        let ps = "Get-Process | Where-Object {$_.MainWindowTitle -ne ''} | ForEach-Object {\"$($_.ProcessName)|||$($_.MainWindowTitle)\"}";
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", ps])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).to_string());
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let items = stdout
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(2, "|||");
                let app = parts.next()?.trim().to_string();
                let title = parts.next().unwrap_or("").trim().to_string();
                if app.is_empty() {
                    None
                } else {
                    Some(OpenWindowInfo {
                        app_name: app,
                        window_title: title,
                        os_platform: "windows".to_string(),
                    })
                }
            })
            .collect();
        return Ok(items);
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = Command::new("wmctrl").arg("-l").output() {
            if out.status.success() {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let items: Vec<OpenWindowInfo> = stdout
                    .lines()
                    .filter_map(|line| {
                        let cols: Vec<&str> = line.splitn(4, char::is_whitespace).collect();
                        let title = cols.get(3).unwrap_or(&"").trim().to_string();
                        if title.is_empty() {
                            None
                        } else {
                            Some(OpenWindowInfo {
                                app_name: "Window".to_string(),
                                window_title: title,
                                os_platform: "linux".to_string(),
                            })
                        }
                    })
                    .collect();
                if !items.is_empty() {
                    return Ok(items);
                }
            }
        }
        // Fallback nativo para Wayland / Linux sem wmctrl: correlaciona processos ativos com o catálogo de apps.
        let running = list_running_apps_linux_native();
        let items = running
            .into_iter()
            .map(|a| OpenWindowInfo {
                app_name: a.name,
                window_title: String::new(),
                os_platform: "linux".to_string(),
            })
            .collect();
        return Ok(items);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    Ok(Vec::new())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn list_running_apps() -> Result<Vec<RunningApp>, String> {
    Ok(Vec::new())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn request_quit(_app: &RunningApp) -> Result<(), String> {
    Err("Fechamento de aplicativos externos não disponível no mobile.".to_string())
}

/// Names of the running apps that have a UI, without duplicates, in launch order.
/// On macOS it skips the window titles: asking each process for its front window costs ~3 s.
pub fn list_running_app_names() -> Result<Vec<String>, String> {
    #[cfg(target_os = "macos")]
    {
        let script = r#"
        tell application "System Events"
            set AppleScript's text item delimiters to linefeed
            return (name of every process whose background only is false) as text
        end tell
        "#;
        let out = Command::new("osascript")
            .args(["-e", script])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).to_string();
            return Err(format!(
                "Permissão de Acessibilidade/Automação necessária no macOS: {}",
                err.trim()
            ));
        }
        return Ok(unique_names(
            String::from_utf8_lossy(&out.stdout).lines().map(str::to_string),
        ));
    }

    #[cfg(not(target_os = "macos"))]
    {
        let windows = list_open_windows()?;
        Ok(unique_names(windows.into_iter().map(|w| {
            if w.app_name == "Window" {
                w.window_title
            } else {
                w.app_name
            }
        })))
    }
}

fn unique_names(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    names
        .into_iter()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty() && seen.insert(n.clone()))
        .collect()
}

/// A running app with a UI that can be asked to quit.
#[derive(Debug, Clone, PartialEq)]
pub struct RunningApp {
    pub name: String,
    pub pid: u32,
    /// macOS: bundle id that receives the quit event. Linux: ids of the app's windows (wmctrl).
    pub handle: Vec<String>,
}

// Fechar exige casar melhor que abrir: nada de palpite fraco quando o efeito é encerrar um app.
const CLOSE_MIN: u32 = 55;
const CLOSE_SUGGEST_MIN: u32 = 30;
const QUIT_WAIT: Duration = Duration::from_millis(2500);
const PROTECTED: &[&str] = &[
    "finder", "dock", "systemuiserver", "loginwindow", "explorer",
    "gnome-shell", "systemd", "dbus-daemon", "xwayland", "mutter", "pipewire", "wireplumber",
    "asmonux-assis", "asmonux.assis",
];

/// Asks a running app to quit, like choosing "Sair" in its menu: it can still ask to save
/// unsaved work. Never force-kills.
pub fn close_application(query: &str) -> Result<String, String> {
    let apps = running_apps()?;
    let app = pick_close_target(query, &apps)?;
    request_quit(app)?;
    let started = Instant::now();
    while started.elapsed() < QUIT_WAIT {
        if !is_running(app.pid) {
            return Ok(format!("Pronto, fechei o app {}.", app.name));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Ok(format!(
        "Pedi para o app {} fechar. Se houver algo não salvo, ele vai perguntar antes.",
        app.name
    ))
}

/// Which running app a close request means; `Err` carries the reply when none, several or a
/// protected one fit.
fn pick_close_target<'a>(query: &str, apps: &'a [RunningApp]) -> Result<&'a RunningApp, String> {
    let ranked = rank_by(query, apps, CLOSE_MIN, |a| vec![a.name.as_str()]);
    // Com menos de 4 letras só vale o nome exato ("tv"): "mic" não pode fechar o Microsoft Excel.
    let short = normalize(query).chars().count() < 4;
    let best = ranked.first().filter(|(score, _)| !short || *score == 100);
    let Some(&(top_score, app)) = best else {
        let similar: Vec<String> = rank_by(query, &apps, CLOSE_SUGGEST_MIN, |a| vec![a.name.as_str()])
            .into_iter()
            .take(3)
            .map(|(_, a)| a.name.clone())
            .collect();
        return Err(if similar.is_empty() {
            format!("Não encontrei '{}' entre os aplicativos abertos.", query.trim())
        } else {
            format!(
                "Não encontrei '{}' entre os aplicativos abertos. Você quis dizer: {}?",
                query.trim(),
                similar.join(", ")
            )
        });
    };
    let mut tied: Vec<&str> = ranked
        .iter()
        .filter(|(score, _)| *score == top_score)
        .map(|(_, a)| a.name.as_str())
        .collect();
    tied.dedup();
    if tied.len() > 1 {
        tied.sort_by_key(|n| n.to_lowercase());
        let last = tied.pop().unwrap_or_default();
        return Err(format!("Qual deles devo fechar: {} ou {}?", tied.join(", "), last));
    }
    if app.pid == std::process::id() || PROTECTED.contains(&normalize(&app.name).as_str()) {
        return Err(format!(
            "Não vou fechar o app {}: ele faz parte do sistema ou do próprio Asmonux.Assis.",
            app.name
        ));
    }
    Ok(app)
}

/// Running apps that have a UI (not background agents), without Asmonux.Assis itself.
pub fn running_apps() -> Result<Vec<RunningApp>, String> {
    let own = std::process::id();
    Ok(list_running_apps()?.into_iter().filter(|a| a.pid != own).collect())
}

#[cfg(target_os = "macos")]
fn list_running_apps() -> Result<Vec<RunningApp>, String> {
    // lsappinfo responde em ~0,1 s e não precisa da permissão de Acessibilidade.
    let out = Command::new("lsappinfo").arg("list").output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Não consegui listar os aplicativos abertos.".to_string());
    }
    Ok(parse_lsappinfo(&String::from_utf8_lossy(&out.stdout)))
}

#[cfg(target_os = "macos")]
fn request_quit(app: &RunningApp) -> Result<(), String> {
    let Some(bundle) = app.handle.first().filter(|b| is_bundle_id(b)) else {
        return Err(format!("Não sei como pedir para o app {} fechar.", app.name));
    };
    let out = Command::new("osascript")
        .args(["-e", &format!("tell application id \"{}\" to quit", bundle)])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    if err.contains("-1743") {
        return Err(format!(
            "O macOS bloqueou o pedido. Permita que o Asmonux.Assis controle o {} em Ajustes do Sistema → Privacidade e Segurança → Automação.",
            app.name
        ));
    }
    if err.contains("-128") {
        return Ok(()); // o usuário cancelou o "salvar?" do próprio app: ele continua aberto
    }
    Err(format!("O app {} não aceitou fechar: {}", app.name, err.trim()))
}

#[cfg(target_os = "macos")]
fn is_bundle_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

#[cfg(unix)]
fn is_running(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn list_running_apps() -> Result<Vec<RunningApp>, String> {
    let ps = "Get-Process | Where-Object {$_.MainWindowTitle -ne ''} | ForEach-Object {\"$($_.Id)|||$($_.ProcessName)\"}";
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", ps])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, name) = line.split_once("|||")?;
            Some(RunningApp { name: name.trim().to_string(), pid: pid.trim().parse().ok()?, handle: Vec::new() })
        })
        .collect())
}

#[cfg(target_os = "windows")]
fn request_quit(app: &RunningApp) -> Result<(), String> {
    // Sem /F: o Windows manda WM_CLOSE e o app pode perguntar se quer salvar.
    let status = Command::new("taskkill")
        .args(["/PID", &app.pid.to_string()])
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("O app {} não aceitou fechar.", app.name))
    }
}

#[cfg(target_os = "windows")]
fn is_running(pid: u32) -> bool {
    Command::new("tasklist")
        .args(["/FI", &format!("PID eq {}", pid), "/NH"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn list_running_apps() -> Result<Vec<RunningApp>, String> {
    if let Ok(out) = Command::new("wmctrl").arg("-lp").output() {
        if out.status.success() {
            let mut apps: Vec<RunningApp> = Vec::new();
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let cols: Vec<&str> = line.split_whitespace().collect();
                let (Some(id), Some(pid)) = (cols.first(), cols.get(2).and_then(|p| p.parse::<u32>().ok())) else {
                    continue;
                };
                if pid == 0 {
                    continue;
                }
                if let Some(app) = apps.iter_mut().find(|a| a.pid == pid) {
                    app.handle.push(id.to_string());
                    continue;
                }
                let name = std::fs::read_to_string(format!("/proc/{}/comm", pid))
                    .map(|n| n.trim().to_string())
                    .unwrap_or_else(|_| cols.get(4..).map(|t| t.join(" ")).unwrap_or_default());
                apps.push(RunningApp { name, pid, handle: vec![id.to_string()] });
            }
            if !apps.is_empty() {
                return Ok(apps);
            }
        }
    }
    Ok(list_running_apps_linux_native())
}

/// Detecta apps desktop em execução no Linux/Wayland (sem exigir `wmctrl`), cruzando `sysinfo` com o catálogo `.desktop`.
#[cfg(target_os = "linux")]
fn list_running_apps_linux_native() -> Vec<RunningApp> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

    let catalog = installed_apps().unwrap_or_default();
    let app_hints: Vec<(String, Vec<String>)> = catalog
        .iter()
        .map(|a| (a.name.clone(), desktop_process_hints(a)))
        .collect();

    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::OnlyIfNotSet),
    );

    let own_pid = std::process::id();
    let mut found: Vec<RunningApp> = Vec::new();

    for (pid, proc_) in sys.processes() {
        let p = pid.as_u32();
        if p == own_pid {
            continue;
        }
        let comm = proc_.name().to_string_lossy().to_lowercase();
        let exe_base = proc_
            .exe()
            .and_then(|e| e.file_name())
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if comm.is_empty() || PROTECTED.iter().any(|pr| *pr == comm || *pr == exe_base) {
            continue;
        }
        // Evita processos de serviço/daemon de fundo
        if comm.ends_with('d') && matches!(comm.as_str(), "systemd" | "snapd" | "dockerd" | "containerd" | "gvfsd" | "at-spi-bus-launcher" | "xdg-desktop-portal") {
            continue;
        }
        let matched = app_hints.iter().find(|(_, hints)| {
            hints.iter().any(|h| {
                !h.is_empty()
                    && (h == &comm
                        || (!exe_base.is_empty() && h == &exe_base)
                        || (h.len() >= 4 && !exe_base.is_empty() && exe_base.starts_with(h)))
            })
        });
        let Some((display_name, _)) = matched else {
            continue;
        };
        if let Some(existing) = found.iter_mut().find(|a| a.name == *display_name) {
            existing.handle.push(format!("pid:{}", p));
        } else {
            found.push(RunningApp {
                name: display_name.clone(),
                pid: p,
                handle: vec![format!("pid:{}", p)],
            });
        }
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found
}

#[cfg(target_os = "linux")]
fn request_quit(app: &RunningApp) -> Result<(), String> {
    // Se veio do wmctrl (window id), fecha a janela; se veio da detecção nativa Wayland (`pid:...`), envia SIGTERM limpo.
    let mut used_pid = false;
    for h in &app.handle {
        if let Some(pid_str) = h.strip_prefix("pid:") {
            used_pid = true;
            let _ = Command::new("kill").args(["-TERM", pid_str]).status();
        } else {
            Command::new("wmctrl").args(["-i", "-c", h]).status().map_err(|e| e.to_string())?;
        }
    }
    if !used_pid && app.handle.is_empty() {
        let _ = Command::new("kill").args(["-TERM", &app.pid.to_string()]).status();
    }
    Ok(())
}

/// Parses `lsappinfo list`: keeps the apps with `type="Foreground"` (the ones in the Dock).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn parse_lsappinfo(text: &str) -> Vec<RunningApp> {
    struct Entry {
        name: String,
        bundle: String,
        pid: Option<u32>,
        foreground: bool,
    }
    fn finish(entry: Option<Entry>, apps: &mut Vec<RunningApp>) {
        if let Some(Entry { name, bundle, pid: Some(pid), foreground: true }) = entry {
            let handle = if bundle.is_empty() { Vec::new() } else { vec![bundle] };
            apps.push(RunningApp { name, pid, handle });
        }
    }
    let mut apps = Vec::new();
    let mut current: Option<Entry> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        let header = trimmed
            .split_once(") \"")
            .filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            .and_then(|(_, rest)| rest.split_once("\" ASN:"));
        if let Some((name, _)) = header {
            finish(current.take(), &mut apps);
            current = Some(Entry { name: name.to_string(), bundle: String::new(), pid: None, foreground: false });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        if let Some(rest) = trimmed.strip_prefix("bundleID=\"") {
            entry.bundle = rest.split('"').next().unwrap_or("").to_string();
        } else if let Some(rest) = trimmed.strip_prefix("pid = ") {
            entry.pid = rest.split_whitespace().next().and_then(|p| p.parse().ok());
            entry.foreground = rest.contains("type=\"Foreground\"");
        }
    }
    finish(current, &mut apps);
    apps
}

/// Brings a running application window to foreground across OSes.
pub fn focus_application(app_name: &str) -> Result<String, String> {
    let clean = app_name.trim().replace('"', "");
    if clean.is_empty() {
        return Err("Nome do aplicativo vazio.".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(r#"tell application "{}" to activate"#, clean);
        let out = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(format!("Aplicativo '{}' focado.", clean));
        }
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }

    #[cfg(target_os = "windows")]
    {
        let ps = format!(
            "$wshell = New-Object -ComObject wscript.shell; $wshell.AppActivate('{}')",
            clean.replace('\'', "''")
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(format!("Aplicativo '{}' focado.", clean));
        }
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = Command::new("wmctrl").args(["-a", &clean]).output() {
            if out.status.success() {
                return Ok(format!("Janela '{}' focada.", clean));
            }
        }
        // No Wayland/GNOME, reativar o .desktop traz a janela já aberta para frente.
        if let Ok(Some(name)) = open_installed_app(&clean) {
            return Ok(format!("Aplicativo '{}' focado.", name));
        }
        return Err(format!("Não consegui focar a janela '{}'.", clean));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = clean;
        Err("Foco de janelas não disponível no mobile.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_lsappinfo, pick_close_target, unique_names, RunningApp};

    const LSAPPINFO: &str = r#"
 1) "loginwindow" ASN:0x0-0x2002: (in front)
    bundleID="com.apple.loginwindow"
    pid = 423 type="UIElement" flavor=3 Version="3085.6.3" fileType="APPL"
13) "Finder" ASN:0x0-0x16016:
    bundleID="com.apple.finder"
    bundle path="/System/Library/CoreServices/Finder.app"
    pid = 1010 type="Foreground" flavor=3 Version="15.0" fileType="FNDR"
52) "Editor de Texto" ASN:0x0-0x64064:
    bundleID="com.apple.TextEdit"
    pid = 2020 type="Foreground" flavor=3 Version="1.20"
77) "Microsoft Excel" ASN:0x0-0x269269:
    bundleID="com.microsoft.Excel"
    pid = 3030 type="Foreground" flavor=3 Version="16.9"
90) "deemd" ASN:0x0-0x9009:
    bundleID=[ NULL ]
    pid = 528 !signalled type="BackgroundOnly" flavor=3
"#;

    #[test]
    fn parses_only_foreground_apps_from_lsappinfo() {
        let apps = parse_lsappinfo(LSAPPINFO);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Finder", "Editor de Texto", "Microsoft Excel"]);
        assert_eq!(
            apps[1],
            RunningApp { name: "Editor de Texto".into(), pid: 2020, handle: vec!["com.apple.TextEdit".into()] }
        );
    }

    #[test]
    fn close_picks_running_app_by_name_part_or_typo_but_not_weak_guesses() {
        let apps = parse_lsappinfo(LSAPPINFO);
        let close = |q: &str| pick_close_target(q, &apps).map(|a| a.name.clone());
        assert_eq!(close("excel").as_deref(), Ok("Microsoft Excel"));
        assert_eq!(close("editor de texto").as_deref(), Ok("Editor de Texto"));
        assert_eq!(close("Microsft Exel").as_deref(), Ok("Microsoft Excel"));
        // Palpite fraco não fecha nada; app que não está aberto também não.
        assert!(close("mic").is_err());
        assert_eq!(close("slack"), Err("Não encontrei 'slack' entre os aplicativos abertos.".to_string()));
        // Finder é do sistema: não fecha.
        assert!(close("finder").unwrap_err().starts_with("Não vou fechar o app Finder"));
    }

    #[test]
    fn close_asks_which_one_when_two_apps_match_equally() {
        let apps = vec![
            RunningApp { name: "Microsoft Excel".into(), pid: 1, handle: vec![] },
            RunningApp { name: "Microsoft Word".into(), pid: 2, handle: vec![] },
        ];
        assert_eq!(
            pick_close_target("microsoft", &apps),
            Err("Qual deles devo fechar: Microsoft Excel ou Microsoft Word?".to_string())
        );
    }

    #[test]
    fn unique_names_drops_blanks_and_duplicates_keeping_order() {
        let names = ["Safari", " Terminal ", "", "Safari", "Code"].map(String::from);
        assert_eq!(unique_names(names), vec!["Safari", "Terminal", "Code"]);
    }
}
