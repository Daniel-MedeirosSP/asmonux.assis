//! Notificações nativas multiplataforma para o Sistema Operacional (Linux, Windows e macOS).
//!
//! - **Linux:** `notify-send` (`libnotify` com `desktop-entry:asmonux-assis`, urgência normal/crítica,
//!   categoria `alarm` e fallback via `gdbus` sobre `org.freedesktop.Notifications`). Retorna o ID
//!   da notificação para fechamento automático (`CloseNotification`) quando o usuário silencia o alarme.
//! - **Windows:** Toast nativo WinRT (`Windows.UI.Notifications.ToastNotificationManager`, com
//!   `scenario="alarm"` para alertas críticos) e fallback automático para `NotifyIcon.ShowBalloonTip`.
//! - **macOS:** Central de Notificações via `osascript display notification`.

#[cfg(not(test))]
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationUrgency {
    Normal,
    Critical,
}

#[derive(Debug, Clone)]
pub struct OsNotificationRequest {
    pub title: String,
    pub body: String,
    pub urgency: NotificationUrgency,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub transient: bool,
}

impl OsNotificationRequest {
    pub fn info(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            urgency: NotificationUrgency::Normal,
            category: None,
            icon: Some("dialog-information".to_string()),
            transient: true,
        }
    }

    pub fn alarm(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            urgency: NotificationUrgency::Critical,
            category: Some("alarm".to_string()),
            icon: Some("alarm-symbolic".to_string()),
            transient: false,
        }
    }
}

/// Dispara uma notificação nativa para o sistema operacional.
/// Retorna `Ok(Some(id))` no Linux quando o servidor de notificações informa o ID.
pub fn send_os_notification(req: &OsNotificationRequest) -> Result<Option<u32>, String> {
    #[cfg(test)]
    {
        let _ = req;
        return Ok(None);
    }

    #[cfg(all(not(test), target_os = "linux"))]
    {
        let urgency = match req.urgency {
            NotificationUrgency::Normal => "normal",
            NotificationUrgency::Critical => "critical",
        };
        let mut args: Vec<String> = vec![
            "-p".to_string(),
            "-u".to_string(),
            urgency.to_string(),
            "-a".to_string(),
            "Asmonux.Assis".to_string(),
            "-h".to_string(),
            "string:desktop-entry:asmonux-assis".to_string(),
        ];
        if let Some(cat) = &req.category {
            args.push("-c".to_string());
            args.push(cat.clone());
        }
        if let Some(icon) = &req.icon {
            args.push("-i".to_string());
            args.push(icon.clone());
        }
        if req.transient {
            args.push("-e".to_string());
            args.push("-t".to_string());
            args.push("5000".to_string());
        } else if req.urgency == NotificationUrgency::Critical {
            args.push("-h".to_string());
            args.push("boolean:resident:true".to_string());
            args.push("-h".to_string());
            args.push("string:sound-name:alarm-clock-elapsed".to_string());
        }
        args.push(req.title.clone());
        args.push(req.body.clone());

        if let Ok(output) = Command::new("notify-send")
            .args(&args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if output.status.success() {
                let id = String::from_utf8_lossy(&output.stdout)
                    .trim()
                    .parse::<u32>()
                    .ok();
                return Ok(id);
            }
        }

        // Fallback via D-Bus (`gdbus`) caso `notify-send` não esteja instalado na distro.
        let icon_name = req.icon.as_deref().unwrap_or("alarm-symbolic");
        let urgency_byte: u8 = match req.urgency {
            NotificationUrgency::Normal => 1,
            NotificationUrgency::Critical => 2,
        };
        let hints = format!(
            "{{'desktop-entry': <'asmonux-assis'>, 'urgency': <byte {}>}}",
            urgency_byte
        );
        let timeout_ms: i32 = if req.urgency == NotificationUrgency::Critical {
            0
        } else {
            5000
        };
        let out = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.Notifications.Notify",
                "Asmonux.Assis",
                "0",
                icon_name,
                &req.title,
                &req.body,
                "[]",
                &hints,
                &timeout_ms.to_string(),
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("Falha ao enviar notificação no Linux: {}", e))?;
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let id = stdout
                .trim()
                .trim_start_matches("(uint32 ")
                .trim_end_matches(",)")
                .trim()
                .parse::<u32>()
                .ok();
            return Ok(id);
        }
        return Err("Não foi possível enviar notificação para o sistema operacional.".to_string());
    }

    #[cfg(all(not(test), target_os = "macos"))]
    {
        let sound = match req.urgency {
            NotificationUrgency::Critical => "Glass",
            NotificationUrgency::Normal => "Pop",
        };
        let script = format!(
            "display notification \"{}\" with title \"{}\" sound name \"{}\"",
            req.body.replace('\\', "\\\\").replace('"', "'"),
            req.title.replace('\\', "\\\\").replace('"', "'"),
            sound
        );
        Command::new("osascript")
            .args(["-e", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Falha ao enviar notificação no macOS: {}", e))?;
        Ok(None)
    }

    #[cfg(all(not(test), target_os = "windows"))]
    {
        let xml_escape = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('\'', "&apos;")
                .replace('"', "&quot;")
        };
        let t_xml = xml_escape(&req.title);
        let b_xml = xml_escape(&req.body);
        let t_ps = req.title.replace('\'', "''");
        let b_ps = req.body.replace('\'', "''");
        let scenario = if req.urgency == NotificationUrgency::Critical {
            " scenario=\"alarm\""
        } else {
            ""
        };
        let audio = if req.urgency == NotificationUrgency::Critical {
            "<audio src=\"ms-winsoundevent:Notification.Looping.Alarm\" loop=\"true\"/>"
        } else {
            "<audio src=\"ms-winsoundevent:Notification.Default\"/>"
        };
        let ps = format!(
            "try {{ \
               [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
               [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; \
               $xml = New-Object Windows.Data.Xml.Dom.XmlDocument; \
               $xml.LoadXml('<toast{scenario}><visual><binding template=\"ToastText02\"><text id=\"1\">{t_xml}</text><text id=\"2\">{b_xml}</text></binding></visual>{audio}</toast>'); \
               $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
               $appId = 'Asmonux.Assis'; \
               [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast); \
             }} catch {{ \
               Add-Type -AssemblyName System.Windows.Forms; \
               $n = New-Object System.Windows.Forms.NotifyIcon; \
               $n.Icon = [System.Drawing.SystemIcons]::Information; \
               $n.Visible = $true; \
               $n.ShowBalloonTip(8000, '{t_ps}', '{b_ps}', [System.Windows.Forms.ToolTipIcon]::Info); \
               Start-Sleep -Seconds 9; $n.Dispose(); \
             }}"
        );
        Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Falha ao enviar notificação no Windows: {}", e))?;
        Ok(None)
    }
    #[cfg(all(not(test), not(any(target_os = "linux", target_os = "macos", target_os = "windows"))))]
    {
        let _ = req;
        Ok(None)
    }
}

