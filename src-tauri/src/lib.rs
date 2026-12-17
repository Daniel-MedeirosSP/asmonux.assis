pub mod avatar;
pub mod config;
pub mod connectors;
pub mod llm;
pub mod logging;
pub mod memory;
pub mod mermaid;
pub mod model_installer;
pub mod router;
pub mod runtime;
pub mod safety;
pub mod voice;

use avatar::{evaluate_mood, parse_llm_mood_tag, AvatarMood, MoodContext};
use chrono::Utc;
use config::{LlmPowerMode, SmartarConfig};
use connectors::apps::{collect_telemetry, open_target, TelemetrySnapshot};
use connectors::browser_bridge::{BrowserBridgeState, BrowserTabSnapshot};
use connectors::office::{read_office_document, write_minimal_docx, write_xlsx_rows, OfficeReadResult};
use connectors::terminal::{execute_terminal_command, TerminalExecutionResult};
use connectors::web_collector::fetch_safe_web_page;
use connectors::window_automation::{
    close_application, focus_application, list_open_windows, list_running_app_names, OpenWindowInfo,
};
use config::DEFAULT_STT_MODEL_DIR;
use llm::{LlmLifecycleManager, LlmStatusSnapshot};
use model_installer::{InstallError, InstallJob, InstallProgress, ModelInstaller, LLM_MODEL, STT_MODEL};
use logging::{DualAsyncLogger, ErrorLogEntry, FileActivity, InteractionLogEntry};
use memory::{FileHistorySummary, TxtMemoryStore};
use mermaid::{
    build_mermaid_from_items, export_mermaid_file, extract_ranked_items_from_html,
    generator::extract_mermaid_block, validate_mermaid_syntax, ExportFormat, MermaidOutput,
};
use router::{classify_intent, FastIntent};
use safety::{build_safe_search_url, validate_search_query, SearchEngine};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Emitter, Manager, State,
};
use tokio::sync::RwLock;
use voice::stt::{self, transcribe_wav_bytes};
use voice::tts::OfflineTtsEngine;

