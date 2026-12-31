pub mod typed_action;

use crate::config::{
    detect_hardware_profile, tuning_for_profile, AsmonuxAssisConfig, LlmPowerMode,
    PerformanceProfile, MAX_LLM_MODEL_BYTES,
};
use crate::llm::typed_action::{parse_typed_action, typed_action_json_schema, TypedLlmAction};
use crate::runtime::resolve_binary;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("LLM está desligada manualmente (chave em OFF).")]
    PoweredOff,
    #[error("O modelo de IA ainda não está instalado ('{0}'). O download começa sozinho na primeira abertura; também dá para tocar em “Baixar” na caixa do assistente.")]
    MissingModel(String),
    #[error("Modelo excede o limite de 2 GiB ({actual_bytes} bytes > {max_bytes} bytes).")]
    ModelExceedsBudget { actual_bytes: u64, max_bytes: u64 },
    #[error("Falha ao iniciar llama-server: {0}")]
    SpawnFailed(String),
    #[error("Memória RAM disponível muito baixa ({available_mb} MB livres; mínimo {required_mb} MB para abrir a IA local sem travar o sistema). Ações rápidas (apps, sites, alarmes, documentos, agenda e contas) continuam funcionando normalmente.")]
    LowMemory { available_mb: u64, required_mb: u64 },
    #[error("Timeout aguardando llama-server ficar pronto dentro de {0}ms")]
    StartupTimeout(u64),
    #[error("Erro HTTP na chamada LLM: {0}")]
    Http(String),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LlmRuntimeState {
    Off,
    Sleeping,
    Starting,
    Ready,
    Generating,
    MissingModel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmStatusSnapshot {
    pub power_mode: LlmPowerMode,
    pub runtime_state: LlmRuntimeState,
    pub model_name: String,
    pub model_size_mb: u64,
    pub estimated_ram_mb: u64,
    pub last_boot_ms: Option<u64>,
    pub model_exists: bool,
}

#[derive(Debug, Serialize)]
struct ChatCompletionRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
    max_tokens: u32,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

struct LlmInner {
    power_mode: LlmPowerMode,
    performance_profile: PerformanceProfile,
    runtime_state: LlmRuntimeState,
    child: Option<Child>,
    last_used: Instant,
    last_boot_ms: Option<u64>,
    model_path: std::path::PathBuf,
    binary_path: String,
    port: u16,
    idle_shutdown_secs: u64,
    model_size_bytes: u64,
}

// A primeira carga do modelo direto do disco leva ~8 s (as seguintes, ~1 s): esperar falhava a 1ª pergunta.
#[cfg(not(target_os = "android"))]
const STARTUP_TIMEOUT_MS: u64 = 15_000;
#[cfg(target_os = "android")]
const STARTUP_TIMEOUT_MS: u64 = 45_000;

/// Manages the local <= 2GB LLM (`llama-server`) with 3-state power switch:
/// - `Auto`: 0 MB when idle, fast warm-up on demand (`--mmap`), auto-shutdown after idle timeout
/// - `On`: stays resident
/// - `Off`: immediately killed and blocked from auto-starting
#[derive(Clone)]
pub struct LlmLifecycleManager {
    inner: Arc<Mutex<LlmInner>>,
    http: Client,
}

impl LlmLifecycleManager {
    pub fn new(cfg: &AsmonuxAssisConfig) -> Self {
        let model_size_bytes = validate_model_file(&cfg.llm_model_path).unwrap_or(0);
        let initial_state = match cfg.llm_power_mode {
            LlmPowerMode::Off => LlmRuntimeState::Off,
            LlmPowerMode::Auto | LlmPowerMode::On => {
                if cfg.llm_model_path.exists() {
                    LlmRuntimeState::Sleeping
                } else {
                    LlmRuntimeState::MissingModel
                }
            }
        };

        let hw = detect_hardware_profile(cfg.performance_profile);
        let initial_idle_secs = hw.tuning.llm_idle_shutdown_secs;
        let inner = Arc::new(Mutex::new(LlmInner {
            power_mode: cfg.llm_power_mode,
            performance_profile: cfg.performance_profile,
            runtime_state: initial_state,
            child: None,
            last_used: Instant::now(),
            last_boot_ms: None,
            model_path: cfg.llm_model_path.clone(),
            binary_path: cfg.llm_binary_path.clone(),
            port: cfg.llm_port,
            idle_shutdown_secs: initial_idle_secs,
            model_size_bytes,
        }));

        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| Client::new());

        let mgr = Self { inner, http };
        mgr.spawn_idle_watchdog();
        mgr
    }

    fn spawn_idle_watchdog(&self) {
        let mgr = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            loop {
                interval.tick().await;
                let mut guard = mgr.inner.lock().await;
                if guard.power_mode == LlmPowerMode::Auto
                    && matches!(guard.runtime_state, LlmRuntimeState::Ready)
                    && guard.last_used.elapsed() >= Duration::from_secs(guard.idle_shutdown_secs)
                {
                    if let Some(mut child) = guard.child.take() {
                        let _ = child.kill().await;
                    }
                    guard.runtime_state = LlmRuntimeState::Sleeping;
                }
            }
        });
    }

    pub async fn status(&self) -> LlmStatusSnapshot {
        let mut guard = self.inner.lock().await;
        let model_exists = guard.model_path.exists();
        if model_exists && guard.model_size_bytes == 0 {
            guard.model_size_bytes = fs::metadata(&guard.model_path).map(|m| m.len()).unwrap_or(0);
        }
        let model_size_mb = guard.model_size_bytes / (1024 * 1024);
        let estimated_ram_mb = match guard.runtime_state {
            LlmRuntimeState::Ready | LlmRuntimeState::Generating | LlmRuntimeState::Starting => {
                model_size_mb.saturating_add(320).min(2048)
            }
            _ => 0,
        };
        let model_name = guard
            .model_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("asmonux-assis-typed-q4_k_m.gguf")
            .to_string();

        LlmStatusSnapshot {
            power_mode: guard.power_mode,
            runtime_state: guard.runtime_state,
            model_name,
            model_size_mb,
            estimated_ram_mb,
            last_boot_ms: guard.last_boot_ms,
            model_exists,
        }
    }

    /// Called after the installer finishes: points at the new model and leaves "missing model".
    pub async fn refresh_model(&self, model_path: PathBuf) {
        let mut guard = self.inner.lock().await;
        guard.model_path = model_path;
        guard.model_size_bytes = validate_model_file(&guard.model_path).unwrap_or(0);
        if guard.child.is_none() && guard.power_mode != LlmPowerMode::Off {
            guard.runtime_state = if guard.model_path.exists() {
                LlmRuntimeState::Sleeping
            } else {
                LlmRuntimeState::MissingModel
            };
        }
    }

    /// Atualiza o perfil de performance/qualidade ao vivo: ajusta contexto, batch, GPU e tempo de inatividade.
    pub async fn set_performance_profile(&self, profile: PerformanceProfile) {
        let hw = detect_hardware_profile(profile);
        let mut guard = self.inner.lock().await;
        let changed = guard.performance_profile != profile;
        guard.performance_profile = profile;
        guard.idle_shutdown_secs = hw.tuning.llm_idle_shutdown_secs;
        if changed && guard.child.is_some() {
            if let Some(mut child) = guard.child.take() {
                let _ = child.kill().await;
            }
            if guard.power_mode != LlmPowerMode::Off {
                guard.runtime_state = if guard.model_path.exists() {
                    LlmRuntimeState::Sleeping
                } else {
                    LlmRuntimeState::MissingModel
                };
            }
        }
    }

    pub async fn set_power_mode(&self, mode: LlmPowerMode) -> Result<LlmStatusSnapshot, LlmError> {
        {
            let mut guard = self.inner.lock().await;
            guard.power_mode = mode;
            if mode == LlmPowerMode::Off {
                if let Some(mut child) = guard.child.take() {
                    let _ = child.kill().await;
                }
                guard.runtime_state = LlmRuntimeState::Off;
            } else if mode == LlmPowerMode::Auto && guard.child.is_none() {
                guard.runtime_state = if guard.model_path.exists() {
                    LlmRuntimeState::Sleeping
                } else {
                    LlmRuntimeState::MissingModel
                };
            }
        }

        if mode == LlmPowerMode::On {
            self.ensure_ready().await?;
        }
        Ok(self.status().await)
    }

    /// Starts `llama-server` on demand if `power_mode` is `Auto` or `On`.
    pub async fn ensure_ready(&self) -> Result<(), LlmError> {
        let (binary, model_path, port, configured_profile) = {
            let mut guard = self.inner.lock().await;
            if guard.power_mode == LlmPowerMode::Off {
                return Err(LlmError::PoweredOff);
            }
            if let Some(child) = guard.child.as_mut() {
                if child.try_wait().ok().flatten().is_none() {
                    guard.last_used = Instant::now();
                    guard.runtime_state = LlmRuntimeState::Ready;
                    return Ok(());
                } else {
                    guard.child = None;
                }
            }
            let size = validate_model_file(&guard.model_path)?;
            guard.model_size_bytes = size;
            guard.runtime_state = LlmRuntimeState::Starting;
            (
                guard.binary_path.clone(),
                guard.model_path.clone(),
                guard.port,
                guard.performance_profile,
            )
        };

        let hw = detect_hardware_profile(configured_profile);
        let tuning = tuning_for_profile(hw.effective_profile);
        // Proteção Anti-OOM em máquinas de 4 GB RAM: evita congelar o sistema se a memória livre estiver crítica.
        if hw.total_ram_mb > 0 && hw.total_ram_mb <= 5120 && hw.available_ram_mb > 0 && hw.available_ram_mb < tuning.min_free_ram_mb {
            let mut guard = self.inner.lock().await;
            guard.runtime_state = LlmRuntimeState::Sleeping;
            return Err(LlmError::LowMemory {
                available_mb: hw.available_ram_mb,
                required_mb: tuning.min_free_ram_mb,
            });
        }

        let boot_start = Instant::now();
        let max_threads = match hw.effective_profile {
            PerformanceProfile::Performance => 4,
            PerformanceProfile::Quality => 8,
            _ => 6,
        };
        let cpu_threads = (hw.cpu_cores / 2).clamp(1, max_threads);
        let mut cmd = Command::new(resolve_binary(&binary));
        cmd.arg("-m")
            .arg(&model_path)
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("-c")
            .arg(tuning.llm_ctx.to_string())
            .arg("-t")
            .arg(cpu_threads.to_string())
            .arg("--parallel")
            .arg("1")
            .arg("-b")
            .arg(tuning.llm_batch.to_string())
            .arg("-ub")
            .arg(tuning.llm_ubatch.to_string());
        #[cfg(not(target_os = "android"))]
        cmd.arg("-fa")
            .arg("auto")
            .arg("-ctk")
            .arg("q8_0")
            .arg("-ctv")
            .arg("q8_0")
            .arg("--n-gpu-layers")
            .arg(tuning.llm_gpu_layers.to_string());
        #[cfg(target_os = "android")]
        cmd.arg("-fa")
            .arg("off")
            .arg("--n-gpu-layers")
            .arg("0");
        // Modelos com "raciocínio" (Qwen3, Granite...) gastariam os 240 tokens pensando:
        // respostas 3-4x mais lentas e às vezes vazias. Sem efeito nos demais.
        cmd.arg("--reasoning-budget")
            .arg("0");
        if tuning.llm_no_warmup {
            cmd.arg("--no-warmup");
        }
        #[cfg(target_os = "android")]
        {
            if let Some(log_path) = model_path.parent().and_then(|p| p.parent()).map(|d| d.join("logs").join("llama_server.log")) {
                let _ = std::fs::create_dir_all(log_path.parent().unwrap_or(std::path::Path::new(".")));
                if let Ok(f) = std::fs::File::create(&log_path) {
                    if let Ok(f2) = f.try_clone() {
                        cmd.stdout(Stdio::from(f)).stderr(Stdio::from(f2));
                    } else {
                        cmd.stdout(Stdio::null()).stderr(Stdio::null());
                    }
                } else {
                    cmd.stdout(Stdio::null()).stderr(Stdio::null());
                }
            } else {
                cmd.stdout(Stdio::null()).stderr(Stdio::null());
            }
        }
        #[cfg(not(target_os = "android"))]
        cmd.stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.kill_on_drop(true);

        let child = cmd.spawn().map_err(|e| LlmError::SpawnFailed(e.to_string()))?;

        {
            let mut guard = self.inner.lock().await;
            guard.child = Some(child);
        }

        let health_url = format!("http://127.0.0.1:{}/health", port);
        let timeout_ms = STARTUP_TIMEOUT_MS;
        while boot_start.elapsed() < Duration::from_millis(timeout_ms) {
            if let Ok(resp) = self.http.get(&health_url).send().await {
                if resp.status().is_success() {
                    let mut guard = self.inner.lock().await;
                    guard.runtime_state = LlmRuntimeState::Ready;
                    guard.last_used = Instant::now();
                    guard.last_boot_ms = Some(boot_start.elapsed().as_millis() as u64);
                    return Ok(());
                }
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }

        // Cleanup failed child
        {
            let mut guard = self.inner.lock().await;
            if let Some(mut c) = guard.child.take() {
                let _ = c.kill().await;
            }
            guard.runtime_state = LlmRuntimeState::Sleeping;
        }
        Err(LlmError::StartupTimeout(timeout_ms))
    }

    pub async fn chat(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: u32,
    ) -> Result<String, LlmError> {
        self.ensure_ready().await?;

        let port = {
            let mut guard = self.inner.lock().await;
            guard.runtime_state = LlmRuntimeState::Generating;
            guard.last_used = Instant::now();
            guard.port
        };

        let url = format!("http://127.0.0.1:{}/v1/chat/completions", port);
        let req = ChatCompletionRequest {
            model: "local-asmonux-assis".to_string(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: system_prompt.to_string(),
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: user_prompt.to_string(),
                },
            ],
            temperature: 0.35,
            max_tokens,
            stream: false,
            response_format: None,
        };

        let result = self.http.post(&url).json(&req).send().await;

        let mut guard = self.inner.lock().await;
        guard.last_used = Instant::now();
        if guard.power_mode == LlmPowerMode::Off {
            guard.runtime_state = LlmRuntimeState::Off;
        } else {
            guard.runtime_state = LlmRuntimeState::Ready;
        }
        drop(guard);

        let resp = result.map_err(|e| LlmError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LlmError::Http(format!("Status HTTP {}", resp.status())));
        }
        let body: ChatCompletionResponse =
            resp.json().await.map_err(|e| LlmError::Http(e.to_string()))?;

        Ok(body
            .choices
            .into_iter()
            .next()
            .map(|c| c.message.content.trim().to_string())
            .unwrap_or_default())
    }

    /// Chama o `llama-server` com `response_format` (`json_schema` / GBNF) para garantir
    /// saída 100% tipada (`TypedLlmAction`). Se o binário não suportar `json_schema`,
    /// faz fallback gracioso para texto livre e tenta extrair JSON ou encapsular como `reply`.
    pub async fn chat_typed_action(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: u32,
    ) -> Result<TypedLlmAction, LlmError> {
        self.ensure_ready().await?;

        let port = {
            let mut guard = self.inner.lock().await;
            guard.runtime_state = LlmRuntimeState::Generating;
            guard.last_used = Instant::now();
            guard.port
        };

        let url = format!("http://127.0.0.1:{}/v1/chat/completions", port);
        let req = ChatCompletionRequest {
            model: "local-asmonux-assis".to_string(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: system_prompt.to_string(),
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: user_prompt.to_string(),
                },
            ],
            temperature: 0.1,
            max_tokens,
            stream: false,
            response_format: Some(serde_json::json!({
                "type": "json_schema",
                "json_schema": {
                    "name": "asmonux_assis_action",
                    "strict": true,
                    "schema": typed_action_json_schema()
                }
            })),
        };

        let result = self.http.post(&url).json(&req).send().await;

        let mut guard = self.inner.lock().await;
        guard.last_used = Instant::now();
        if guard.power_mode == LlmPowerMode::Off {
            guard.runtime_state = LlmRuntimeState::Off;
        } else {
            guard.runtime_state = LlmRuntimeState::Ready;
        }
        drop(guard);

        match result {
            Ok(resp) if resp.status().is_success() => {
                let body: ChatCompletionResponse =
                    resp.json().await.map_err(|e| LlmError::Http(e.to_string()))?;
                let raw = body
                    .choices
                    .into_iter()
                    .next()
                    .map(|c| c.message.content.trim().to_string())
                    .unwrap_or_default();
                if let Some(parsed) = parse_typed_action(&raw) {
                    return Ok(parsed);
                }
                return Ok(TypedLlmAction::plain_reply(
                    if raw.is_empty() {
                        "Pronto! Como posso ajudar?".to_string()
                    } else {
                        raw
                    },
                    "smile",
                ));
            }
            _ => {
                // Fallback para servidores sem suporte a `response_format`
                let raw = self.chat(system_prompt, user_prompt, max_tokens).await?;
                if let Some(parsed) = parse_typed_action(&raw) {
                    return Ok(parsed);
                }
                Ok(TypedLlmAction::plain_reply(
                    if raw.is_empty() {
                        "Pronto! Como posso ajudar?".to_string()
                    } else {
                        raw
                    },
                    "smile",
                ))
            }
        }
    }
}

