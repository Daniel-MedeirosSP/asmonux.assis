//! Detecção multiplataforma do idioma do sistema operacional (Linux, Windows e macOS).
//!
//! Garante que as respostas do assistente, hora/data, alarmes, notificações e instruções do LLM
//! respeitem automaticamente o idioma configurado no S.O. do usuário.

use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::process::Command;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AppLocale {
    Pt,
    En,
    Es,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemLocaleInfo {
    pub locale: AppLocale,
    pub raw_tag: String,
    pub language_name: String,
}

impl AppLocale {
    pub fn from_tag(tag: &str) -> Self {
        let lower = tag.trim().to_lowercase();
        if lower.starts_with("pt") {
            Self::Pt
        } else if lower.starts_with("es") {
            Self::Es
        } else if lower.starts_with("en") {
            Self::En
        } else {
            // Fallback padrão para idiomas não mapeados: inglês internacional
            Self::En
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Pt => "pt",
            Self::En => "en",
            Self::Es => "es",
        }
    }

    pub fn language_name(self) -> &'static str {
        match self {
            Self::Pt => "Português",
            Self::En => "English",
            Self::Es => "Español",
        }
    }

    pub fn llm_instruction(self) -> &'static str {
        match self {
            Self::Pt => "Idioma do S.O.: Português (pt). Responda SEMPRE em português.",
            Self::En => "OS Language: English (en). ALWAYS reply in English.",
            Self::Es => "Idioma del S.O.: Español (es). Responde SIEMPRE en español.",
        }
    }
}

/// Detecta o locale real do S.O. atual.
/// Permite override explícito via `ASMONUX_ASSIS_LANG` (útil em testes ou preferência manual).
pub fn detect_system_locale() -> SystemLocaleInfo {
    if let Ok(explicit) = std::env::var("ASMONUX_ASSIS_LANG") {
        let clean = normalize_locale_tag(&explicit);
        if !clean.is_empty() {
            let locale = AppLocale::from_tag(&clean);
            return SystemLocaleInfo {
                locale,
                raw_tag: clean,
                language_name: locale.language_name().to_string(),
            };
        }
    }

    // 1. Variáveis padrão POSIX/Linux/macOS (também funcionam em Git Bash/WSL no Windows)
    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(val) = std::env::var(var) {
            let first = val.split(':').next().unwrap_or("");
            let clean = normalize_locale_tag(first);
            if !clean.is_empty() && clean != "c" && clean != "posix" {
                let locale = AppLocale::from_tag(&clean);
                return SystemLocaleInfo {
                    locale,
                    raw_tag: clean,
                    language_name: locale.language_name().to_string(),
                };
            }
        }
    }

    // 2. Fallback nativo por plataforma
    #[cfg(target_os = "windows")]
    {
        if let Ok(out) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "[System.Globalization.CultureInfo]::CurrentUICulture.Name",
            ])
            .output()
        {
            let tag = normalize_locale_tag(&String::from_utf8_lossy(&out.stdout));
            if !tag.is_empty() {
                let locale = AppLocale::from_tag(&tag);
                return SystemLocaleInfo {
                    locale,
                    raw_tag: tag,
                    language_name: locale.language_name().to_string(),
                };
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
        {
            let tag = normalize_locale_tag(&String::from_utf8_lossy(&out.stdout));
            if !tag.is_empty() {
                let locale = AppLocale::from_tag(&tag);
                return SystemLocaleInfo {
                    locale,
                    raw_tag: tag,
                    language_name: locale.language_name().to_string(),
                };
            }
        }
    }

    // Fallback seguro quando nenhuma variável POSIX/OS estiver definida
    SystemLocaleInfo {
        locale: AppLocale::En,
        raw_tag: "en-US".to_string(),
        language_name: AppLocale::En.language_name().to_string(),
    }
}

fn normalize_locale_tag(raw: &str) -> String {
    let base = raw.trim().split('.').next().unwrap_or("").split('@').next().unwrap_or("");
    base.replace('_', "-").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_locale_tags_correctly() {
        assert_eq!(AppLocale::from_tag("pt_BR.UTF-8"), AppLocale::Pt);
        assert_eq!(AppLocale::from_tag("pt-PT"), AppLocale::Pt);
        assert_eq!(AppLocale::from_tag("en-US"), AppLocale::En);
        assert_eq!(AppLocale::from_tag("en_GB"), AppLocale::En);
        assert_eq!(AppLocale::from_tag("es_ES"), AppLocale::Es);
        assert_eq!(AppLocale::from_tag("es-MX"), AppLocale::Es);
        assert_eq!(AppLocale::from_tag("fr-FR"), AppLocale::En);
    }

    #[test]
    fn normalizes_posix_tags() {
        assert_eq!(normalize_locale_tag("pt_BR.UTF-8"), "pt-BR");
        assert_eq!(normalize_locale_tag("en_US.utf8@euro"), "en-US");
    }
}