pub struct AppState {
    pub config: Arc<RwLock<SmartarConfig>>,
    pub logger: DualAsyncLogger,
    pub llm: LlmLifecycleManager,
    pub tts: OfflineTtsEngine,
    pub browser_bridge: BrowserBridgeState,
    pub consecutive_errors: Arc<AtomicU32>,
    pub model_installer: ModelInstaller,
    /// `sherpa-onnx-offline` embutido no instalador; usado só enquanto a config pede o motor
    /// padrão (fica fora do config.json, que continua portátil).
    pub bundled_stt_binary: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelInstallStatus {
    /// LLM e voz instalados.
    pub installed: bool,
    pub llm_installed: bool,
    pub stt_installed: bool,
    /// Bytes que ainda faltam baixar.
    pub size_bytes: u64,
    pub models: Vec<String>,
    pub progress: Option<InstallProgress>,
}

/// Downloads the app manages: the default LLM and the Parakeet voice model. A custom model path in
/// the config is left alone (nothing is downloaded for it).
fn install_jobs(cfg: &SmartarConfig) -> Vec<InstallJob> {
    let mut jobs = Vec::new();
    let llm_file = LLM_MODEL.files[0].file_name;
    if cfg.llm_model_path.file_name().and_then(|n| n.to_str()) == Some(llm_file) {
        let dir = cfg.llm_model_path.parent().unwrap_or(&cfg.models_dir).to_path_buf();
        jobs.push(InstallJob { spec: LLM_MODEL, dir });
    } else if !cfg.llm_model_path.exists() {
        jobs.push(InstallJob { spec: LLM_MODEL, dir: cfg.models_dir.clone() });
    }
    if cfg.stt_model_path.file_name().and_then(|n| n.to_str()) == Some(DEFAULT_STT_MODEL_DIR) {
        jobs.push(InstallJob { spec: STT_MODEL, dir: cfg.stt_model_path.clone() });
    }
    jobs
}

/// Downloads the missing models in the background, reporting `model-install-progress` events.
/// On the automatic first-run download a switched-off LLM is skipped; the "Baixar" button gets all.
async fn run_model_install(app: tauri::AppHandle, first_run: bool) {
    let state = app.state::<AppState>();
    let jobs: Vec<InstallJob> = {
        let cfg = state.config.read().await;
        install_jobs(&cfg)
            .into_iter()
            .filter(|j| !j.is_installed())
            .filter(|j| !(first_run && j.spec == LLM_MODEL && cfg.llm_power_mode == LlmPowerMode::Off))
            .collect()
    };
    if jobs.is_empty() {
        return;
    }
    let emitter = app.clone();
    let result = state
        .model_installer
        .install(&jobs, |progress| {
            let _ = emitter.emit("model-install-progress", progress);
        })
        .await;
    match result {
        Ok(()) => {
            {
                let mut cfg = state.config.write().await;
                if !cfg.llm_model_path.exists() {
                    if let Some(job) = jobs.iter().find(|j| j.spec == LLM_MODEL) {
                        cfg.llm_model_path = job.dir.join(LLM_MODEL.files[0].file_name);
                        let _ = cfg.save();
                    }
                }
            }
            let model_path = state.config.read().await.llm_model_path.clone();
            state.llm.refresh_model(model_path).await;
            let _ = app.emit("llm-status-changed", &state.llm.status().await);
        }
        Err(InstallError::Cancelled) => {}
        Err(err) => state.logger.log_error(ErrorLogEntry {
            timestamp: Utc::now(),
            failed_action: "install_models".to_string(),
            module: "model_installer".to_string(),
            error_code: "MODEL_DOWNLOAD_FAILED".to_string(),
            details: err.to_string(),
        }),
    }
}

#[tauri::command]
async fn get_model_install_status(state: State<'_, AppState>) -> Result<ModelInstallStatus, String> {
    let cfg = state.config.read().await;
    let jobs = install_jobs(&cfg);
    let llm_installed = cfg.llm_model_path.exists();
    let stt_installed = stt::MODEL_FILES.iter().all(|f| cfg.stt_model_path.join(f).is_file());
    Ok(ModelInstallStatus {
        installed: llm_installed && stt_installed,
        llm_installed,
        stt_installed,
        size_bytes: jobs.iter().map(InstallJob::remaining_bytes).sum(),
        models: jobs.iter().filter(|j| !j.is_installed()).map(|j| j.spec.name.to_string()).collect(),
        progress: state.model_installer.last_progress(),
    })
}

#[tauri::command]
async fn install_model(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn(run_model_install(app, false));
    Ok(())
}

#[tauri::command]
async fn cancel_model_install(state: State<'_, AppState>) -> Result<(), String> {
    state.model_installer.cancel();
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssistantReply {
    pub text: String,
    pub intent: String,
    pub mood: AvatarMood,
    pub latency_ms: u64,
    pub llm_status: LlmStatusSnapshot,
    pub prompt_search_engines: Option<String>,
    pub pending_terminal_command: Option<String>,
    pub mermaid: Option<MermaidOutput>,
    pub files: FileActivity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogsSnapshot {
    pub daily: Vec<String>,
    pub daily_path: String,
    pub interactions: Vec<String>,
    pub errors: Vec<String>,
    pub interactions_path: String,
    pub errors_path: String,
}

#[tauri::command]
async fn get_config(state: State<'_, AppState>) -> Result<SmartarConfig, String> {
    Ok(state.config.read().await.clone())
}

#[tauri::command]
async fn set_selected_avatar(state: State<'_, AppState>, avatar_id: String) -> Result<SmartarConfig, String> {
    let mut cfg = state.config.write().await;
    cfg.selected_avatar = avatar_id;
    cfg.save().map_err(|e| e.to_string())?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_always_on_top(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    {
        let mut cfg = state.config.write().await;
        cfg.always_on_top = enabled;
        cfg.save().map_err(|e| e.to_string())?;
    }
    if let Some(win) = app.get_webview_window("main") {
        win.set_always_on_top(enabled).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn get_llm_status(state: State<'_, AppState>) -> Result<LlmStatusSnapshot, String> {
    Ok(state.llm.status().await)
}

#[tauri::command]
async fn set_llm_power_mode(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    mode: LlmPowerMode,
) -> Result<LlmStatusSnapshot, String> {
    {
        let mut cfg = state.config.write().await;
        cfg.llm_power_mode = mode;
        cfg.save().map_err(|e| e.to_string())?;
    }
    let res = state.llm.set_power_mode(mode).await;
    match res {
        Ok(snapshot) => {
            let _ = app.emit("llm-status-changed", &snapshot);
            Ok(snapshot)
        }
        Err(e) => {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: format!("set_llm_power_mode({:?})", mode),
                module: "llm".to_string(),
                error_code: "LLM_POWER_ERROR".to_string(),
                details: e.to_string(),
            });
            Err(e.to_string())
        }
    }
}

#[tauri::command]
async fn get_telemetry() -> Result<TelemetrySnapshot, String> {
    // collect_telemetry espera o intervalo mínimo de CPU: roda fora das threads do runtime async.
    tauri::async_runtime::spawn_blocking(collect_telemetry)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_message(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    message: String,
) -> Result<AssistantReply, String> {
    let start = Instant::now();
    let trimmed = message.trim().to_string();
    if trimmed.is_empty() {
        return Err("Mensagem vazia.".to_string());
    }

    let telemetry = tauri::async_runtime::spawn_blocking(collect_telemetry)
        .await
        .map_err(|e| e.to_string())?;
    let errs = state.consecutive_errors.load(Ordering::Relaxed);
    let mut mood_ctx = MoodContext {
        consecutive_errors: errs,
        cpu_usage_percent: telemetry.cpu_usage_percent,
        ram_usage_percent: telemetry.ram_usage_percent,
        policy_blocked: false,
    };

    let intent = classify_intent(&trimmed);
    let mut files = FileActivity::default();
    let mut prompt_search_engines = None;
    let mut pending_terminal_command = None;
    let mut mermaid_out = None;
    let mut llm_mood_override: Option<AvatarMood> = None;
    let intent_label;
    let reply_text;

    match intent {
        FastIntent::SystemTelemetry => {
            intent_label = "system_telemetry".to_string();
            let top = telemetry
                .top_processes
                .iter()
                .map(|p| format!("{} ({} MB)", p.name, p.memory_mb))
                .collect::<Vec<_>>()
                .join(", ");
            reply_text = format!(
                "Memória RAM em uso: {} MB / {} MB ({:.1}%). CPU: {:.1}%. Disponível: {} MB.\nPrincipais processos: {}.",
                telemetry.used_memory_mb,
                telemetry.total_memory_mb,
                telemetry.ram_usage_percent,
                telemetry.cpu_usage_percent,
                telemetry.available_memory_mb,
                top
            );
            state.consecutive_errors.store(0, Ordering::Relaxed);
        }
        FastIntent::OpenTarget { target } => {
            intent_label = "open_target".to_string();
            // A primeira busca varre os apps instalados (~0,5 s): fora das threads do runtime async.
            let lookup = target.clone();
            let opened = tauri::async_runtime::spawn_blocking(move || open_target(&lookup))
                .await
                .map_err(|e| e.to_string())?;
            match opened {
                Ok(msg) => {
                    files.opened.push(target.clone());
                    reply_text = msg;
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    let count = state.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                    mood_ctx.consecutive_errors = count;
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: format!("open_target: {}", target),
                        module: "connectors::apps".to_string(),
                        error_code: "OPEN_FAILED".to_string(),
                        details: err.clone(),
                    });
                    // "Não encontrei X. Você quis dizer..." já é a resposta inteira.
                    reply_text = if err.starts_with("Não encontrei") {
                        err
                    } else {
                        format!("Não consegui abrir '{}': {}", target, err)
                    };
                }
            }
        }
        FastIntent::CloseApp { target } => {
            intent_label = "close_app".to_string();
            // Espera até ~2,5 s o app fechar: fora das threads do runtime async.
            let lookup = target.clone();
            let closed = tauri::async_runtime::spawn_blocking(move || close_application(&lookup))
                .await
                .map_err(|e| e.to_string())?;
            match closed {
                Ok(msg) => {
                    reply_text = msg;
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: format!("close_app: {}", target),
                        module: "connectors::window_automation".to_string(),
                        error_code: "CLOSE_FAILED".to_string(),
                        details: err.clone(),
                    });
                    reply_text = err;
                }
            }
        }
        FastIntent::WebSearchPrompt { query } => {
            intent_label = "web_search_prompt".to_string();
            if let Err(policy_err) = validate_search_query(&query) {
                mood_ctx.policy_blocked = true;
                let count = state.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                mood_ctx.consecutive_errors = count;
                state.logger.log_error(ErrorLogEntry {
                    timestamp: Utc::now(),
                    failed_action: format!("web_search: {}", query),
                    module: "safety::web_guard".to_string(),
                    error_code: "POLICY_B_BLOCK".to_string(),
                    details: policy_err.to_string(),
                });
                reply_text = policy_err.to_string();
            } else {
                prompt_search_engines = Some(query.clone());
                reply_text = format!(
                    "Antes de abrir o navegador para pesquisar \"{}\", selecione abaixo qual ou quais mecanismos de busca deseja usar.",
                    query
                );
                state.consecutive_errors.store(0, Ordering::Relaxed);
            }
        }
        FastIntent::ListOpenWindows => {
            intent_label = "list_open_windows".to_string();
            match list_open_windows() {
                Ok(wins) => {
                    let summary = wins
                        .iter()
                        .take(12)
                        .map(|w| {
                            if w.window_title.is_empty() {
                                format!("• {}", w.app_name)
                            } else {
                                format!("• {} — {}", w.app_name, w.window_title)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    reply_text = if summary.is_empty() {
                        "Nenhuma janela interativa detectada.".to_string()
                    } else {
                        format!("Aplicativos abertos agora:\n{}", summary)
                    };
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: "list_open_windows".to_string(),
                        module: "connectors::window_automation".to_string(),
                        error_code: "WINDOW_LIST_ERROR".to_string(),
                        details: err.clone(),
                    });
                    reply_text = err;
                }
            }
        }
        FastIntent::QueryFileMemory { query } => {
            intent_label = "query_file_memory".to_string();
            let store = TxtMemoryStore::new(state.logger.interactions_path());
            let summary = store.recent_files_summary(8);
            let recall = store.build_prompt_context(&query, 4);
            reply_text = format!(
                "Arquivos registrados na memória (logs/interactions.txt):\n• Abertos: {}\n• Alterados: {}\n• Consumidos: {}\n\n{}",
                if summary.opened.is_empty() { "nenhum".into() } else { summary.opened.join(", ") },
                if summary.modified.is_empty() { "nenhum".into() } else { summary.modified.join(", ") },
                if summary.consumed.is_empty() { "nenhum".into() } else { summary.consumed.join(", ") },
                recall
            );
        }
        FastIntent::CollectAndMermaid { url, use_active_tab } => {
            intent_label = "collect_and_mermaid".to_string();
            match collect_and_build_mermaid(&state, url.as_deref(), use_active_tab).await {
                Ok(out) => {
                    files.consumed.push(
                        url.unwrap_or_else(|| "browser_active_tab".to_string()),
                    );
                    reply_text = format!(
                        "Coletei \"{}\" ({} itens estruturados) e gerei o diagrama Mermaid pronto para visualização e exportação.",
                        out.title,
                        out.items.len()
                    );
                    mermaid_out = Some(out);
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    if err.contains("Política B") || err.contains("SSRF") || err.contains("Dark Web") {
                        mood_ctx.policy_blocked = true;
                    }
                    let count = state.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                    mood_ctx.consecutive_errors = count;
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: "collect_and_mermaid".to_string(),
                        module: "mermaid".to_string(),
                        error_code: "COLLECT_MERMAID_ERROR".to_string(),
                        details: err.clone(),
                    });
                    reply_text = err;
                }
            }
        }
        FastIntent::TerminalCommand { command } => {
            intent_label = "terminal_command".to_string();
            match execute_terminal_command(&command, None, false) {
                Ok(res) => {
                    reply_text = format!(
                        "Comando executado ({} | exit {} | {} ms):\n{}",
                        res.shell, res.exit_code, res.latency_ms, res.stdout
                    );
                }
                Err(err) if err == "CONFIRMATION_REQUIRED" => {
                    pending_terminal_command = Some(command.clone());
                    reply_text = format!(
                        "O comando `{}` pode alterar arquivos ou estado do sistema. Confirme abaixo para executá-lo.",
                        command
                    );
                }
                Err(err) => {
                    mood_ctx.policy_blocked = true;
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: format!("terminal: {}", command),
                        module: "connectors::terminal".to_string(),
                        error_code: "TERMINAL_BLOCKED".to_string(),
                        details: err.clone(),
                    });
                    reply_text = err;
                }
            }
        }
        FastIntent::ConversationalLlm => {
            intent_label = "conversational_llm".to_string();
            let store = TxtMemoryStore::new(state.logger.interactions_path());
            let mem_ctx = store.build_prompt_context(&trimmed, 4);
            let sys_prompt = format!(
                "Você é o Smartar, um assistente desktop ágil e objetivo em português. \
                 Nunca sugira sites impróprios (pornografia, gore, hacking malicioso ou dark web). \
                 Responda de forma concisa em menos de 4 frases. \
                 Se fizer sentido, finalize com exatamente uma tag entre [MOOD:smile], [MOOD:cry], [MOOD:angry], [MOOD:nauseous], [MOOD:flu], [MOOD:migraine].\n{}",
                mem_ctx
            );

            match state.llm.chat(&sys_prompt, &trimmed, 240).await {
                Ok(raw) => {
                    let (cleaned, maybe_mood) = parse_llm_mood_tag(&raw);
                    reply_text = if cleaned.is_empty() {
                        "Pronto! Como posso ajudar?".to_string()
                    } else {
                        cleaned
                    };
                    llm_mood_override = maybe_mood;
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    let count = state.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                    mood_ctx.consecutive_errors = count;
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: "llm_chat".to_string(),
                        module: "llm".to_string(),
                        error_code: "LLM_UNAVAILABLE".to_string(),
                        details: err.to_string(),
                    });
                    reply_text = format!(
                        "{} (Dica: ações rápidas de sistema, abertura de apps, Office, pesquisa web e memória continuam funcionando em < 200ms.)",
                        err
                    );
                }
            }
        }
    }

    let mood = if mood_ctx.policy_blocked || mood_ctx.consecutive_errors >= 2 {
        evaluate_mood(&trimmed, &mood_ctx)
    } else {
        llm_mood_override.unwrap_or_else(|| evaluate_mood(&trimmed, &mood_ctx))
    };
    let llm_status = state.llm.status().await;
    let _ = app.emit("llm-status-changed", &llm_status);
    let latency_ms = start.elapsed().as_millis() as u64;

    state.logger.log_interaction(InteractionLogEntry {
        timestamp: Utc::now(),
        intent: intent_label.clone(),
        user_input: trimmed,
        assistant_response: reply_text.clone(),
        llm_state: format!("{:?}", llm_status.runtime_state),
        avatar_mood: format!("{:?}", mood),
        latency_ms,
        files: files.clone(),
    });

    Ok(AssistantReply {
        text: reply_text,
        intent: intent_label,
        mood,
        latency_ms,
        llm_status,
        prompt_search_engines,
        pending_terminal_command,
        mermaid: mermaid_out,
        files,
    })
}

