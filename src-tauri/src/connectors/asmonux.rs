//! Integração nativa do Asmonux.Assis com todo o ecossistema Asmonux:
//! - Asmonux OS (Debian Trixie + XFCE + LightDM + zram + nftables + asmonux-update/sysmon)
//! - PZZ Tools (diagnóstico de rede Rust + GTK4, ping, DNS, jitter, velocidade)
//! - envars (painel GUI egui + TUI ratatui de variáveis de ambiente)
//! - Painel do Hermes (`asmonux-hermes-painel` com abas geral/seguranca/ferramentas/extensoes) & Hermes Agent
//! - Asmosys (Extensão Chrome zero-DOM + Companion Electron Multi-IA em 127.0.0.1:47831)

use serde::{Deserialize, Serialize};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AsmonuxAction {
    Status,
    OpenPzzTools,
    PzzStatus,
    OpenEnvarsGui,
    OpenEnvarsTui,
    OpenHermesPanel { tab: Option<String> },
    OpenHermesAgent,
    OpenHermesDashboard,
    OpenAsmosys,
    HardwareCheck,
    UpdateGuide,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsmonuxAppStatus {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub running: bool,
    pub path_or_endpoint: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsmonuxEcosystemSnapshot {
    pub running_on_asmonux_os: bool,
    pub os_pretty_name: String,
    pub apps: Vec<AsmonuxAppStatus>,
}

fn find_in_path_or_candidates(bin_name: &str, extra_paths: &[PathBuf]) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let names: Vec<String> = if bin_name.contains('.') {
        vec![bin_name.to_string()]
    } else {
        vec![
            format!("{}.exe", bin_name),
            format!("{}.cmd", bin_name),
            format!("{}.bat", bin_name),
            bin_name.to_string(),
        ]
    };
    #[cfg(not(target_os = "windows"))]
    let names: Vec<String> = vec![bin_name.to_string()];

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for n in &names {
                let candidate = dir.join(n);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    for p in extra_paths {
        if p.is_file() {
            return Some(p.clone());
        }
    }
    None
}

fn home_path(rel: &str) -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(rel)
}

fn is_tcp_open(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

fn detect_os_pretty_name() -> (bool, String) {
    if let Ok(raw) = std::fs::read_to_string("/etc/os-release") {
        let mut pretty = String::new();
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
                pretty = rest.trim_matches('"').to_string();
                break;
            }
        }
        let is_asmonux = raw.to_lowercase().contains("asmonux");
        if !pretty.is_empty() {
            return (is_asmonux, pretty);
        }
    }
    (false, std::env::consts::OS.to_string())
}