/// Fecha uma notificação persistente anterior pelo ID no Linux (GNOME/KDE/XFCE).
pub fn close_os_notification(id: u32) {
    #[cfg(all(not(test), target_os = "linux"))]
    {
        let _ = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.Notifications.CloseNotification",
                &id.to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
    #[cfg(any(test, not(target_os = "linux")))]
    {
        let _ = id;
    }
}

/// Extrai mensagem quando o usuário pede explicitamente para enviar um aviso/notificação ao S.O.
/// Ex.: "enviar aviso para o sistema: reunião em 5 min", "notificar o sistema operacional: backup ok".
pub fn parse_os_notification_command(raw: &str, lower: &str) -> Option<(String, String)> {
    let triggers = [
        "enviar aviso para o sistema",
        "enviar aviso pro sistema",
        "enviar aviso no sistema",
        "enviar notificação para o sistema",
        "enviar notificacao para o sistema",
        "disparar aviso para o sistema",
        "disparar aviso no sistema",
        "disparar notificação para o sistema",
        "disparar notificacao para o sistema",
        "notificar o sistema operacional",
        "notificar o sistema",
        "notificação do sistema",
        "notificacao do sistema",
        "aviso para o sistema",
        "aviso no sistema",
        "send system notification",
        "send os notification",
        "system notification",
        "notify os",
        "enviar notificación al sistema",
        "enviar notificacion al sistema",
        "notificar al sistema",
    ];
    let matched = triggers.iter().find(|t| lower.contains(**t))?;
    let idx = lower.find(matched)?;
    let after = raw[idx + matched.len()..]
        .trim_start_matches(|c: char| matches!(c, ' ' | ':' | '-' | ',' | '.'))
        .trim();
    // Remove prefixo "operacional" se ainda sobrou
    let after_clean = after
        .strip_prefix("operacional")
        .or_else(|| after.strip_prefix("Operacional"))
        .unwrap_or(after)
        .trim_start_matches(|c: char| matches!(c, ' ' | ':' | '-' | ',' | '.'))
        .trim();
    let body = if after_clean.is_empty() {
        "Aviso disparado pelo Asmonux.Assis.".to_string()
    } else {
        after_clean.to_string()
    };
    Some(("Asmonux.Assis".to_string(), body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_explicit_os_notification_requests() {
        assert_eq!(
            parse_os_notification_command(
                "enviar aviso para o sistema: reunião em 5 minutos",
                "enviar aviso para o sistema: reunião em 5 minutos"
            ),
            Some(("Asmonux.Assis".to_string(), "reunião em 5 minutos".to_string()))
        );
        assert_eq!(
            parse_os_notification_command(
                "send system notification: Build finished",
                "send system notification: build finished"
            ),
            Some(("Asmonux.Assis".to_string(), "Build finished".to_string()))
        );
    }
}