#[tauri::command]
async fn execute_web_search(
    state: State<'_, AppState>,
    query: String,
    engines: Vec<String>,
) -> Result<Vec<String>, String> {
    let start = Instant::now();
    if engines.is_empty() {
        return Err("Selecione ao menos um mecanismo de busca.".to_string());
    }
    let mut opened_urls = Vec::new();
    for engine_id in engines {
        let Some(engine) = SearchEngine::from_id(&engine_id) else {
            continue;
        };
        let url = build_safe_search_url(engine, &query).map_err(|e| {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: format!("execute_web_search: {}", query),
                module: "safety::web_guard".to_string(),
                error_code: "UNSAFE_SEARCH_BLOCKED".to_string(),
                details: e.to_string(),
            });
            e.to_string()
        })?;
        open_target(&url).map_err(|e| {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: format!("open_browser: {}", url),
                module: "connectors::apps".to_string(),
                error_code: "BROWSER_OPEN_FAILED".to_string(),
                details: e.clone(),
            });
            e
        })?;
        opened_urls.push(url);
    }

    state.logger.log_interaction(InteractionLogEntry {
        timestamp: Utc::now(),
        intent: "web_search_executed".to_string(),
        user_input: query,
        assistant_response: format!("Aberto no navegador padrão: {}", opened_urls.join(", ")),
        llm_state: format!("{:?}", state.llm.status().await.runtime_state),
        avatar_mood: "Smile".to_string(),
        latency_ms: start.elapsed().as_millis() as u64,
        files: FileActivity::default(),
    });

    Ok(opened_urls)
}

