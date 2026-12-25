use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;

pub const MAX_LLM_MODEL_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB strict budget
/// STT: NVIDIA Parakeet TDT 0.6B v3 via sherpa-onnx (substituiu o whisper.cpp).
pub const DEFAULT_STT_MODEL_DIR: &str = "parakeet-tdt-0.6b-v3-int8";
pub const DEFAULT_STT_BINARY: &str = "sherpa-onnx-offline";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON parse/serialize error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LlmPowerMode {
    Auto,
    On,
    Off,
}

impl Default for LlmPowerMode {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsmonuxAssisConfig {
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub models_dir: PathBuf,
    pub llm_model_path: PathBuf,
    pub llm_binary_path: String,
    pub llm_port: u16,
    pub llm_power_mode: LlmPowerMode,
    pub idle_shutdown_secs: u64,
    pub stt_binary_path: String,
    pub stt_model_path: PathBuf,
    pub stt_language: String,
    pub tts_binary_path: String,
    pub tts_voice_model_path: PathBuf,
    pub selected_avatar: String,
    pub default_search_engines: Vec<String>,
    pub browser_bridge_port: u16,
    pub browser_bridge_token: String,
    pub always_on_top: bool,
}

impl AsmonuxAssisConfig {
    /// `~/.asmonux.assis`, or `ASMONUX_ASSIS_HOME` when set (portable installs, first-run tests).
    pub fn default_base_dir() -> PathBuf {
        if let Some(home) = std::env::var_os("ASMONUX_ASSIS_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home);
        }
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".asmonux.assis")
    }

    pub fn new_with_base_dir(base_dir: impl AsRef<Path>) -> Self {
        let base = base_dir.as_ref().to_path_buf();
        let logs_dir = base.join("logs");
        let models_dir = base.join("models");
        Self {
            data_dir: base,
            logs_dir,
            llm_model_path: models_dir.join("asmonux-assis-typed-q4_k_m.gguf"),
            stt_model_path: models_dir.join(DEFAULT_STT_MODEL_DIR),
            tts_voice_model_path: models_dir.join("pt_BR-faber-medium.onnx"),
            models_dir,
            llm_binary_path: "llama-server".to_string(),
            llm_port: 47892,
            llm_power_mode: LlmPowerMode::Auto,
            idle_shutdown_secs: 15,
            stt_binary_path: DEFAULT_STT_BINARY.to_string(),
            stt_language: "pt".to_string(),
            tts_binary_path: "piper".to_string(),
            selected_avatar: "smartbot".to_string(),
            default_search_engines: vec!["duckduckgo".to_string()],
            browser_bridge_port: 47891,
            browser_bridge_token: Uuid::new_v4().to_string(),
            always_on_top: false,
        }
    }

    pub fn config_file_path(base_dir: &Path) -> PathBuf {
        base_dir.join("config.json")
    }

    pub fn load_or_create(base_dir: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let base = base_dir.as_ref();
        fs::create_dir_all(base)?;
        let cfg_path = Self::config_file_path(base);
        let mut cfg = if cfg_path.exists() {
            let raw = fs::read_to_string(&cfg_path)?;
            serde_json::from_str::<Self>(&raw)?
        } else {
            let created = Self::new_with_base_dir(base);
            created.save()?;
            created
        };
        fs::create_dir_all(&cfg.logs_dir)?;
        fs::create_dir_all(&cfg.models_dir)?;
        if cfg.migrate_stt_to_parakeet() {
            cfg.save()?;
        }
        if cfg.browser_bridge_token.trim().is_empty() {
            cfg.browser_bridge_token = Uuid::new_v4().to_string();
            cfg.save()?;
        }
        Ok(cfg)
    }

    /// Configs criadas com o whisper.cpp (`whisper-cli` + `ggml-*.bin`) passam para o Parakeet.
    /// Uma config que aponta outro motor/modelo de propósito fica como está.
    pub fn migrate_stt_to_parakeet(&mut self) -> bool {
        let old_binary = self.stt_binary_path == "whisper-cli";
        let old_model = self
            .stt_model_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with("ggml-") && n.ends_with(".bin"))
            .unwrap_or(false);
        if !(old_binary && old_model) {
            return false;
        }
        self.stt_binary_path = DEFAULT_STT_BINARY.to_string();
        self.stt_model_path = self.models_dir.join(DEFAULT_STT_MODEL_DIR);
        true
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(&self.logs_dir)?;
        fs::create_dir_all(&self.models_dir)?;
        let path = Self::config_file_path(&self.data_dir);
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn new_configs_use_parakeet_and_old_whisper_configs_are_migrated() {
        let dir = tempdir().unwrap();
        let mut cfg = AsmonuxAssisConfig::new_with_base_dir(dir.path());
        assert_eq!(cfg.stt_binary_path, "sherpa-onnx-offline");
        assert_eq!(cfg.stt_model_path, dir.path().join("models").join(DEFAULT_STT_MODEL_DIR));
        assert!(!cfg.migrate_stt_to_parakeet(), "config nova não muda");

        cfg.stt_binary_path = "whisper-cli".to_string();
        cfg.stt_model_path = cfg.models_dir.join("ggml-tiny.bin");
        cfg.save().unwrap();
        let loaded = AsmonuxAssisConfig::load_or_create(dir.path()).unwrap();
        assert_eq!(loaded.stt_binary_path, "sherpa-onnx-offline");
        assert_eq!(loaded.stt_model_path, dir.path().join("models").join(DEFAULT_STT_MODEL_DIR));

        // Motor escolhido de propósito pelo usuário: não mexe.
        let mut custom = AsmonuxAssisConfig::new_with_base_dir(dir.path());
        custom.stt_binary_path = "/opt/meu-stt".to_string();
        custom.stt_model_path = custom.models_dir.join("ggml-large.bin");
        assert!(!custom.migrate_stt_to_parakeet());
    }
}
