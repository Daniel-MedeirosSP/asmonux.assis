use serde::{Deserialize, Serialize};
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommandRisk {
    SafeReadOnly,
    RequiresConfirmation,
    BlockedDangerous,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalExecutionResult {
    pub shell: String,
    pub command: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub latency_ms: u64,
}

pub fn classify_command_risk(command: &str) -> CommandRisk {
    let lower = command.trim().to_lowercase();
    let dangerous = [
        "rm -rf /",
        "rm -rf /*",
        "mkfs",
        "dd if=",
        ":(){ :|:& };:",
        "format c:",
        "del /f /s /q c:\\",
        "shutdown",
        "reboot",
    ];
    if dangerous.iter().any(|d| lower.contains(d)) {
        return CommandRisk::BlockedDangerous;
    }

    let safe_prefixes = [
        "ls", "dir", "pwd", "whoami", "date", "echo ", "cat ", "head ", "tail ",
        "uname", "uptime", "hostname", "id", "nproc", "arch", "lsb_release",
        "df", "du ", "free", "ps", "lsblk", "lscpu", "sensors", "ip ", "ss ",
        "env", "printenv", "which ", "where ", "find ",
        "git status", "git log", "git branch", "git diff",
        "flatpak list", "snap list", "systemctl status", "docker ps", "podman ps",
        "ipconfig", "systeminfo", "tasklist", "winget list", "get-childitem", "get-date", "get-process",
        "python3 --version", "python --version", "node -v", "rustc --version", "cargo --version",
    ];
    let has_shell_chain = lower.contains("&&")
        || lower.contains(';')
        || lower.contains('|')
        || lower.contains('>')
        || lower.contains("$(")
        || lower.contains('`');

    if !has_shell_chain && safe_prefixes.iter().any(|p| lower == p.trim() || lower.starts_with(p)) {
        return CommandRisk::SafeReadOnly;
    }

    CommandRisk::RequiresConfirmation
}

pub fn execute_terminal_command(
    command: &str,
    preferred_shell: Option<&str>,
    confirmed_by_user: bool,
) -> Result<TerminalExecutionResult, String> {
    match classify_command_risk(command) {
        CommandRisk::BlockedDangerous => {
            return Err("Comando bloqueado pela politica de seguranca por ser destrutivo.".to_string());
        }
        CommandRisk::RequiresConfirmation if !confirmed_by_user => {
            return Err("CONFIRMATION_REQUIRED".to_string());
        }
        _ => {}
    }

    let start = Instant::now();
    let (shell_bin, args): (&str, Vec<&str>) = select_shell(preferred_shell);

    let output = Command::new(shell_bin)
        .args(&args)
        .arg(command)
        .output()
        .map_err(|e| format!("Falha ao executar shell '{}': {}", shell_bin, e))?;

    Ok(TerminalExecutionResult {
        shell: shell_bin.to_string(),
        command: command.to_string(),
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).trim().to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        latency_ms: start.elapsed().as_millis() as u64,
    })
}

fn select_shell(preferred: Option<&str>) -> (&'static str, Vec<&'static str>) {
    let pref = preferred.unwrap_or("").to_lowercase();
    #[cfg(target_os = "windows")]
    {
        if pref.contains("cmd") {
            return ("cmd", vec!["/C"]);
        }
        if pref.contains("pwsh") {
            return ("pwsh", vec!["-NoProfile", "-Command"]);
        }
        return ("powershell", vec!["-NoProfile", "-Command"]);
    }
    #[cfg(target_os = "linux")]
    {
        if pref.contains("zsh") && std::path::Path::new("/usr/bin/zsh").is_file() {
            return ("zsh", vec!["-c"]);
        }
        if pref.contains("pwsh") && std::path::Path::new("/usr/bin/pwsh").is_file() {
            return ("pwsh", vec!["-NoProfile", "-Command"]);
        }
        if std::path::Path::new("/usr/bin/bash").is_file() || std::path::Path::new("/bin/bash").is_file() {
            return ("bash", vec!["-c"]);
        }
        return ("sh", vec!["-c"]);
    }
    #[cfg(target_os = "macos")]
    {
        if pref.contains("bash") {
            return ("bash", vec!["-c"]);
        }
        if pref.contains("pwsh") {
            return ("pwsh", vec!["-NoProfile", "-Command"]);
        }
        return ("zsh", vec!["-c"]);
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = pref;
        ("sh", vec!["-c"])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_risk_classification_and_hitl_gate() {
        assert_eq!(classify_command_risk("pwd"), CommandRisk::SafeReadOnly);
        assert_eq!(
            classify_command_risk("rm -rf /"),
            CommandRisk::BlockedDangerous
        );
        assert_eq!(
            classify_command_risk("touch foo.txt"),
            CommandRisk::RequiresConfirmation
        );

        let err = execute_terminal_command("touch /tmp/asmonux_assis_test", None, false).unwrap_err();
        assert_eq!(err, "CONFIRMATION_REQUIRED");

        // Comando seguro read-only deve rodar diretamente no shell disponível do S.O. (bash no Linux!)
        let res = execute_terminal_command("pwd", None, false).unwrap();
        assert_eq!(res.exit_code, 0);
        assert!(!res.stdout.is_empty());
    }
}
