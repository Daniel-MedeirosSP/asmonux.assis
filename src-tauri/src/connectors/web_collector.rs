use crate::safety::{sanitize_html_for_llm, validate_url};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectedWebPage {
    pub url: String,
    pub raw_html: String,
    pub sanitized_text: String,
}

pub async fn fetch_safe_web_page(raw_url: &str) -> Result<CollectedWebPage, String> {
    let parsed = validate_url(raw_url).map_err(|e| e.to_string())?;

    let client = Client::builder()
        .timeout(Duration::from_secs(4))
        .user_agent("AsmonuxAssisWidget/0.1 (SafeOfflineAssistant)")
        .redirect(reqwest::redirect::Policy::limited(3))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(parsed.clone())
        .send()
        .await
        .map_err(|e| format!("Falha ao acessar URL '{}': {}", parsed, e))?;

    // Re-validate final URL after redirects to block SSRF or unsafe redirects
    validate_url(resp.url().as_str()).map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("HTTP {} ao coletar '{}'", resp.status(), parsed));
    }

    let raw_html = resp.text().await.map_err(|e| e.to_string())?;
    let sanitized_text = sanitize_html_for_llm(&raw_html, 4500);

    Ok(CollectedWebPage {
        url: parsed.to_string(),
        raw_html,
        sanitized_text,
    })
}