fn read_pzz_summary() -> Option<String> {
    let cfg_path = home_path(".config/pzz-tools/pzz.json");
    let raw = std::fs::read_to_string(&cfg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let mut parts = Vec::new();
    if let Some(hosts) = val
        .get("hosts")
        .or_else(|| val.get("domains"))
        .or_else(|| val.get("targets"))
        .and_then(|v| v.as_array())
    {
        let names: Vec<String> = hosts
            .iter()
            .filter_map(|h| {
                h.as_str()
                    .map(str::to_string)
                    .or_else(|| h.get("host").or_else(|| h.get("name")).and_then(|s| s.as_str()).map(str::to_string))
            })
            .take(5)
            .collect();
        if !names.is_empty() {
            parts.push(format!("alvos: {}", names.join(", ")));
        }
    }
    if let Some(interval) = val.get("interval_secs").or_else(|| val.get("interval")).and_then(|v| v.as_u64()) {
        parts.push(format!("intervalo: {}s", interval));
    }
    if parts.is_empty() {
        Some(format!("config ativa em {}", cfg_path.display()))
    } else {
        Some(parts.join(" · "))
    }
}

/// Varre e retorna o estado real de todas as aplicações do ecossistema Asmonux nesta máquina.
pub fn inspect_asmonux_ecosystem() -> AsmonuxEcosystemSnapshot {
    let (running_on_asmonux_os, os_pretty_name) = detect_os_pretty_name();

    let pzz_bin = find_in_path_or_candidates(
        "pzz-tools",
        &[
            home_path(".local/bin/pzz-tools"),
            PathBuf::from("/opt/pzz-tools/bin/pzz-tools"),
            PathBuf::from("/usr/local/bin/pzz-tools"),
        ],
    );
    let envars_bin = find_in_path_or_candidates(
        "envars",
        &[
            PathBuf::from("/usr/bin/envars"),
            PathBuf::from("/usr/local/bin/envars"),
            home_path(".local/bin/envars"),
        ],
    );
    let hermes_panel_bin = find_in_path_or_candidates(
        "asmonux-hermes-painel",
        &[
            PathBuf::from("/usr/local/bin/asmonux-hermes-painel"),
            home_path("Repos/asmonux/config/includes.chroot/usr/local/bin/asmonux-hermes-painel"),
        ],
    );
    let hermes_bin = find_in_path_or_candidates(
        "hermes",
        &[
            home_path(".local/bin/hermes"),
            home_path(".hermes/hermes-agent/.hermes/bin/hermes"),
            PathBuf::from("/usr/local/bin/hermes"),
            home_path("Repos/asmonux/config/includes.chroot/usr/local/bin/hermes"),
        ],
    );
    let asmosys_repo = home_path("Repos/asmosys");
    let asmosys_running = is_tcp_open(47831);
    let asmonux_repo = home_path("Repos/asmonux");

    let apps = vec![
        AsmonuxAppStatus {
            id: "asmonux-os".to_string(),
            name: "Asmonux OS".to_string(),
            available: running_on_asmonux_os || asmonux_repo.is_dir(),
            running: running_on_asmonux_os,
            path_or_endpoint: if running_on_asmonux_os {
                "/etc/os-release".to_string()
            } else {
                asmonux_repo.display().to_string()
            },
            summary: if running_on_asmonux_os {
                "Sistema operacional ativo (Debian Trixie + XFCE + zram + nftables)".to_string()
            } else {
                format!("Host atual: {} · repo ISO em ~/Repos/asmonux", os_pretty_name)
            },
        },
        AsmonuxAppStatus {
            id: "pzz-tools".to_string(),
            name: "PZZ Tools".to_string(),
            available: pzz_bin.is_some(),
            running: false,
            path_or_endpoint: pzz_bin
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "não instalado".to_string()),
            summary: read_pzz_summary()
                .unwrap_or_else(|| "Diagnóstico de rede Rust/GTK4 (ping, DNS, jitter, velocidade)".to_string()),
        },
        AsmonuxAppStatus {
            id: "envars".to_string(),
            name: "envars".to_string(),
            available: envars_bin.is_some(),
            running: false,
            path_or_endpoint: envars_bin
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "não instalado".to_string()),
            summary: "Painel de variáveis de ambiente (GUI egui e TUI ratatui)".to_string(),
        },
        AsmonuxAppStatus {
            id: "hermes-painel".to_string(),
            name: "Painel do Hermes".to_string(),
            available: hermes_panel_bin.is_some() || home_path(".hermes").is_dir(),
            running: false,
            path_or_endpoint: hermes_panel_bin
                .as_ref()
                .or(hermes_bin.as_ref())
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "~/.hermes".to_string()),
            summary: "Configurações do Hermes Agent (abas: geral, seguranca, ferramentas, extensoes)".to_string(),
        },
        AsmonuxAppStatus {
            id: "asmosys".to_string(),
            name: "Asmosys".to_string(),
            available: asmosys_repo.is_dir() || asmosys_running,
            running: asmosys_running,
            path_or_endpoint: if asmosys_running {
                "http://127.0.0.1:47831".to_string()
            } else {
                asmosys_repo.display().to_string()
            },
            summary: if asmosys_running {
                "Companion Multi-IA ativo em 127.0.0.1:47831 (Extensão Chrome zero-DOM)".to_string()
            } else {
                "Companion Electron Multi-IA (Antigravity, Claude, Ollama, Hubs grátis)".to_string()
            },
        },
        AsmonuxAppStatus {
            id: "asmonux-assis".to_string(),
            name: "Asmonux.Assis".to_string(),
            available: true,
            running: true,
            path_or_endpoint: "http://127.0.0.1:47891".to_string(),
            summary: "Assistente desktop offline com avatares 3D, calculadora, voz e controle do sistema".to_string(),
        },
    ];

    AsmonuxEcosystemSnapshot {
        running_on_asmonux_os,
        os_pretty_name,
        apps,
    }
}