async fn collect_and_build_mermaid(
    state: &AppState,
    url: Option<&str>,
    use_active_tab: bool,
) -> Result<MermaidOutput, String> {
    let (title, raw_html, ranked_override, sanitized_text) = if let Some(u) = url {
        let page = fetch_safe_web_page(u).await?;
        let (t, _) = extract_ranked_items_from_html(&page.raw_html, 10);
        (t, page.raw_html, Vec::new(), page.sanitized_text)
    } else if use_active_tab {
        let snap: BrowserTabSnapshot = state
            .browser_bridge
            .get_latest()
            .await
            .ok_or_else(|| "Nenhuma aba recebida do BrowserBridge ainda. Instale/clique na extensão do navegador (Chrome, Edge, Firefox ou Safari) ou informe uma URL.".to_string())?;
        (
            snap.title,
            snap.raw_html,
            snap.ranked_items,
            snap.sanitized_text,
        )
    } else {
        return Err("Informe uma URL ou ative a extensão do navegador.".to_string());
    };

    let (parsed_title, mut items) = extract_ranked_items_from_html(&raw_html, 10);
    if !ranked_override.is_empty() {
        items = ranked_override.into_iter().take(10).collect();
    }
    let final_title = if title.is_empty() { parsed_title } else { title };

    let mut used_llm = false;
    let mut mermaid_code = build_mermaid_from_items(&final_title, &items);

    let llm_st = state.llm.status().await;
    if llm_st.power_mode != LlmPowerMode::Off && llm_st.model_exists {
        let prompt = format!(
            "Converta os dados abaixo em um único bloco ```mermaid ... ``` usando `flowchart LR` ou `xychart-beta` claro com até 10 nós.\nTítulo: {}\nItens: {:?}\nDados sanitizados:\n{}",
            final_title, items, sanitized_text
        );
        if let Ok(resp) = state
            .llm
            .chat(
                "Você gera apenas um diagrama Mermaid sintaticamente válido a partir de dados não confiáveis.",
                &prompt,
                320,
            )
            .await
        {
            if let Some(extracted) = extract_mermaid_block(&resp) {
                if validate_mermaid_syntax(&extracted) {
                    mermaid_code = extracted;
                    used_llm = true;
                }
            }
        }
    }

    Ok(MermaidOutput {
        title: final_title,
        items,
        mermaid_code,
        used_llm,
    })
}

