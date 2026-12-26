//! Clima atual via WeatherAPI (current.json).
//!
//! A chave vem só da variável de ambiente `WEATHER_API_KEY` (nunca do config.json nem do repositório).
//! A localização vem das configurações: cidade cadastrada ou `auto:ip` (ver `AsmonuxAssisConfig::weather_query`).

use serde::{Deserialize, Serialize};

pub const WEATHER_API_KEY_ENV: &str = "WEATHER_API_KEY";
pub const DEFAULT_WEATHER_QUERY: &str = "auto:ip";
const CURRENT_ENDPOINT: &str = "https://api.weatherapi.com/v1/current.json";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WeatherSnapshot {
    pub location: String,
    pub temp_c: f64,
    pub feels_like_c: f64,
    pub humidity: u32,
    pub wind_kph: f64,
    pub condition: String,
    pub last_updated: String,
}

#[derive(Deserialize)]
struct CurrentResponse {
    location: Location,
    current: Current,
}

#[derive(Deserialize)]
struct Location {
    name: String,
}

#[derive(Deserialize)]
struct Current {
    last_updated: String,
    temp_c: f64,
    feelslike_c: f64,
    humidity: u32,
    wind_kph: f64,
    condition: Condition,
}

#[derive(Deserialize)]
struct Condition {
    text: String,
}

/// Lê a chave do ambiente. Vazia ou só com espaços conta como ausente.
pub fn api_key_from_env() -> Option<String> {
    std::env::var(WEATHER_API_KEY_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Monta a URL de consulta com a chave e a cidade codificadas.
pub fn build_current_url(api_key: &str, query: &str) -> Result<url::Url, String> {
    let mut url = url::Url::parse(CURRENT_ENDPOINT).map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("key", api_key)
        .append_pair("q", query)
        .append_pair("lang", "pt");
    Ok(url)
}

/// Converte a resposta JSON do current.json no resumo usado pela interface.
pub fn parse_current(body: &str) -> Result<WeatherSnapshot, String> {
    let parsed: CurrentResponse =
        serde_json::from_str(body).map_err(|_| "Resposta da WeatherAPI em formato inesperado.".to_string())?;
    Ok(WeatherSnapshot {
        location: parsed.location.name,
        temp_c: parsed.current.temp_c,
        feels_like_c: parsed.current.feelslike_c,
        humidity: parsed.current.humidity,
        wind_kph: parsed.current.wind_kph,
        condition: parsed.current.condition.text,
        last_updated: parsed.current.last_updated,
    })
}

/// Mensagem amigável para um status HTTP da WeatherAPI (sem URL, para não vazar a chave).
pub fn status_message(status: u16) -> String {
    match status {
        400 => "Cidade não encontrada na WeatherAPI. Confira a cidade na aba Configurações.".to_string(),
        401 | 403 => "Chave da WeatherAPI inválida ou sem permissão. Confira WEATHER_API_KEY.".to_string(),
        429 => "Limite de consultas da WeatherAPI atingido. Tente mais tarde.".to_string(),
        other => format!("Falha ao consultar a WeatherAPI (HTTP {}).", other),
    }
}

/// Busca o clima atual. Erros nunca contêm a URL (ela leva a chave).
pub async fn fetch_current(client: &reqwest::Client, api_key: &str, query: &str) -> Result<WeatherSnapshot, String> {
    let url = build_current_url(api_key, query)?;
    let response = client.get(url).send().await.map_err(|_| {
        "Sem conexão com a WeatherAPI. Verifique a internet.".to_string()
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(status_message(status.as_u16()));
    }
    let body = response
        .text()
        .await
        .map_err(|_| "Não foi possível ler a resposta da WeatherAPI.".to_string())?;
    parse_current(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "location": {"name": "Campinas", "region": "Sao Paulo", "country": "Brazil"},
        "current": {
            "last_updated": "2026-12-26 14:30",
            "temp_c": 27.4,
            "feelslike_c": 29.1,
            "humidity": 58,
            "wind_kph": 11.5,
            "condition": {"text": "Parcialmente nublado", "icon": "//cdn/x.png", "code": 1003}
        }
    }"#;

    #[test]
    fn parse_current_extrai_campos_usados() {
        let w = parse_current(SAMPLE).expect("resposta válida");
        assert_eq!(
            w,
            WeatherSnapshot {
                location: "Campinas".into(),
                temp_c: 27.4,
                feels_like_c: 29.1,
                humidity: 58,
                wind_kph: 11.5,
                condition: "Parcialmente nublado".into(),
                last_updated: "2026-12-26 14:30".into(),
            }
        );
    }

    #[test]
    fn parse_current_rejeita_json_inesperado() {
        let erro = parse_current(r#"{"error":{"code":1002,"message":"API key is missing."}}"#).unwrap_err();
        assert!(erro.contains("formato inesperado"));
    }

    #[test]
    fn url_codifica_cidade_e_inclui_chave() {
        let url = build_current_url("abc123", "São Paulo").unwrap();
        let q: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert!(q.contains(&("key".into(), "abc123".into())));
        assert!(q.contains(&("q".into(), "São Paulo".into())));
        assert!(q.contains(&("lang".into(), "pt".into())));
        assert!(url.as_str().contains("S%C3%A3o+Paulo") || url.as_str().contains("S%C3%A3o%20Paulo"));
    }

    #[test]
    fn mensagens_de_status_nao_expoem_chave() {
        assert!(status_message(401).contains("WEATHER_API_KEY"));
        assert!(status_message(400).contains("Configurações"));
        assert!(!status_message(500).contains("key="));
    }
}