fn spawn_detached(prog: &Path, args: &[&str], work_dir: Option<&Path>) -> Result<(), String> {
    let mut cmd = Command::new(prog);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = work_dir {
        if dir.is_dir() {
            cmd.current_dir(dir);
        }
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Falha ao iniciar {}: {}", prog.display(), e))
}

fn spawn_in_terminal(args: &[&str]) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let joined = args.join(" ");
        if Command::new("wt")
            .args(["--", "powershell", "-NoExit", "-Command", &joined])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
        Command::new("cmd")
            .args(["/C", "start", "powershell", "-NoExit", "-Command", &joined])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Falha ao abrir terminal no Windows: {}", e))
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            r#"tell application "Terminal" to do script "{}""#,
            args.join(" ").replace('"', "\\\"")
        );
        Command::new("osascript")
            .args(["-e", &script])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Falha ao abrir Terminal no macOS: {}", e))
    }

    #[cfg(target_os = "linux")]
    {
        for (term, sep) in [
            ("alacritty", "-e"),
            ("xfce4-terminal", "-e"),
            ("gnome-terminal", "--"),
            ("ptyxis", "--"),
            ("x-terminal-emulator", "-e"),
        ] {
            let mut cmd = Command::new(term);
            if term == "xfce4-terminal" {
                cmd.arg(sep).arg(args.join(" "));
            } else {
                cmd.arg(sep).args(args);
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
        Err("Não encontrei um emulador de terminal instalado (alacritty, xfce4-terminal, gnome-terminal ou ptyxis).".to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = args;
        Err("Execução em terminal externo não disponível no mobile.".to_string())
    }
}

/// Executa uma ação integrada do ecossistema Asmonux.
pub fn execute_asmonux_action(action: &AsmonuxAction) -> Result<String, String> {
    match action {
        AsmonuxAction::Status => {
            let snap = inspect_asmonux_ecosystem();
            let lines: Vec<String> = snap
                .apps
                .iter()
                .map(|a| {
                    let badge = if a.running {
                        "ATIVO"
                    } else if a.available {
                        "PRONTO"
                    } else {
                        "AUSENTE"
                    };
                    format!("• {} [{}] — {}", a.name, badge, a.summary)
                })
                .collect();
            Ok(format!(
                "Ecossistema Asmonux ({}):\n{}\n\nComandos diretos: \"abrir PZZ Tools\", \"abrir envars\", \"envars tui\", \"painel do Hermes extensões\", \"abrir Asmosys\", \"hwcheck\".",
                snap.os_pretty_name,
                lines.join("\n")
            ))
        }
        AsmonuxAction::OpenPzzTools => {
            let bin = find_in_path_or_candidates(
                "pzz-tools",
                &[
                    home_path(".local/bin/pzz-tools"),
                    PathBuf::from("/opt/pzz-tools/bin/pzz-tools"),
                    PathBuf::from("/usr/local/bin/pzz-tools"),
                ],
            )
            .ok_or_else(|| "PZZ Tools não encontrado no PATH nem em ~/.local/bin/pzz-tools.".to_string())?;
            spawn_detached(&bin, &[], None)?;
            Ok("Abrindo PZZ Tools (diagnóstico de rede Asmonux).".to_string())
        }
        AsmonuxAction::PzzStatus => {
            let summary = read_pzz_summary()
                .unwrap_or_else(|| "Nenhuma configuração encontrada em ~/.config/pzz-tools/pzz.json.".to_string());
            Ok(format!("PZZ Tools — {}. Diga \"abrir PZZ Tools\" para iniciar o monitor gráfico.", summary))
        }
        AsmonuxAction::OpenEnvarsGui => {
            let bin = find_in_path_or_candidates(
                "envars",
                &[PathBuf::from("/usr/bin/envars"), PathBuf::from("/usr/local/bin/envars")],
            )
            .ok_or_else(|| "Aplicativo envars não encontrado no sistema.".to_string())?;
            spawn_detached(&bin, &[], None)?;
            Ok("Abrindo envars (painel de variáveis de ambiente Asmonux).".to_string())
        }
        AsmonuxAction::OpenEnvarsTui => {
            let bin = find_in_path_or_candidates(
                "envars",
                &[PathBuf::from("/usr/bin/envars"), PathBuf::from("/usr/local/bin/envars")],
            )
            .ok_or_else(|| "Aplicativo envars não encontrado no sistema.".to_string())?;
            let bin_str = bin.display().to_string();
            spawn_in_terminal(&[&bin_str, "tui"])?;
            Ok("Abrindo envars TUI no terminal.".to_string())
        }
        AsmonuxAction::OpenHermesPanel { tab } => {
            let bin = find_in_path_or_candidates(
                "asmonux-hermes-painel",
                &[
                    PathBuf::from("/usr/local/bin/asmonux-hermes-painel"),
                    home_path("Repos/asmonux/config/includes.chroot/usr/local/bin/asmonux-hermes-painel"),
                ],
            )
            .ok_or_else(|| "Painel do Hermes (asmonux-hermes-painel) não encontrado.".to_string())?;
            if let Some(t) = tab.as_deref() {
                spawn_detached(&bin, &[t], None)?;
                Ok(format!("Abrindo Painel do Hermes na aba '{}'.", t))
            } else {
                spawn_detached(&bin, &[], None)?;
                Ok("Abrindo Painel do Hermes.".to_string())
            }
        }
        AsmonuxAction::OpenHermesAgent => {
            let bin = find_in_path_or_candidates(
                "hermes",
                &[
                    home_path(".local/bin/hermes"),
                    home_path(".hermes/hermes-agent/.hermes/bin/hermes"),
                    PathBuf::from("/usr/local/bin/hermes"),
                ],
            )
            .ok_or_else(|| "Hermes Agent não está instalado em ~/.local/bin/hermes ou /usr/local/bin/hermes.".to_string())?;
            let bin_str = bin.display().to_string();
            spawn_in_terminal(&[&bin_str])?;
            Ok("Abrindo Hermes Agent no terminal.".to_string())
        }
        AsmonuxAction::OpenHermesDashboard => {
            let bin = find_in_path_or_candidates(
                "hermes",
                &[
                    home_path(".local/bin/hermes"),
                    home_path(".hermes/hermes-agent/.hermes/bin/hermes"),
                    PathBuf::from("/usr/local/bin/hermes"),
                ],
            )
            .ok_or_else(|| "Hermes Agent não está instalado para abrir o dashboard.".to_string())?;
            spawn_detached(&bin, &["dashboard"], None)?;
            Ok("Iniciando Hermes Dashboard (interface web local 127.0.0.1).".to_string())
        }
        AsmonuxAction::OpenAsmosys => {
            if is_tcp_open(47831) {
                return Ok("O Asmosys Companion já está em execução na porta local 127.0.0.1:47831.".to_string());
            }
            let repo = home_path("Repos/asmosys");
            if !repo.join("package.json").is_file() {
                return Err("Repositório do Asmosys não encontrado em ~/Repos/asmosys.".to_string());
            }
            let npm = find_in_path_or_candidates("npm", &[PathBuf::from("/usr/bin/npm")])
                .ok_or_else(|| "npm não encontrado para iniciar o Asmosys Companion.".to_string())?;
            spawn_detached(&npm, &["start"], Some(&repo))?;
            Ok("Iniciando Asmosys Companion (Electron Multi-IA em 127.0.0.1:47831).".to_string())
        }
        AsmonuxAction::HardwareCheck => {
            let script = home_path("Repos/asmonux/scripts/hwcheck.sh");
            if script.is_file() {
                let out = Command::new("bash")
                    .arg(&script)
                    .output()
                    .map_err(|e| format!("Falha ao executar hwcheck.sh: {}", e))?;
                let text = String::from_utf8_lossy(&out.stdout);
                let preview: String = text.lines().take(24).collect::<Vec<_>>().join("\n");
                return Ok(format!("Relatório de hardware (Asmonux hwcheck):\n{}", preview));
            }
            let (_, os) = detect_os_pretty_name();
            Ok(format!("Sistema detectado: {}. Script hwcheck.sh não encontrado em ~/Repos/asmonux/scripts/.", os))
        }
        AsmonuxAction::UpdateGuide => {
            if let Some(upd) = find_in_path_or_candidates("asmonux-update", &[PathBuf::from("/usr/local/bin/asmonux-update")]) {
                Ok(format!(
                    "O atualizador oficial do Asmonux OS está em `{}`. Execute no terminal: `sudo asmonux-update` (atualiza Debian, Java LTS, Node via fnm, Rust, IntelliJ, Gradle e envars).",
                    upd.display()
                ))
            } else {
                Ok("Você está fora do Asmonux OS instalado (ou sem `asmonux-update` no PATH). No Debian/Ubuntu use `sudo apt update && sudo apt upgrade`, e no Asmonux OS use `sudo asmonux-update`.".to_string())
            }
        }
    }
}

/// Bloco de conhecimento compacto de Linux + ecossistema Asmonux injetado no prompt do LLM local.
pub fn build_linux_asmonux_knowledge_context() -> &'static str {
    "Conhecimento do ecossistema Linux & Asmonux:\n\
- Asmonux OS: distro Linux ultraleve baseada em Debian Trixie (UEFI, XFCE, LightDM, X11, zram-tools, earlyoom, firewall nftables tabela 'inet asmonux', AppArmor, driver amd-pstate/amdgpu, LibreOffice e Mesa via backports, MuPDF para PDF). Comando de atualização: `sudo asmonux-update`; monitor da barra: `asmonux-sysmon`; layout XFCE: `asmonux-xfce-layout`.\n\
- PZZ Tools (`pzz-tools` / `pzz`): app nativo Rust + GTK4 de diagnóstico de rede (ping, latência, jitter, DNS, IP externo, teste de velocidade Cloudflare). Config em `~/.config/pzz-tools/pzz.json`.\n\
- envars (`envars` GUI egui / `envars tui` terminal ratatui): gerencia variáveis de ambiente gravadas em `~/.bashrc`, `~/.zshrc` ou `~/.profile`, com valores ocultos por padrão.\n\
- Painel do Hermes (`asmonux-hermes-painel [geral|seguranca|ferramentas|extensoes]`) e Hermes Agent (`hermes`, `hermes dashboard`, `hermes model`, `hermes update`): agente de IA no terminal em `~/.hermes` com memória embutida + Holographic SQLite e voz offline.\n\
- Asmosys (`~/Repos/asmosys`, porta local `127.0.0.1:47831`): extensão Chrome zero-DOM + Companion Electron Multi-IA (Antigravity, Claude, Ollama, NVIDIA NIM, OpenRouter, Groq, Hugging Face).\n\
- Asmonux.Assis (você): assistente desktop offline com calculadora nativa, controle de apps/janelas Linux, voz offline, diagramas Mermaid e avatares 3D."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecosystem_snapshot_always_includes_core_asmonux_apps() {
        let snap = inspect_asmonux_ecosystem();
        let ids: Vec<&str> = snap.apps.iter().map(|a| a.id.as_str()).collect();
        assert!(ids.contains(&"asmonux-os"));
        assert!(ids.contains(&"pzz-tools"));
        assert!(ids.contains(&"envars"));
        assert!(ids.contains(&"hermes-painel"));
        assert!(ids.contains(&"asmosys"));
        assert!(ids.contains(&"asmonux-assis"));
    }

    #[test]
    fn knowledge_context_covers_linux_and_all_asmonux_apps() {
        let ctx = build_linux_asmonux_knowledge_context();
        for kw in ["Asmonux OS", "Debian Trixie", "PZZ Tools", "envars", "Painel do Hermes", "Asmosys", "Asmonux.Assis"] {
            assert!(ctx.contains(kw), "contexto deveria citar {kw}");
        }
    }
}
