use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use sysinfo::System;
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

/// Perfil de equilíbrio entre performance (Celeron / 4 GB RAM) e qualidade visual/IA.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PerformanceProfile {
    Auto,
    Performance,
    Balanced,
    Quality,
}

impl Default for PerformanceProfile {
    fn default() -> Self {
        Self::Auto
    }
}

/// Como o clima descobre a localização: pela cidade cadastrada ou pelo IP da conexão.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WeatherLocationMode {
    Ip,
    Cadastro,
}

impl Default for WeatherLocationMode {
    fn default() -> Self {
        Self::Ip
    }
}

/// Parâmetros concretos aplicados ao motor 3D e ao `llama-server` conforme o perfil efetivo.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct PerformanceTuning {
    pub llm_ctx: u32,
    pub llm_batch: u32,
    pub llm_ubatch: u32,
    pub llm_gpu_layers: i32,
    pub llm_no_warmup: bool,
    pub llm_idle_shutdown_secs: u64,
    pub min_free_ram_mb: u64,
    pub render_antialias: bool,
    pub render_max_dpr: f32,
    pub render_use_pmrem: bool,
    pub render_focused_fps: u32,
    pub render_background_fps: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HardwareProfileSnapshot {
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub cpu_cores: usize,
    pub is_low_spec: bool,
    pub configured_profile: PerformanceProfile,
    pub effective_profile: PerformanceProfile,
    pub tuning: PerformanceTuning,
}

pub fn resolve_effective_profile(
    configured: PerformanceProfile,
    total_ram_mb: u64,
    cpu_cores: usize,
) -> PerformanceProfile {
    let is_low_spec = (total_ram_mb > 0 && total_ram_mb <= 5120) || cpu_cores <= 2;
    match configured {
        PerformanceProfile::Auto => {
            if is_low_spec {
                PerformanceProfile::Performance
            } else {
                PerformanceProfile::Balanced
            }
        }
        explicit => explicit,
    }
}

pub fn tuning_for_profile(effective: PerformanceProfile) -> PerformanceTuning {
    match effective {
        PerformanceProfile::Performance => PerformanceTuning {
            llm_ctx: 1024,
            llm_batch: 128,
            llm_ubatch: 128,
            llm_gpu_layers: 0,
            llm_no_warmup: true,
            llm_idle_shutdown_secs: 8,
            min_free_ram_mb: 420,
            render_antialias: false,
            render_max_dpr: 1.0,
            render_use_pmrem: false,
            render_focused_fps: 18,
            render_background_fps: 5,
        },
        PerformanceProfile::Quality => PerformanceTuning {
            llm_ctx: 4096,
            llm_batch: 512,
            llm_ubatch: 512,
            llm_gpu_layers: 99,
            llm_no_warmup: false,
            llm_idle_shutdown_secs: 45,
            min_free_ram_mb: 250,
            render_antialias: true,
            render_max_dpr: 2.0,
            render_use_pmrem: true,
            render_focused_fps: 60,
            render_background_fps: 15,
        },
        PerformanceProfile::Auto | PerformanceProfile::Balanced => PerformanceTuning {
            llm_ctx: 2048,
            llm_batch: 256,
            llm_ubatch: 256,
            llm_gpu_layers: 99,
            llm_no_warmup: false,
            llm_idle_shutdown_secs: 15,
            min_free_ram_mb: 350,
            render_antialias: true,
            render_max_dpr: 1.35,
            render_use_pmrem: true,
            render_focused_fps: 30,
            render_background_fps: 10,
        },
    }
}