pub fn validate_model_file(path: &Path) -> Result<u64, LlmError> {
    if !path.exists() {
        return Err(LlmError::MissingModel(path.display().to_string()));
    }
    let meta = fs::metadata(path).map_err(|e| LlmError::MissingModel(e.to_string()))?;
    let len = meta.len();
    if len > MAX_LLM_MODEL_BYTES {
        return Err(LlmError::ModelExceedsBudget {
            actual_bytes: len,
            max_bytes: MAX_LLM_MODEL_BYTES,
        });
    }
    Ok(len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    #[tokio::test]
    async fn power_switch_off_blocks_auto_start_and_reports_zero_ram() {
        let dir = tempdir().unwrap();
        let mut cfg = AsmonuxAssisConfig::new_with_base_dir(dir.path());
        cfg.llm_power_mode = LlmPowerMode::Off;
        let mgr = LlmLifecycleManager::new(&cfg);

        let st = mgr.status().await;
        assert_eq!(st.power_mode, LlmPowerMode::Off);
        assert_eq!(st.runtime_state, LlmRuntimeState::Off);
        assert_eq!(st.estimated_ram_mb, 0);

        let err = mgr.ensure_ready().await.unwrap_err();
        assert!(matches!(err, LlmError::PoweredOff));
    }

    #[test]
    fn rejects_model_larger_than_2gb() {
        let dir = tempdir().unwrap();
        let big = dir.path().join("huge.gguf");
        let file = fs::File::create(&big).unwrap();
        file.set_len(MAX_LLM_MODEL_BYTES + 1024).unwrap();

        let err = validate_model_file(&big).unwrap_err();
        assert!(matches!(err, LlmError::ModelExceedsBudget { .. }));
    }

    #[test]
    fn accepts_model_within_2gb_budget() {
        let dir = tempdir().unwrap();
        let ok = dir.path().join("small.gguf");
        let mut file = fs::File::create(&ok).unwrap();
        file.write_all(b"GGUF").unwrap();
        let size = validate_model_file(&ok).unwrap();
        assert_eq!(size, 4);
    }
}
