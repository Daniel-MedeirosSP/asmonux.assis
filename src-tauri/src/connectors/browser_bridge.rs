use crate::safety::{sanitize_html_for_llm, validate_url};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserTabSnapshot {
    pub browser: String,
    pub url: String,
    pub title: String,
    pub raw_html: String,
    pub ranked_items: Vec<String>,
    pub sanitized_text: String,
    pub captured_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
struct IncomingTabPayload {
    browser: String,
    url: String,
    title: String,
    #[serde(default)]
    html: String,
    #[serde(default)]
    ranked_items: Vec<String>,
}

#[derive(Clone)]
pub struct BrowserBridgeState {
    latest_tab: Arc<RwLock<Option<BrowserTabSnapshot>>>,
    token: String,
}

impl BrowserBridgeState {
    pub fn new(token: String) -> Self {
        Self {
            latest_tab: Arc::new(RwLock::new(None)),
            token,
        }
    }

    pub async fn get_latest(&self) -> Option<BrowserTabSnapshot> {
        self.latest_tab.read().await.clone()
    }

    pub async fn set_latest(&self, snap: BrowserTabSnapshot) {
        *self.latest_tab.write().await = Some(snap);
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Starts local authenticated HTTP bridge on 127.0.0.1:<port> for Chrome, Edge, Firefox, Safari extensions.
    pub fn spawn_server(&self, port: u16) {
        let state = self.clone();
        tokio::spawn(async move {
            let addr = format!("127.0.0.1:{}", port);
            let Ok(listener) = TcpListener::bind(&addr).await else {
                return;
            };
            while let Ok((mut socket, _)) = listener.accept().await {
                let st = state.clone();
                tokio::spawn(async move {
                    let _ = handle_connection(&mut socket, &st).await;
                });
            }
        });
    }
}

async fn handle_connection(
    socket: &mut tokio::net::TcpStream,
    state: &BrowserBridgeState,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(socket);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(());
    }

    let mut content_length: usize = 0;
    let mut provided_token = String::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let lower = line.to_lowercase();
        if let Some(rest) = lower.strip_prefix("content-length:") {
            content_length = rest.trim().parse().unwrap_or(0);
        } else if lower.starts_with("x-asmonux-assis-token:") {
            if let Some((_, val)) = line.split_once(':') {
                provided_token = val.trim().to_string();
            }
        }
    }

    if request_line.starts_with("OPTIONS ") {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type, X-Asmonux-Assis-Token\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nContent-Length: 0\r\n\r\n";
        reader.get_mut().write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    if provided_token != state.token() {
        let body = r#"{"error":"unauthorized"}"#;
        let resp = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        reader.get_mut().write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    if request_line.starts_with("GET /health ") {
        let body = r#"{"status":"ok"}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        reader.get_mut().write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    if request_line.starts_with("POST /tab ") {
        let capped = content_length.min(2 * 1024 * 1024);
        let mut buf = vec![0u8; capped];
        reader.read_exact(&mut buf).await?;

        let (status, body) = match serde_json::from_slice::<IncomingTabPayload>(&buf) {
            Ok(payload) => match validate_url(&payload.url) {
                Ok(_) => {
                    let sanitized = sanitize_html_for_llm(&payload.html, 4500);
                    let snap = BrowserTabSnapshot {
                        browser: payload.browser,
                        url: payload.url,
                        title: payload.title,
                        raw_html: payload.html,
                        ranked_items: payload.ranked_items,
                        sanitized_text: sanitized,
                        captured_at: Utc::now(),
                    };
                    state.set_latest(snap).await;
                    ("200 OK", r#"{"accepted":true}"#.to_string())
                }
                Err(err) => (
                    "403 Forbidden",
                    serde_json::json!({ "accepted": false, "error": err.to_string() }).to_string(),
                ),
            },
            Err(e) => (
                "400 Bad Request",
                serde_json::json!({ "accepted": false, "error": e.to_string() }).to_string(),
            ),
        };

        let resp = format!(
            "HTTP/1.1 {}\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
            status,
            body.len(),
            body
        );
        reader.get_mut().write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    let body = r#"{"error":"not_found"}"#;
    let resp = format!(
        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    reader.get_mut().write_all(resp.as_bytes()).await?;
    Ok(())
}