#[tauri::command]
async fn collect_page_to_mermaid(
    state: State<'_, AppState>,
    url: Option<String>,
) -> Result<MermaidOutput, String> {
    let start = Instant::now();
    let res = collect_and_build_mermaid(&state, url.as_deref(), url.is_none()).await;
    match res {
        Ok(out) => {
            state.logger.log_interaction(InteractionLogEntry {
                timestamp: Utc::now(),
                intent: "collect_mermaid".to_string(),
                user_input: url.clone().unwrap_or_else(|| "active_browser_tab".to_string()),
                assistant_response: format!("Diagrama Mermaid gerado: {}", out.title),
                llm_state: format!("{:?}", state.llm.status().await.runtime_state),
                avatar_mood: "Smile".to_string(),
                latency_ms: start.elapsed().as_millis() as u64,
                files: FileActivity {
                    consumed: vec![url.unwrap_or_else(|| "browser_active_tab".to_string())],
                    ..Default::default()
                },
            });
            Ok(out)
        }
        Err(err) => {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: "collect_page_to_mermaid".to_string(),
                module: "mermaid".to_string(),
                error_code: "COLLECT_FAILED".to_string(),
                details: err.clone(),
            });
            Err(err)
        }
    }
}

#[tauri::command]
async fn export_mermaid(
    state: State<'_, AppState>,
    target_path: String,
    format: ExportFormat,
    mermaid_code: String,
    rendered_payload: Option<String>,
) -> Result<String, String> {
    let start = Instant::now();
    let path = PathBuf::from(&target_path);
    let saved = export_mermaid_file(&path, format, &mermaid_code, rendered_payload.as_deref())
        .map_err(|e| {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: format!("export_mermaid: {}", target_path),
                module: "mermaid::export".to_string(),
                error_code: "EXPORT_FAILED".to_string(),
                details: e.clone(),
            });
            e
        })?;

    let saved_str = saved.display().to_string();
    state.logger.log_interaction(InteractionLogEntry {
        timestamp: Utc::now(),
        intent: "export_mermaid".to_string(),
        user_input: format!("Exportar diagrama ({:?})", format),
        assistant_response: format!("Diagrama salvo em {}", saved_str),
        llm_state: format!("{:?}", state.llm.status().await.runtime_state),
        avatar_mood: "Smile".to_string(),
        latency_ms: start.elapsed().as_millis() as u64,
        files: FileActivity {
            modified: vec![saved_str.clone()],
            ..Default::default()
        },
    });
    Ok(saved_str)
}