pub fn detect_hardware_profile(configured: PerformanceProfile) -> HardwareProfileSnapshot {
    let mut sys = System::new();
    sys.refresh_memory();
    let total_ram_mb = sys.total_memory() / (1024 * 1024);
    let available_ram_mb = sys.available_memory() / (1024 * 1024);
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    let is_low_spec = (total_ram_mb > 0 && total_ram_mb <= 5120) || cpu_cores <= 2;
    let effective_profile = resolve_effective_profile(configured, total_ram_mb, cpu_cores);
    HardwareProfileSnapshot {
        total_ram_mb,
        available_ram_mb,
        cpu_cores,
        is_low_spec,
        configured_profile: configured,
        effective_profile,
        tuning: tuning_for_profile(effective_profile),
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
    #[serde(default)]
    pub performance_profile: PerformanceProfile,
    /// Localização do clima: `ip` (padrão) ou `cadastro` (usa `weather_city`).
    #[serde(default)]
    pub weather_location_mode: WeatherLocationMode,
    /// Cidade cadastrada pelo usuário na aba Configurações; vazia = sem cidade.
    #[serde(default)]
    pub weather_city: String,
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
            performance_profile: PerformanceProfile::Auto,
            weather_location_mode: WeatherLocationMode::Ip,
            weather_city: String::new(),
        }
    }

    /// Consulta da WeatherAPI: a cidade cadastrada no modo `cadastro`; caso contrário, o IP.
    pub fn weather_query(&self) -> String {
        let city = self.weather_city.trim();
        match self.weather_location_mode {
            WeatherLocationMode::Cadastro if !city.is_empty() => city.to_string(),
            _ => crate::connectors::weather::DEFAULT_WEATHER_QUERY.to_string(),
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
        assert_eq!(cfg.performance_profile, PerformanceProfile::Auto);

        // Celeron 4 GB / 2 cores -> Auto escolhe Performance automaticamente
        assert_eq!(
            resolve_effective_profile(PerformanceProfile::Auto, 4096, 2),
            PerformanceProfile::Performance
        );
        // Máquina intermediária/forte -> Auto escolhe Balanced
        assert_eq!(
            resolve_effective_profile(PerformanceProfile::Auto, 16384, 8),
            PerformanceProfile::Balanced
        );
        // Escolha explícita do usuário sempre prevalece
        assert_eq!(
            resolve_effective_profile(PerformanceProfile::Quality, 4096, 2),
            PerformanceProfile::Quality
        );
        let perf_t = tuning_for_profile(PerformanceProfile::Performance);
        let qual_t = tuning_for_profile(PerformanceProfile::Quality);
        assert!(perf_t.llm_ctx < qual_t.llm_ctx);
        assert!(!perf_t.render_antialias && qual_t.render_antialias);
        assert!(perf_t.render_focused_fps < qual_t.render_focused_fps);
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

#[cfg(test)]
mod weather_location_tests {
    use super::*;

    fn cfg_with(mode: WeatherLocationMode, city: &str) -> AsmonuxAssisConfig {
        let mut cfg = AsmonuxAssisConfig::new_with_base_dir(std::env::temp_dir());
        cfg.weather_location_mode = mode;
        cfg.weather_city = city.to_string();
        cfg
    }

    #[test]
    fn modo_cadastro_usa_a_cidade_e_ip_ignora_a_cidade() {
        assert_eq!(cfg_with(WeatherLocationMode::Cadastro, "  Campinas ").weather_query(), "Campinas");
        assert_eq!(cfg_with(WeatherLocationMode::Ip, "Campinas").weather_query(), "auto:ip");
    }

    #[test]
    fn modo_cadastro_sem_cidade_cai_para_o_ip() {
        assert_eq!(cfg_with(WeatherLocationMode::Cadastro, "   ").weather_query(), "auto:ip");
    }

    #[test]
    fn config_antigo_sem_campos_de_clima_carrega_com_padrao() {
        let json = r#"{
            "data_dir": "/tmp/a", "logs_dir": "/tmp/a/logs", "models_dir": "/tmp/a/models",
            "llm_model_path": "/tmp/a/m.gguf", "llm_binary_path": "llama-server", "llm_port": 8080,
            "llm_power_mode": "auto", "idle_shutdown_secs": 15, "stt_binary_path": "s",
            "stt_model_path": "/tmp/a/stt", "stt_language": "pt", "tts_binary_path": "piper",
            "tts_voice_model_path": "/tmp/a/tts", "selected_avatar": "smartbot",
            "default_search_engines": ["duckduckgo"], "browser_bridge_port": 47891,
            "browser_bridge_token": "t", "always_on_top": false
        }"#;
        let cfg: AsmonuxAssisConfig = serde_json::from_str(json).expect("config antigo válido");
        assert_eq!(cfg.weather_location_mode, WeatherLocationMode::Ip);
        assert_eq!(cfg.weather_city, "");
    }
}