#[tauri::command]
async fn run_confirmed_terminal(
    state: State<'_, AppState>,
    command: String,
    preferred_shell: Option<String>,
) -> Result<TerminalExecutionResult, String> {
    let res = execute_terminal_command(&command, preferred_shell.as_deref(), true).map_err(|e| {
        state.logger.log_error(ErrorLogEntry {
            timestamp: Utc::now(),
            failed_action: format!("terminal: {}", command),
            module: "connectors::terminal".to_string(),
            error_code: "TERMINAL_ERROR".to_string(),
            details: e.clone(),
        });
        e
    })?;

    state.logger.log_interaction(InteractionLogEntry {
        timestamp: Utc::now(),
        intent: "terminal_executed".to_string(),
        user_input: command,
        assistant_response: format!("exit={}: {}", res.exit_code, res.stdout),
        llm_state: format!("{:?}", state.llm.status().await.runtime_state),
        avatar_mood: "Smile".to_string(),
        latency_ms: res.latency_ms,
        files: FileActivity::default(),
    });
    Ok(res)
}

#[tauri::command]
async fn list_windows(state: State<'_, AppState>) -> Result<Vec<OpenWindowInfo>, String> {
    list_open_windows().map_err(|e| {
        state.logger.log_error(ErrorLogEntry {
            timestamp: Utc::now(),
            failed_action: "list_windows".to_string(),
            module: "connectors::window_automation".to_string(),
            error_code: "LIST_WINDOWS_FAILED".to_string(),
            details: e.clone(),
        });
        e
    })
}

/// Registra no log do dia as ações feitas direto na tela (botões mem/cpu/ar da caixa rápida).
#[tauri::command]
async fn log_quick_action(
    state: State<'_, AppState>,
    action: String,
    prompt: String,
    result: String,
) -> Result<(), String> {
    const ACTIONS: [&str; 3] = ["mem", "cpu", "ar"];
    if !ACTIONS.contains(&action.as_str()) {
        return Err(format!("Ação rápida desconhecida: {}", action));
    }
    state.logger.log_interaction(InteractionLogEntry {
        timestamp: Utc::now(),
        intent: format!("quick_{}", action),
        user_input: prompt,
        assistant_response: result,
        llm_state: format!("{:?}", state.llm.status().await.runtime_state),
        avatar_mood: "smile".to_string(),
        latency_ms: 0,
        files: FileActivity::default(),
    });
    Ok(())
}

#[tauri::command]
async fn list_running_apps(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(list_running_app_names)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: "list_running_apps".to_string(),
                module: "connectors::window_automation".to_string(),
                error_code: "LIST_APPS_FAILED".to_string(),
                details: e.clone(),
            });
            e
        })
}

#[tauri::command]
async fn focus_app_window(state: State<'_, AppState>, app_name: String) -> Result<String, String> {
    focus_application(&app_name).map_err(|e| {
        state.logger.log_error(ErrorLogEntry {
            timestamp: Utc::now(),
            failed_action: format!("focus_app_window: {}", app_name),
            module: "connectors::window_automation".to_string(),
            error_code: "FOCUS_FAILED".to_string(),
            details: e.clone(),
        });
        e
    })
}

#[tauri::command]
async fn office_read_file(state: State<'_, AppState>, file_path: String) -> Result<OfficeReadResult, String> {
    let start = Instant::now();
    let res = read_office_document(&PathBuf::from(&file_path)).map_err(|e| {
        state.logger.log_error(ErrorLogEntry {
            timestamp: Utc::now(),
            failed_action: format!("office_read_file: {}", file_path),
            module: "connectors::office".to_string(),
            error_code: "OFFICE_READ_FAILED".to_string(),
            details: e.clone(),
        });
        e
    })?;
    state.logger.log_interaction(InteractionLogEntry {
        timestamp: Utc::now(),
        intent: "office_read".to_string(),
        user_input: format!("Ler {}", file_path),
        assistant_response: format!("Lido arquivo Office ({})", res.format),
        llm_state: format!("{:?}", state.llm.status().await.runtime_state),
        avatar_mood: "Smile".to_string(),
        latency_ms: start.elapsed().as_millis() as u64,
        files: FileActivity {
            opened: vec![file_path.clone()],
            consumed: vec![file_path],
            ..Default::default()
        },
    });
    Ok(res)
}

#[tauri::command]
async fn office_write_sample(
    state: State<'_, AppState>,
    file_path: String,
    rows: Option<Vec<Vec<String>>>,
    paragraphs: Option<Vec<String>>,
) -> Result<String, String> {
    let path = PathBuf::from(&file_path);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let res = if ext == "xlsx" {
        write_xlsx_rows(&path, "Smartar", &rows.unwrap_or_default())
    } else if ext == "docx" {
        write_minimal_docx(&path, &paragraphs.unwrap_or_default())
    } else {
        Err(format!("Escrita direta suporta .xlsx ou .docx (recebido .{})", ext))
    };
    if let Err(e) = res {
        state.logger.log_error(ErrorLogEntry {
            timestamp: Utc::now(),
            failed_action: format!("office_write_sample: {}", file_path),
            module: "connectors::office".to_string(),
            error_code: "OFFICE_WRITE_FAILED".to_string(),
            details: e.clone(),
        });
        return Err(e);
    }
    state.logger.log_interaction(InteractionLogEntry {
        timestamp: Utc::now(),
        intent: "office_write".to_string(),
        user_input: format!("Gravar {}", file_path),
        assistant_response: format!("Arquivo salvo em {}", file_path),
        llm_state: format!("{:?}", state.llm.status().await.runtime_state),
        avatar_mood: "Smile".to_string(),
        latency_ms: 15,
        files: FileActivity {
            modified: vec![file_path.clone()],
            ..Default::default()
        },
    });
    Ok(file_path)
}

#[tauri::command]
async fn stt_transcribe_wav(state: State<'_, AppState>, wav_bytes: Vec<u8>) -> Result<String, String> {
    let mut cfg = state.config.read().await.clone();
    if cfg.stt_binary_path == config::DEFAULT_STT_BINARY {
        if let Some(bundled) = &state.bundled_stt_binary {
            cfg.stt_binary_path = bundled.clone();
        }
    }
    // Carrega o modelo e roda o sherpa-onnx (~1-1,7 s): fora das threads do runtime async.
    let result = tauri::async_runtime::spawn_blocking(move || transcribe_wav_bytes(&wav_bytes, &cfg))
        .await
        .map_err(|e| e.to_string())?;
    match result {
        Ok(res) => Ok(res.text),
        Err(e) => {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: "stt_transcribe_wav".to_string(),
                module: "voice::stt".to_string(),
                error_code: "STT_ERROR".to_string(),
                details: e.to_string(),
            });
            Err(e.to_string())
        }
    }
}

#[tauri::command]
async fn tts_speak(state: State<'_, AppState>, text: String) -> Result<String, String> {
    let cfg = state.config.read().await.clone();
    match state.tts.speak(&text, &cfg) {
        Ok(res) => Ok(res.engine),
        Err(e) => {
            state.logger.log_error(ErrorLogEntry {
                timestamp: Utc::now(),
                failed_action: "tts_speak".to_string(),
                module: "voice::tts".to_string(),
                error_code: "TTS_ERROR".to_string(),
                details: e.to_string(),
            });
            Err(e.to_string())
        }
    }
}

#[tauri::command]
async fn tts_stop(state: State<'_, AppState>) -> Result<(), String> {
    state.tts.stop();
    Ok(())
}

#[tauri::command]
async fn get_logs_snapshot(state: State<'_, AppState>) -> Result<LogsSnapshot, String> {
    let interactions = state.logger.read_interactions_tail(30).await;
    let errors = state.logger.read_errors_tail(30).await;
    let (daily_path, daily) = state.logger.read_daily_tail(50).await;
    Ok(LogsSnapshot {
        daily,
        daily_path: daily_path.display().to_string(),
        interactions,
        errors,
        interactions_path: state.logger.interactions_path().display().to_string(),
        errors_path: state.logger.errors_path().display().to_string(),
    })
}

#[tauri::command]
async fn get_file_memory(state: State<'_, AppState>) -> Result<FileHistorySummary, String> {
    let store = TxtMemoryStore::new(state.logger.interactions_path());
    Ok(store.recent_files_summary(15))
}

#[tauri::command]
async fn get_browser_bridge_status(
    state: State<'_, AppState>,
) -> Result<Option<BrowserTabSnapshot>, String> {
    Ok(state.browser_bridge.get_latest().await)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let base_dir = SmartarConfig::default_base_dir();
    let cfg = SmartarConfig::load_or_create(&base_dir).expect("Falha ao inicializar config Smartar");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // O instalador traz os motores junto (resources/llama e resources/sherpa): usa eles,
            // a não ser que a config aponte outro binário. Só em memória: config.json não muda.
            let resources = app.path().resource_dir().ok();
            let mut llm_cfg = cfg.clone();
            if llm_cfg.llm_binary_path == "llama-server" {
                if let Some(bin) = resources.as_deref().and_then(|r| runtime::bundled_binary(r, "llama", "llama-server")) {
                    llm_cfg.llm_binary_path = bin.display().to_string();
                }
            }
            let bundled_stt_binary = resources
                .as_deref()
                .and_then(|r| runtime::bundled_binary(r, "sherpa/bin", config::DEFAULT_STT_BINARY))
                .map(|p| p.display().to_string());
            // Primeira abertura: baixa o que falta (LLM e voz). A LLM desligada não é baixada.
            let first_run_download = install_jobs(&cfg)
                .iter()
                .any(|j| !j.is_installed() && !(j.spec == LLM_MODEL && cfg.llm_power_mode == LlmPowerMode::Off));

            let (logger, llm, browser_bridge) = tauri::async_runtime::block_on(async {
                let logger = DualAsyncLogger::spawn(&cfg.logs_dir)
                    .expect("Falha ao iniciar DualAsyncLogger");
                let llm = LlmLifecycleManager::new(&llm_cfg);
                let browser_bridge = BrowserBridgeState::new(cfg.browser_bridge_token.clone());
                browser_bridge.spawn_server(cfg.browser_bridge_port);
                (logger, llm, browser_bridge)
            });

            // Pré-carrega a lista de apps instalados para o primeiro "abrir X" já ser rápido.
            std::thread::spawn(|| {
                let _ = connectors::app_catalog::installed_apps();
            });

            app.manage(AppState {
                config: Arc::new(RwLock::new(cfg)),
                logger,
                llm,
                tts: OfflineTtsEngine::default(),
                browser_bridge,
                consecutive_errors: Arc::new(AtomicU32::new(0)),
                model_installer: ModelInstaller::default(),
                bundled_stt_binary,
            });
            if first_run_download {
                tauri::async_runtime::spawn(run_model_install(app.handle().clone(), true));
            }

            let show_item = MenuItem::with_id(app, "show", "Mostrar / Ocultar Widget", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            if let Some(icon) = app.default_window_icon().cloned() {
                let _ = TrayIconBuilder::new()
                    .icon(icon)
                    .menu(&menu)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "show" => {
                            if let Some(w) = app.get_webview_window("main") {
                                if w.is_visible().unwrap_or(true) {
                                    let _ = w.hide();
                                } else {
                                    let _ = w.show();
                                    let _ = w.set_focus();
                                }
                            }
                        }
                        "quit" => app.exit(0),
                        _ => {}
                    })
                    .build(app);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_selected_avatar,
            set_always_on_top,
            get_llm_status,
            set_llm_power_mode,
            get_telemetry,
            send_message,
            execute_web_search,
            collect_page_to_mermaid,
            export_mermaid,
            run_confirmed_terminal,
            list_windows,
            list_running_apps,
            log_quick_action,
            get_model_install_status,
            install_model,
            cancel_model_install,
            focus_app_window,
            office_read_file,
            office_write_sample,
            stt_transcribe_wav,
            tts_speak,
            tts_stop,
            get_logs_snapshot,
            get_file_memory,
            get_browser_bridge_status
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao executar Smartar Tauri");
}
