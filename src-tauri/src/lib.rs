pub mod avatar;
pub mod config;
pub mod connectors;
pub mod i18n;
pub mod llm;
pub mod logging;
pub mod math_eval;
pub mod memory;
pub mod mermaid;
pub mod model_installer;
pub mod router;
pub mod runtime;
pub mod safety;
pub mod voice;

use avatar::{evaluate_mood, parse_llm_mood_tag, AvatarMood, MoodContext};
use chrono::Utc;
use config::{
    detect_hardware_profile, AsmonuxAssisConfig, HardwareProfileSnapshot, LlmPowerMode,
    PerformanceProfile, WeatherLocationMode,
};
use connectors::app_catalog::{installed_apps, open_bare_app_query, open_default_browser, InstalledApp};
use connectors::apps::{collect_telemetry, open_target, open_url_in_browser, TelemetrySnapshot};
use connectors::asmonux::{
    build_linux_asmonux_knowledge_context, execute_asmonux_action, inspect_asmonux_ecosystem,
    AsmonuxEcosystemSnapshot,
};
use connectors::system_detector::{
    build_dynamic_os_prompt_context, detect_os_and_apps as detect_system_profile,
    format_environment_report, SystemEnvironmentProfile,
};
use connectors::browser_bridge::{BrowserBridgeState, BrowserTabSnapshot};
use connectors::calendar::{
    add_calendar_event, execute_calendar_action, list_calendar_events, open_system_calendar,
    CalendarEvent,
};
use connectors::notifications::{send_os_notification, OsNotificationRequest};
use connectors::office::{
    create_document_file, read_office_document, write_minimal_docx, write_xlsx_rows,
    CreatedDocumentInfo, CreateDocumentSpec, DocumentFormat, OfficeReadResult,
};
use connectors::terminal::{execute_terminal_command, TerminalExecutionResult};
use connectors::weather::{self, WeatherSnapshot};
use connectors::timers::{
    classify_ringing_control, default_alarm_label, format_current_datetime,
    format_duration_localized, secs_until_clock_time, ActiveTimerSnapshot, TimerAction,
    TimerFiredEvent, TimerManager,
};
use i18n::{detect_system_locale, AppLocale, SystemLocaleInfo};
use connectors::web_collector::fetch_safe_web_page;
use connectors::window_automation::{
    close_application, focus_application, list_open_windows, list_running_app_names, OpenWindowInfo,
};
use config::DEFAULT_STT_MODEL_DIR;
use llm::typed_action::build_typed_router_system_prompt;
use llm::{LlmLifecycleManager, LlmStatusSnapshot};
use model_installer::{InstallError, InstallJob, InstallProgress, ModelInstaller, LLM_MODEL, STT_MODEL};
use logging::{DualAsyncLogger, ErrorLogEntry, FileActivity, InteractionLogEntry};
use memory::{FileHistorySummary, TxtMemoryStore};
use mermaid::{
    build_mermaid_from_items, export_mermaid_file, extract_ranked_items_from_html,
    generator::extract_mermaid_block, validate_mermaid_syntax, ExportFormat, MermaidOutput,
};
use router::{classify_intent, FastIntent};
use safety::{build_safe_search_url, validate_search_query, validate_url, SearchEngine};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};
#[cfg(desktop)]
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    WindowEvent,
};
use tokio::sync::RwLock;
use voice::stt::{self, transcribe_wav_bytes};
use voice::tts::OfflineTtsEngine;

pub struct AppState {
    pub config: Arc<RwLock<AsmonuxAssisConfig>>,
    pub logger: DualAsyncLogger,
    pub llm: LlmLifecycleManager,
    pub tts: OfflineTtsEngine,
    pub browser_bridge: BrowserBridgeState,
    pub consecutive_errors: Arc<AtomicU32>,
    pub model_installer: ModelInstaller,
    /// `sherpa-onnx-offline` embutido no instalador; usado só enquanto a config pede o motor
    /// padrão (fica fora do config.json, que continua portátil).
    pub bundled_stt_binary: Option<String>,
    pub timers: TimerManager,
    pub raising_flag: Arc<AtomicBool>,
    pub system_locale: SystemLocaleInfo,
    pub telemetry_cache: Arc<tokio::sync::Mutex<Option<(Instant, TelemetrySnapshot)>>>,
    /// Clima atual, guardado por alguns minutos para não gastar a cota da WeatherAPI a cada clique.
    pub weather_cache: Arc<tokio::sync::Mutex<Option<(Instant, WeatherSnapshot)>>>,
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
fn install_jobs(cfg: &AsmonuxAssisConfig) -> Vec<InstallJob> {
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
            std::thread::spawn(|| {
                let _ = send_os_notification(&OsNotificationRequest::info(
                    "Asmonux.Assis",
                    "Modelo de IA offline pronto para uso.",
                ));
            });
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
async fn get_config(state: State<'_, AppState>) -> Result<AsmonuxAssisConfig, String> {
    Ok(state.config.read().await.clone())
}

#[tauri::command]
async fn set_selected_avatar(state: State<'_, AppState>, avatar_id: String) -> Result<AsmonuxAssisConfig, String> {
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
    #[cfg(desktop)]
    if let Some(win) = app.get_webview_window("main") {
        win.set_always_on_top(enabled).map_err(|e| e.to_string())?;
    }
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
}

#[tauri::command]
async fn get_hardware_profile(
    state: State<'_, AppState>,
) -> Result<HardwareProfileSnapshot, String> {
    let configured = state.config.read().await.performance_profile;
    Ok(detect_hardware_profile(configured))
}

#[tauri::command]
async fn set_performance_profile(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    profile: PerformanceProfile,
) -> Result<HardwareProfileSnapshot, String> {
    let hw = detect_hardware_profile(profile);
    {
        let mut cfg = state.config.write().await;
        cfg.performance_profile = profile;
        cfg.idle_shutdown_secs = hw.tuning.llm_idle_shutdown_secs;
        cfg.save().map_err(|e| e.to_string())?;
    }
    state.llm.set_performance_profile(profile).await;
    let _ = app.emit("llm-status-changed", &state.llm.status().await);
    Ok(hw)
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
async fn get_telemetry(state: State<'_, AppState>) -> Result<TelemetrySnapshot, String> {
    {
        let guard = state.telemetry_cache.lock().await;
        if let Some((at, snap)) = guard.as_ref() {
            if at.elapsed() < Duration::from_secs(2) {
                return Ok(snap.clone());
            }
        }
    }
    // collect_telemetry espera o intervalo mínimo de CPU: roda fora das threads do runtime async.
    let snap = tauri::async_runtime::spawn_blocking(collect_telemetry)
        .await
        .map_err(|e| e.to_string())?;
    *state.telemetry_cache.lock().await = Some((Instant::now(), snap.clone()));
    Ok(snap)
}

/// Salva a localização do clima (cidade cadastrada ou IP) e descarta o cache do clima.
#[tauri::command]
async fn set_weather_location(
    state: State<'_, AppState>,
    mode: WeatherLocationMode,
    city: String,
) -> Result<AsmonuxAssisConfig, String> {
    let city = city.trim().to_string();
    if city.chars().count() > 100 || city.chars().any(|c| c.is_control()) {
        return Err("Nome de cidade inválido.".to_string());
    }
    if mode == WeatherLocationMode::Cadastro && city.is_empty() {
        return Err("Digite o nome da cidade para usar a localização cadastrada.".to_string());
    }
    let mut cfg = state.config.write().await;
    cfg.weather_location_mode = mode;
    cfg.weather_city = city;
    cfg.save().map_err(|e| e.to_string())?;
    *state.weather_cache.lock().await = None;
    Ok(cfg.clone())
}

/// Clima atual para o botão da caixa rápida. Usa WEATHER_API_KEY e a localização das configurações.
#[tauri::command]
async fn get_weather(state: State<'_, AppState>) -> Result<WeatherSnapshot, String> {
    const WEATHER_TTL: Duration = Duration::from_secs(10 * 60);
    {
        let guard = state.weather_cache.lock().await;
        if let Some((at, snap)) = guard.as_ref() {
            if at.elapsed() < WEATHER_TTL {
                return Ok(snap.clone());
            }
        }
    }
    let api_key = weather::api_key_from_env().ok_or_else(|| {
        "Clima não configurado: defina a variável de ambiente WEATHER_API_KEY e reinicie o app (veja o README, seção Configurar o clima).".to_string()
    })?;
    let query = state.config.read().await.weather_query();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let snap = weather::fetch_current(&client, &api_key, &query).await?;
    *state.weather_cache.lock().await = Some((Instant::now(), snap.clone()));
    Ok(snap)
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

    let mut intent = if state.timers.has_ringing() {
        if let Some(ctrl) = classify_ringing_control(&trimmed.to_lowercase()) {
            FastIntent::Timer { action: ctrl }
        } else {
            classify_intent(&trimmed)
        }
    } else {
        classify_intent(&trimmed)
    };
    let errs = state.consecutive_errors.load(Ordering::Relaxed);
    let cached_vitals = state
        .telemetry_cache
        .try_lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(_, s)| (s.cpu_usage_percent, s.ram_usage_percent)))
        .unwrap_or((0.0, 0.0));
    let mut mood_ctx = MoodContext {
        consecutive_errors: errs,
        cpu_usage_percent: cached_vitals.0,
        ram_usage_percent: cached_vitals.1,
        policy_blocked: false,
    };

    let mut llm_routed = false;
    let mut llm_forced_confirmation = false;
    let mut files = FileActivity::default();
    let mut prompt_search_engines = None;
    let mut pending_terminal_command = None;
    let mut mermaid_out = None;
    let mut llm_mood_override: Option<AvatarMood> = None;
    let intent_label;
    let reply_text;

    loop {
    match intent {
        FastIntent::SystemTelemetry => {
            intent_label = "system_telemetry".to_string();
            let telemetry = tauri::async_runtime::spawn_blocking(collect_telemetry)
                .await
                .map_err(|e| e.to_string())?;
            mood_ctx.cpu_usage_percent = telemetry.cpu_usage_percent;
            mood_ctx.ram_usage_percent = telemetry.ram_usage_percent;
            *state.telemetry_cache.lock().await = Some((Instant::now(), telemetry.clone()));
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
        FastIntent::CurrentDateTime => {
            intent_label = "current_datetime".to_string();
            reply_text = format_current_datetime(state.system_locale.locale);
            state.consecutive_errors.store(0, Ordering::Relaxed);
        }
        FastIntent::Timer { action } => {
            intent_label = "timer".to_string();
            let locale = state.system_locale.locale;
            let schedule_one = |dur_secs: u64, lbl: String| -> ActiveTimerSnapshot {
                let app_fire = app.clone();
                let timers_fire = state.timers.clone();
                let final_lbl = if lbl.trim().is_empty() {
                    default_alarm_label(locale).to_string()
                } else {
                    lbl
                };
                state
                    .timers
                    .schedule(dur_secs, final_lbl, locale, move |ev, remaining| {
                        let _ = app_fire.emit("timers-updated", &remaining);
                        let _ = app_fire.emit("ringing-updated", &timers_fire.list_ringing());
                        let _ = app_fire.emit("timer-fired", &ev);
                        pin_window_for_ringing(&app_fire);
                    })
            };

            match action {
                TimerAction::SetCountdown { duration_secs, label } => {
                    let snap = schedule_one(duration_secs, label);
                    let active = state.timers.list_active();
                    let _ = app.emit("timers-updated", &active);
                    let dur = format_duration_localized(snap.total_secs, locale);
                    let total_active = active.len();
                    reply_text = match locale {
                        AppLocale::Pt => format!(
                            "⏰ Alarme '{}' iniciado para {} (dispara às {}). Ativos agora: {}.",
                            snap.label, dur, snap.fires_at_hm, total_active
                        ),
                        AppLocale::En => format!(
                            "⏰ Alarm '{}' set for {} (fires at {}). Active alarms: {}.",
                            snap.label, dur, snap.fires_at_hm, total_active
                        ),
                        AppLocale::Es => format!(
                            "⏰ Alarma '{}' iniciada para {} (suena a las {}). Activas ahora: {}.",
                            snap.label, dur, snap.fires_at_hm, total_active
                        ),
                    };
                    let notif_body = reply_text.clone();
                    std::thread::spawn(move || {
                        let _ = send_os_notification(&OsNotificationRequest::info(
                            "Asmonux.Assis",
                            notif_body,
                        ));
                    });
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                TimerAction::SetClockAlarm { hour, minute, label } => {
                    if let Some(secs) = secs_until_clock_time(hour, minute) {
                        let snap = schedule_one(secs, label);
                        let active = state.timers.list_active();
                        let _ = app.emit("timers-updated", &active);
                        let dur = format_duration_localized(secs, locale);
                        let total_active = active.len();
                        reply_text = match locale {
                            AppLocale::Pt => format!(
                                "⏰ Alarme '{}' agendado para {:02}:{:02} (daqui {}). Ativos agora: {}.",
                                snap.label, hour, minute, dur, total_active
                            ),
                            AppLocale::En => format!(
                                "⏰ Alarm '{}' scheduled for {:02}:{:02} (in {}). Active alarms: {}.",
                                snap.label, hour, minute, dur, total_active
                            ),
                            AppLocale::Es => format!(
                                "⏰ Alarma '{}' programada para las {:02}:{:02} (en {}). Activas ahora: {}.",
                                snap.label, hour, minute, dur, total_active
                            ),
                        };
                        let notif_body = reply_text.clone();
                        std::thread::spawn(move || {
                            let _ = send_os_notification(&OsNotificationRequest::info(
                                "Asmonux.Assis",
                                notif_body,
                            ));
                        });
                        state.consecutive_errors.store(0, Ordering::Relaxed);
                    } else {
                        reply_text = match locale {
                            AppLocale::Pt => "Horário inválido para o alarme. Exemplo: 'alarme às 17:30' ou 'alarme para 10 minutos'.".to_string(),
                            AppLocale::En => "Invalid alarm time. Example: 'alarm at 17:30' or 'alarm for 10 minutes'.".to_string(),
                            AppLocale::Es => "Hora inválida para la alarma. Ejemplo: 'alarma a las 17:30' o 'alarma de 10 minutos'.".to_string(),
                        };
                    }
                }
                TimerAction::SetMany { items } => {
                    let mut created_lines = Vec::new();
                    for item in items {
                        match item {
                            TimerAction::SetCountdown { duration_secs, label } => {
                                let snap = schedule_one(duration_secs, label);
                                created_lines.push(format!(
                                    "• {} — {} ({})",
                                    snap.label,
                                    format_duration_localized(snap.total_secs, locale),
                                    snap.fires_at_hm
                                ));
                            }
                            TimerAction::SetClockAlarm { hour, minute, label } => {
                                if let Some(secs) = secs_until_clock_time(hour, minute) {
                                    let snap = schedule_one(secs, label);
                                    created_lines.push(format!(
                                        "• {} — {:02}:{:02}",
                                        snap.label, hour, minute
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                    let active = state.timers.list_active();
                    let _ = app.emit("timers-updated", &active);
                    let header = match locale {
                        AppLocale::Pt => format!("⏰ {} alarmes iniciados (ativos agora: {}):", created_lines.len(), active.len()),
                        AppLocale::En => format!("⏰ {} alarms started (active now: {}):", created_lines.len(), active.len()),
                        AppLocale::Es => format!("⏰ {} alarmas iniciadas (activas ahora: {}):", created_lines.len(), active.len()),
                    };
                    reply_text = format!("{}\n{}", header, created_lines.join("\n"));
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                TimerAction::ListTimers => {
                    let active = state.timers.list_active();
                    if active.is_empty() {
                        reply_text = match locale {
                            AppLocale::Pt => "Não há nenhum alarme ou contador ativo no momento.".to_string(),
                            AppLocale::En => "There are no active alarms or timers right now.".to_string(),
                            AppLocale::Es => "No hay ninguna alarma o temporizador activo ahora.".to_string(),
                        };
                    } else {
                        let now_ms = Utc::now().timestamp_millis();
                        let lines = active
                            .iter()
                            .map(|t| {
                                let rem = ((t.fires_at_epoch_ms - now_ms).max(0) / 1000) as u64;
                                let rem_txt = format_duration_localized(rem, locale);
                                match locale {
                                    AppLocale::Pt => format!("• {} — falta {} (às {})", t.label, rem_txt, t.fires_at_hm),
                                    AppLocale::En => format!("• {} — {} left (at {})", t.label, rem_txt, t.fires_at_hm),
                                    AppLocale::Es => format!("• {} — falta {} (a las {})", t.label, rem_txt, t.fires_at_hm),
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        let header = match locale {
                            AppLocale::Pt => format!("Alarmes ativos ({}):", active.len()),
                            AppLocale::En => format!("Active alarms ({}):", active.len()),
                            AppLocale::Es => format!("Alarmas activas ({}):", active.len()),
                        };
                        reply_text = format!("{}\n{}", header, lines);
                    }
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                TimerAction::CancelAll => {
                    let removed = state.timers.cancel_all();
                    let _ = app.emit("timers-updated", Vec::<ActiveTimerSnapshot>::new());
                    reply_text = match (locale, removed) {
                        (AppLocale::Pt, 0) => "Não havia nenhum alarme ativo para cancelar.".to_string(),
                        (AppLocale::Pt, 1) => "Alarme cancelado.".to_string(),
                        (AppLocale::Pt, n) => format!("{} alarmes cancelados.", n),
                        (AppLocale::En, 0) => "There were no active alarms to cancel.".to_string(),
                        (AppLocale::En, 1) => "Alarm canceled.".to_string(),
                        (AppLocale::En, n) => format!("{} alarms canceled.", n),
                        (AppLocale::Es, 0) => "No había ninguna alarma activa para cancelar.".to_string(),
                        (AppLocale::Es, 1) => "Alarma cancelada.".to_string(),
                        (AppLocale::Es, n) => format!("{} alarmas canceladas.", n),
                    };
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                TimerAction::CancelMatching { query } => {
                    let removed = state.timers.cancel_matching(&query);
                    let active = state.timers.list_active();
                    let _ = app.emit("timers-updated", &active);
                    reply_text = if removed.is_empty() {
                        match locale {
                            AppLocale::Pt => format!("Nenhum alarme ativo correspondente a '{}'.", query),
                            AppLocale::En => format!("No active alarm matching '{}'.", query),
                            AppLocale::Es => format!("No hay ninguna alarma activa que coincida con '{}'.", query),
                        }
                    } else {
                        match locale {
                            AppLocale::Pt => format!("{} alarme(s) cancelado(s). Restam {} ativo(s).", removed.len(), active.len()),
                            AppLocale::En => format!("{} alarm(s) canceled. {} still active.", removed.len(), active.len()),
                            AppLocale::Es => format!("{} alarma(s) cancelada(s). Quedan {} activa(s).", removed.len(), active.len()),
                        }
                    };
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                TimerAction::DismissRinging => {
                    let dismissed = state.timers.dismiss_ringing(None);
                    let _ = app.emit("ringing-updated", &state.timers.list_ringing());
                    sync_ringing_window_pin(&app);
                    reply_text = match (locale, dismissed.is_empty()) {
                        (AppLocale::Pt, false) => "Alarme parado.".to_string(),
                        (AppLocale::Pt, true) => "Nenhum alarme tocando no momento.".to_string(),
                        (AppLocale::En, false) => "Alarm stopped.".to_string(),
                        (AppLocale::En, true) => "No alarm is ringing right now.".to_string(),
                        (AppLocale::Es, false) => "Alarma detenida.".to_string(),
                        (AppLocale::Es, true) => "No hay ninguna alarma sonando ahora.".to_string(),
                    };
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                TimerAction::SnoozeRinging { duration_secs } => {
                    let dismissed = state.timers.dismiss_ringing(None);
                    let _ = app.emit("ringing-updated", &state.timers.list_ringing());
                    sync_ringing_window_pin(&app);
                    let base_label = dismissed
                        .last()
                        .map(|d| d.label.clone())
                        .unwrap_or_else(|| default_alarm_label(locale).to_string());
                    let snap = schedule_one(duration_secs, base_label);
                    let active = state.timers.list_active();
                    let _ = app.emit("timers-updated", &active);
                    let dur = format_duration_localized(snap.total_secs, locale);
                    reply_text = match locale {
                        AppLocale::Pt => format!("💤 Soneca ativada: '{}' adiado por {} (dispara às {}).", snap.label, dur, snap.fires_at_hm),
                        AppLocale::En => format!("💤 Snoozed '{}' for {} (fires at {}).", snap.label, dur, snap.fires_at_hm),
                        AppLocale::Es => format!("💤 Alarma '{}' pospuesta por {} (suena a las {}).", snap.label, dur, snap.fires_at_hm),
                    };
                    let notif_body = reply_text.clone();
                    std::thread::spawn(move || {
                        let _ = send_os_notification(&OsNotificationRequest::info(
                            "Asmonux.Assis",
                            notif_body,
                        ));
                    });
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
            }
        }
        FastIntent::OsNotification { title, message } => {
            intent_label = "os_notification".to_string();
            let locale = state.system_locale.locale;
            let req = OsNotificationRequest::alarm(&title, &message);
            let res = tauri::async_runtime::spawn_blocking(move || send_os_notification(&req))
                .await
                .map_err(|e| e.to_string())?;
            match res {
                Ok(_) => {
                    reply_text = match locale {
                        AppLocale::Pt => format!("🔔 Aviso enviado para o sistema operacional: \"{}\".", message),
                        AppLocale::En => format!("🔔 System notification sent: \"{}\".", message),
                        AppLocale::Es => format!("🔔 Aviso enviado al sistema operativo: \"{}\".", message),
                    };
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    reply_text = err;
                }
            }
        }
        FastIntent::OpenWebsite { url, browser } => {
            intent_label = "open_website".to_string();
            let locale = state.system_locale.locale;
            let is_local_dev = url.starts_with("http://localhost:")
                || url.starts_with("https://localhost:")
                || url.starts_with("http://127.0.0.1:");
            let policy_check = if is_local_dev {
                Ok(())
            } else {
                validate_url(&url).map(|_| ())
            };
            if let Err(policy_err) = policy_check {
                mood_ctx.policy_blocked = true;
                state.logger.log_error(ErrorLogEntry {
                    timestamp: Utc::now(),
                    failed_action: format!("open_website: {}", url),
                    module: "safety::web_guard".to_string(),
                    error_code: "POLICY_B_BLOCKED".to_string(),
                    details: policy_err.to_string(),
                });
                reply_text = policy_err.to_string();
            } else {
                let u = url.clone();
                let b = browser.clone();
                let open_res = tauri::async_runtime::spawn_blocking(move || {
                    open_url_in_browser(&u, b.as_deref())
                })
                .await
                .map_err(|e| e.to_string())?;
                match open_res {
                    Ok(browser_used) => {
                        files.opened.push(url.clone());
                        reply_text = match locale {
                            AppLocale::Pt => format!("🌐 Abrindo {} no {} (nova aba).", url, browser_used),
                            AppLocale::En => format!("🌐 Opening {} in {} (new tab).", url, browser_used),
                            AppLocale::Es => format!("🌐 Abriendo {} en {} (nueva pestaña).", url, browser_used),
                        };
                        state.consecutive_errors.store(0, Ordering::Relaxed);
                    }
                    Err(err) => {
                        reply_text = err;
                    }
                }
            }
        }
        FastIntent::CreateDocument { spec } => {
            intent_label = "create_document".to_string();
            let locale = state.system_locale.locale;
            let mut generated_text: Option<String> = None;
            if spec.generate_with_ai {
                let llm_st = state.llm.status().await;
                if llm_st.power_mode != LlmPowerMode::Off && llm_st.model_exists {
                    let topic = spec.topic.as_deref().unwrap_or(&spec.title);
                    let sys = format!(
                        "Você é um assistente redator objetivo. {} Gere apenas o conteúdo limpo do documento (sem markdown ``` nem preâmbulos), organizado em seções curtas com títulos iniciando por '## ' e parágrafos ou tópicos claros.",
                        locale.llm_instruction()
                    );
                    let prompt = match spec.format {
                        DocumentFormat::Pptx => format!(
                            "Escreva um roteiro curto de 3 a 4 slides sobre: {}. Coloque cada tópico em uma linha clara.",
                            topic
                        ),
                        DocumentFormat::Xlsx => format!(
                            "Crie de 5 a 8 linhas de tabela separadas por ponto e vírgula (Item; Descrição; Valor) sobre: {}.",
                            topic
                        ),
                        _ => format!(
                            "Redija um documento claro, prático e bem estruturado sobre: {}.",
                            topic
                        ),
                    };
                    if let Ok(text) = state.llm.chat(&sys, &prompt, 320).await {
                        let cleaned = text.trim().to_string();
                        if !cleaned.is_empty() {
                            generated_text = Some(cleaned);
                        }
                    }
                }
            }
            let data_dir = state.config.read().await.data_dir.clone();
            let spec_clone = spec.clone();
            let gen_clone = generated_text.clone();
            let created = tauri::async_runtime::spawn_blocking(move || {
                create_document_file(&spec_clone, gen_clone.as_deref(), locale, &data_dir)
            })
            .await
            .map_err(|e| e.to_string())?;
            match created {
                Ok(info) => {
                    files.modified.push(info.file_path.clone());
                    files.opened.push(info.file_path.clone());
                    let open_path = info.file_path.clone();
                    let opened_ok = tauri::async_runtime::spawn_blocking(move || open_target(&open_path))
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .is_some();
                    let fmt_label = info.format.label(locale);
                    reply_text = match (locale, opened_ok) {
                        (AppLocale::Pt, true) => format!(
                            "📄 {} '{}' criado e aberto!\nSalvo em: {}",
                            fmt_label, info.file_name, info.file_path
                        ),
                        (AppLocale::Pt, false) => format!(
                            "📄 {} '{}' criado!\nSalvo em: {}",
                            fmt_label, info.file_name, info.file_path
                        ),
                        (AppLocale::En, true) => format!(
                            "📄 {} '{}' created and opened!\nSaved at: {}",
                            fmt_label, info.file_name, info.file_path
                        ),
                        (AppLocale::En, false) => format!(
                            "📄 {} '{}' created!\nSaved at: {}",
                            fmt_label, info.file_name, info.file_path
                        ),
                        (AppLocale::Es, true) => format!(
                            "📄 {} '{}' creado y abierto!\nGuardado en: {}",
                            fmt_label, info.file_name, info.file_path
                        ),
                        (AppLocale::Es, false) => format!(
                            "📄 {} '{}' creado!\nGuardado en: {}",
                            fmt_label, info.file_name, info.file_path
                        ),
                    };
                    let notif_msg = format!("{} ({})", info.file_name, fmt_label);
                    std::thread::spawn(move || {
                        let _ = send_os_notification(&OsNotificationRequest::info(
                            "Asmonux.Assis",
                            notif_msg,
                        ));
                    });
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: format!("create_document: {}", spec.title),
                        module: "connectors::office".to_string(),
                        error_code: "DOC_CREATE_FAILED".to_string(),
                        details: err.clone(),
                    });
                    reply_text = format!("Não consegui criar o documento: {}", err);
                }
            }
        }
        FastIntent::MathCalculation { expression } => {
            intent_label = "math_calculation".to_string();
            match math_eval::try_evaluate_math_batch(&expression) {
                Some(Ok(evals)) => {
                    if evals.len() == 1 {
                        reply_text = format!("{} = {}", evals[0].expression, evals[0].formatted);
                    } else {
                        let lines: Vec<String> = evals
                            .iter()
                            .map(|ev| format!("• {} = {}", ev.expression, ev.formatted))
                            .collect();
                        reply_text = format!("Resultados:\n{}", lines.join("\n"));
                    }
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Some(Err(err)) => {
                    reply_text = err;
                }
                None => {
                    reply_text = "Não consegui interpretar essa conta matemática.".to_string();
                }
            }
        }
        FastIntent::Calendar { action } => {
            intent_label = "calendar".to_string();
            let data_dir = state.config.read().await.data_dir.clone();
            let act = action.clone();
            let res = tauri::async_runtime::spawn_blocking(move || execute_calendar_action(&act, &data_dir))
                .await
                .map_err(|e| e.to_string())?;
            match res {
                Ok(msg) => {
                    reply_text = msg;
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    let count = state.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                    mood_ctx.consecutive_errors = count;
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: format!("calendar: {:?}", action),
                        module: "connectors::calendar".to_string(),
                        error_code: "CALENDAR_ERROR".to_string(),
                        details: err.clone(),
                    });
                    reply_text = err;
                }
            }
        }
        FastIntent::Asmonux { action } => {
            intent_label = "asmonux_ecosystem".to_string();
            let act = action.clone();
            let res = tauri::async_runtime::spawn_blocking(move || execute_asmonux_action(&act))
                .await
                .map_err(|e| e.to_string())?;
            match res {
                Ok(msg) => {
                    reply_text = msg;
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    let count = state.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                    mood_ctx.consecutive_errors = count;
                    state.logger.log_error(ErrorLogEntry {
                        timestamp: Utc::now(),
                        failed_action: format!("asmonux: {:?}", action),
                        module: "connectors::asmonux".to_string(),
                        error_code: "ASMONUX_ACTION_FAILED".to_string(),
                        details: err.clone(),
                    });
                    reply_text = err;
                }
            }
        }
        FastIntent::OpenDefaultBrowser => {
            intent_label = "open_default_browser".to_string();
            let opened = tauri::async_runtime::spawn_blocking(open_default_browser)
                .await
                .map_err(|e| e.to_string())?;
            match opened {
                Ok(msg) => {
                    files.opened.push("default_browser".to_string());
                    reply_text = msg;
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    let count = state.consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                    mood_ctx.consecutive_errors = count;
                    reply_text = err;
                }
            }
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
        FastIntent::ListInstalledApps => {
            intent_label = "list_installed_apps".to_string();
            let data_dir = state.config.read().await.data_dir.clone();
            let profile = tauri::async_runtime::spawn_blocking(move || {
                detect_system_profile(false, Some(&data_dir))
            })
            .await
            .map_err(|e| e.to_string())?;
            match profile {
                Ok(prof) => {
                    reply_text = format_environment_report(&prof, None);
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    reply_text = format!("Não consegui listar os aplicativos instalados: {}", err);
                }
            }
        }
        FastIntent::DetectSystemAndApps { refresh, filter } => {
            intent_label = "detect_system_and_apps".to_string();
            let data_dir = state.config.read().await.data_dir.clone();
            let profile = tauri::async_runtime::spawn_blocking(move || {
                detect_system_profile(refresh, Some(&data_dir))
            })
            .await
            .map_err(|e| e.to_string())?;
            match profile {
                Ok(prof) => {
                    reply_text = format_environment_report(&prof, filter.as_deref());
                    state.consecutive_errors.store(0, Ordering::Relaxed);
                }
                Err(err) => {
                    reply_text = format!("Falha ao detectar S.O. e aplicativos: {}", err);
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
            if llm_forced_confirmation {
                pending_terminal_command = Some(command.clone());
                reply_text = format!(
                    "O comando `{}` pode alterar arquivos ou estado do sistema. Confirme abaixo para executá-lo.",
                    command
                );
            } else {
            let cmd_clone = command.clone();
            let exec_res = tauri::async_runtime::spawn_blocking(move || {
                execute_terminal_command(&cmd_clone, None, false)
            })
            .await
            .map_err(|e| e.to_string())?;
            match exec_res {
                Ok(res) => {
                    let body = if !res.stdout.is_empty() {
                        res.stdout
                    } else if !res.stderr.is_empty() {
                        res.stderr
                    } else {
                        "(sem saída)".to_string()
                    };
                    reply_text = format!(
                        "Shell ({} | exit {} | {} ms):\n{}",
                        res.shell, res.exit_code, res.latency_ms, body
                    );
                    state.consecutive_errors.store(0, Ordering::Relaxed);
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
        }
        FastIntent::ConversationalLlm => {
            // Busca direta tipo Spotlight: se o usuário digitou só o nome de um app instalado
            // (ex.: "calculadora", "gimp", "blender", "vscode"), abre imediatamente sem depender da LLM!
            let bare_opened = if !llm_routed {
                let bare_lookup = trimmed.to_string();
                tauri::async_runtime::spawn_blocking(move || open_bare_app_query(&bare_lookup))
                    .await
                    .map_err(|e| e.to_string())?
            } else {
                Ok(None)
            };
            if let Ok(Some(app_name)) = bare_opened {
                intent_label = "open_target".to_string();
                files.opened.push(app_name.clone());
                reply_text = format!("Abrindo {}.", app_name);
                state.consecutive_errors.store(0, Ordering::Relaxed);
            } else {
                let store = TxtMemoryStore::new(state.logger.interactions_path());
                let mem_ctx = store.build_prompt_context(&trimmed, 4);
                let dynamic_env = format!(
                    "{}\n{}\nData/Hora local atual: {}",
                    build_dynamic_os_prompt_context(),
                    state.system_locale.locale.llm_instruction(),
                    format_current_datetime(state.system_locale.locale)
                );
                let sys_prompt = build_typed_router_system_prompt(
                    &dynamic_env,
                    build_linux_asmonux_knowledge_context(),
                    &mem_ctx,
                );

                match state.llm.chat_typed_action(&sys_prompt, &trimmed, 220).await {
                    Ok(typed) => {
                        llm_mood_override = Some(typed.avatar_mood());
                        if !llm_routed {
                            if let Some(routed) = typed.to_fast_intent() {
                                llm_routed = true;
                                llm_forced_confirmation = typed.requires_confirmation;
                                intent = routed;
                                continue;
                            }
                        }
                        let (cleaned, maybe_mood) = parse_llm_mood_tag(&typed.reply);
                        if let Some(m) = maybe_mood {
                            llm_mood_override = Some(m);
                        }
                        intent_label = if typed.action.eq_ignore_ascii_case("clarify") {
                            "clarify".to_string()
                        } else {
                            "conversational_llm".to_string()
                        };
                        reply_text = if cleaned.is_empty() {
                            "Pronto! Como posso ajudar?".to_string()
                        } else {
                            cleaned
                        };
                        state.consecutive_errors.store(0, Ordering::Relaxed);
                    }
                    Err(err) => {
                        intent_label = "conversational_llm".to_string();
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
    }
    break;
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
        open_url_in_browser(&url, None).map_err(|e| {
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

#[tauri::command]
async fn list_installed_apps() -> Result<Vec<InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(installed_apps)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_asmonux_ecosystem() -> Result<AsmonuxEcosystemSnapshot, String> {
    tauri::async_runtime::spawn_blocking(inspect_asmonux_ecosystem)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn detect_os_and_apps(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> Result<SystemEnvironmentProfile, String> {
    let data_dir = state.config.read().await.data_dir.clone();
    let refresh = force_refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || detect_system_profile(refresh, Some(&data_dir)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn calendar_open(date_iso: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || open_system_calendar(date_iso.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn calendar_add_event(
    state: State<'_, AppState>,
    text: String,
) -> Result<CalendarEvent, String> {
    let data_dir = state.config.read().await.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || add_calendar_event(&text, &data_dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn calendar_list_events(state: State<'_, AppState>) -> Result<Vec<CalendarEvent>, String> {
    let data_dir = state.config.read().await.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || list_calendar_events(&data_dir))
        .await
        .map_err(|e| e.to_string())
}

/// Registra no log do dia as ações feitas direto na tela (botões mem/cpu/ar da caixa rápida).
#[tauri::command]
async fn log_quick_action(
    state: State<'_, AppState>,
    action: String,
    prompt: String,
    result: String,
) -> Result<(), String> {
    const ACTIONS: [&str; 4] = ["mem", "cpu", "ar", "clima"];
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
        write_xlsx_rows(&path, "Asmonux.Assis", &rows.unwrap_or_default())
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
fn get_system_locale(state: State<'_, AppState>) -> SystemLocaleInfo {
    state.system_locale.clone()
}

#[tauri::command]
fn list_active_timers(state: State<'_, AppState>) -> Vec<ActiveTimerSnapshot> {
    state.timers.list_active()
}

#[tauri::command]
fn cancel_timer(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<ActiveTimerSnapshot>, String> {
    let _ = state.timers.cancel_by_id(&id);
    let active = state.timers.list_active();
    let _ = app.emit("timers-updated", &active);
    Ok(active)
}

#[tauri::command]
fn cancel_all_timers(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<ActiveTimerSnapshot>, String> {
    let _ = state.timers.cancel_all();
    let empty: Vec<ActiveTimerSnapshot> = Vec::new();
    let _ = app.emit("timers-updated", &empty);
    Ok(empty)
}

#[tauri::command]
async fn create_document(
    state: State<'_, AppState>,
    title: String,
    format: Option<String>,
    body: Option<String>,
    open_after: Option<bool>,
) -> Result<CreatedDocumentInfo, String> {
    let locale = state.system_locale.locale;
    let doc_fmt = match format.as_deref().unwrap_or("docx").to_lowercase().as_str() {
        "xlsx" | "excel" | "planilha" => DocumentFormat::Xlsx,
        "pptx" | "powerpoint" | "impress" | "slides" => DocumentFormat::Pptx,
        "md" | "markdown" => DocumentFormat::Markdown,
        "txt" | "text" => DocumentFormat::Txt,
        _ => DocumentFormat::Docx,
    };
    let spec = CreateDocumentSpec {
        format: doc_fmt,
        title: if title.trim().is_empty() {
            "Documento".to_string()
        } else {
            title.trim().to_string()
        },
        explicit_body: body.filter(|b| !b.trim().is_empty()),
        topic: None,
        generate_with_ai: false,
    };
    let data_dir = state.config.read().await.data_dir.clone();
    let info = tauri::async_runtime::spawn_blocking(move || {
        create_document_file(&spec, None, locale, &data_dir)
    })
    .await
    .map_err(|e| e.to_string())??;
    if open_after.unwrap_or(true) {
        let p = info.file_path.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || open_target(&p)).await;
    }
    Ok(info)
}

#[tauri::command]
fn notify_os(title: String, body: String, critical: Option<bool>) -> Result<(), String> {
    let req = if critical.unwrap_or(false) {
        OsNotificationRequest::alarm(title, body)
    } else {
        OsNotificationRequest::info(title, body)
    };
    send_os_notification(&req).map(|_| ())
}

#[tauri::command]
fn list_ringing_alarms(state: State<'_, AppState>) -> Vec<TimerFiredEvent> {
    state.timers.list_ringing()
}

#[tauri::command]
fn dismiss_ringing_alarm(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
) -> Result<Vec<TimerFiredEvent>, String> {
    let _ = state.timers.dismiss_ringing(id.as_deref());
    let remaining = state.timers.list_ringing();
    let _ = app.emit("ringing-updated", &remaining);
    sync_ringing_window_pin(&app);
    Ok(remaining)
}

#[tauri::command]
fn snooze_ringing_alarm(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
    duration_secs: Option<u64>,
) -> Result<Vec<ActiveTimerSnapshot>, String> {
    let locale = state.system_locale.locale;
    let dismissed = state.timers.dismiss_ringing(id.as_deref());
    let remaining_ringing = state.timers.list_ringing();
    let _ = app.emit("ringing-updated", &remaining_ringing);
    sync_ringing_window_pin(&app);
    let label = dismissed
        .last()
        .map(|d| d.label.clone())
        .unwrap_or_else(|| default_alarm_label(locale).to_string());
    let secs = duration_secs.unwrap_or(300).max(10);
    let app_fire = app.clone();
    let timers_fire = state.timers.clone();
    state.timers.schedule(secs, label, locale, move |ev, remaining| {
        let _ = app_fire.emit("timers-updated", &remaining);
        let _ = app_fire.emit("ringing-updated", &timers_fire.list_ringing());
        let _ = app_fire.emit("timer-fired", &ev);
        pin_window_for_ringing(&app_fire);
    });
    let active = state.timers.list_active();
    let _ = app.emit("timers-updated", &active);
    Ok(active)
}

/// Enquanto um alarme está tocando, mantém a janela visível por cima dos outros apps
/// (inclusive sobre janelas maximizadas no GNOME/Windows/macOS) até o usuário clicar em Parar/Soneca.
fn pin_window_for_ringing(app: &tauri::AppHandle) {
    #[cfg(desktop)]
    {
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Some(w) = app_handle.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_always_on_top(true);
                let _ = w.set_focus();
            }
        });
    }
    #[cfg(not(desktop))]
    let _ = app;
}

/// Restaura a preferência `always_on_top` do usuário assim que não houver mais alarmes tocando.
fn sync_ringing_window_pin(app: &tauri::AppHandle) {
    #[cfg(desktop)]
    {
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let Some(state) = app_handle.try_state::<AppState>() else {
                return;
            };
            if state.timers.has_ringing() {
                return;
            }
            let saved_on_top = state.config.read().await.always_on_top;
            if let Some(w) = app_handle.get_webview_window("main") {
                let _ = w.set_always_on_top(saved_on_top);
            }
        });
    }
    #[cfg(not(desktop))]
    let _ = app;
}

#[tauri::command]
async fn get_browser_bridge_status(
    state: State<'_, AppState>,
) -> Result<Option<BrowserTabSnapshot>, String> {
    Ok(state.browser_bridge.get_latest().await)
}

fn bring_window_to_front(app: &tauri::AppHandle, raising: &Arc<AtomicBool>) {
    #[cfg(not(desktop))]
    {
        let _ = (app, raising);
        return;
    }
    #[cfg(desktop)]
    {
        if raising
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let app_handle = app.clone();
        let flag = raising.clone();
        tauri::async_runtime::spawn(async move {
            let keep_on_top = if let Some(state) = app_handle.try_state::<AppState>() {
                state.config.read().await.always_on_top || state.timers.has_ringing()
            } else {
                false
            };
            if let Some(w) = app_handle.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                // Pulso rápido de z-order: garante que janelas sem borda subam acima de apps maximizados
                // no GNOME Wayland/XWayland e no Windows, voltando à camada normal logo em seguida.
                if !keep_on_top {
                    let _ = w.set_always_on_top(true);
                }
                let _ = w.set_focus();
                if !keep_on_top {
                    tokio::time::sleep(Duration::from_millis(90)).await;
                    let still_normal = if let Some(state) = app_handle.try_state::<AppState>() {
                        !state.config.read().await.always_on_top && !state.timers.has_ringing()
                    } else {
                        true
                    };
                    if still_normal {
                        let _ = w.set_always_on_top(false);
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
            flag.store(false, Ordering::SeqCst);
        });
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    let (startup_cfg, wake_port) = {
        let base_dir = AsmonuxAssisConfig::default_base_dir();
        let cfg = AsmonuxAssisConfig::load_or_create(&base_dir).expect("Falha ao inicializar config Asmonux.Assis");
        let wake_port = cfg.browser_bridge_port.saturating_add(2);

        // Instância única: se o Asmonux.Assis já estiver rodando e o usuário clicar novamente no ícone/atalho,
        // traz a janela existente para o primeiro plano e encerra esta segunda instância.
        let wake_addr = SocketAddr::from(([127, 0, 0, 1], wake_port));
        if let Ok(mut stream) = TcpStream::connect_timeout(&wake_addr, Duration::from_millis(120)) {
            let _ = stream.write_all(b"RAISE\n");
            let _ = stream.flush();
            return;
        }
        (Some(cfg), wake_port)
    };
    #[cfg(not(desktop))]
    let (startup_cfg, wake_port): (Option<AsmonuxAssisConfig>, u16) = (None, 0);

    let raising_flag = Arc::new(AtomicBool::new(false));
    #[cfg(desktop)]
    let raising_for_window = raising_flag.clone();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init());
    #[cfg(desktop)]
    let builder = builder.on_window_event(move |window, event| {
        if window.label() == "main" {
            if let WindowEvent::Focused(true) = event {
                bring_window_to_front(window.app_handle(), &raising_for_window);
            }
        }
    });
    builder
        .setup(move |app| {
            let cfg = match startup_cfg {
                Some(c) => c,
                None => {
                    let base_dir = app
                        .path()
                        .app_data_dir()
                        .unwrap_or_else(|_| AsmonuxAssisConfig::default_base_dir());
                    AsmonuxAssisConfig::load_or_create(&base_dir)
                        .expect("Falha ao inicializar config Asmonux.Assis")
                }
            };
            // O instalador traz os motores junto (resources/llama e resources/sherpa): usa eles,
            // a não ser que a config aponte outro binário. Só em memória: config.json não muda.
            let resources = app.path().resource_dir().ok();
            let mut llm_cfg = cfg.clone();
            if llm_cfg.llm_binary_path == "llama-server" {
                if let Some(bin) = resources.as_deref().and_then(|r| runtime::bundled_binary(r, "llama", "llama-server")) {
                    llm_cfg.llm_binary_path = bin.display().to_string();
                }
            }
            #[cfg(target_os = "android")]
            if let Ok(lib_dir) = std::env::var("ASMONUX_NATIVE_LIB_DIR") {
                let candidate = PathBuf::from(lib_dir).join("libllama_server.so");
                if candidate.is_file() {
                    llm_cfg.llm_binary_path = candidate.display().to_string();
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

            // Pré-carrega o perfil do S.O. e o catálogo de apps instalados (salva em ~/.asmonux.assis/environment_profile.json).
            let env_data_dir = cfg.data_dir.clone();
            std::thread::spawn(move || {
                let _ = detect_system_profile(true, Some(&env_data_dir));
            });

            let initial_always_on_top = cfg.always_on_top;
            let system_locale = detect_system_locale();
            let timers = TimerManager::with_data_dir(&cfg.data_dir);
            let restore_app = app.handle().clone();
            let restore_timers = timers.clone();
            let restored_timers = timers.restore_from_disk(system_locale.locale, move || {
                let app_fire = restore_app.clone();
                let timers_fire = restore_timers.clone();
                Box::new(move |ev, remaining| {
                    let _ = app_fire.emit("timers-updated", &remaining);
                    let _ = app_fire.emit("ringing-updated", &timers_fire.list_ringing());
                    let _ = app_fire.emit("timer-fired", &ev);
                    pin_window_for_ringing(&app_fire);
                })
            });
            if !restored_timers.is_empty() {
                let _ = app.emit("timers-updated", &restored_timers);
            }
            app.manage(AppState {
                config: Arc::new(RwLock::new(cfg)),
                logger,
                llm,
                tts: OfflineTtsEngine::default(),
                browser_bridge,
                consecutive_errors: Arc::new(AtomicU32::new(0)),
                model_installer: ModelInstaller::default(),
                bundled_stt_binary,
                timers,
                raising_flag: raising_flag.clone(),
                system_locale,
                telemetry_cache: Arc::new(tokio::sync::Mutex::new(None)),
                weather_cache: Arc::new(tokio::sync::Mutex::new(None)),
            });
            if first_run_download {
                tauri::async_runtime::spawn(run_model_install(app.handle().clone(), true));
            }

            // Posiciona a janela principal no canto superior direito da área útil logo na abertura
            // e aplica o modo always_on_top salvo (padrão: false, permanecendo em segundo plano ao clicar em outro app).
            #[cfg(desktop)]
            {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.set_always_on_top(initial_always_on_top);
                    if let Ok(Some(mon)) = win.current_monitor().or_else(|_| win.primary_monitor()) {
                        let scale = mon.scale_factor();
                        let area = mon.work_area();
                        let area_x = area.position.x as f64 / scale;
                        let area_y = area.position.y as f64 / scale;
                        let area_w = area.size.width as f64 / scale;
                        let win_w = 208.0;
                        let margin = 24.0;
                        let target_x = (area_x + area_w - win_w - margin).max(area_x);
                        let target_y = area_y + margin;
                        let _ = win.set_position(tauri::LogicalPosition::new(target_x, target_y));
                    }
                }

                // Listener local de instância única: eleva a janela quando o ícone/atalho é clicado novamente.
                let wake_app = app.handle().clone();
                let wake_raising = raising_flag.clone();
                std::thread::spawn(move || {
                    if let Ok(listener) = TcpListener::bind(("127.0.0.1", wake_port)) {
                        for stream in listener.incoming().flatten() {
                            drop(stream);
                            bring_window_to_front(&wake_app, &wake_raising);
                        }
                    }
                });

                let show_item = MenuItem::with_id(app, "show", "Trazer para frente / Ocultar", true, None::<&str>)?;
                let quit_item = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
                let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

                if let Some(icon) = app.default_window_icon().cloned() {
                    let tray_menu_raising = raising_flag.clone();
                    let tray_click_raising = raising_flag.clone();
                    let _ = TrayIconBuilder::new()
                        .icon(icon)
                        .menu(&menu)
                        .show_menu_on_left_click(false)
                        .on_tray_icon_event(move |tray, event| {
                            if let TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            } = event
                            {
                                bring_window_to_front(tray.app_handle(), &tray_click_raising);
                            }
                        })
                        .on_menu_event(move |app, event| match event.id.as_ref() {
                            "show" => {
                                if let Some(w) = app.get_webview_window("main") {
                                    let visible = w.is_visible().unwrap_or(false);
                                    let focused = w.is_focused().unwrap_or(false);
                                    if visible && focused {
                                        let _ = w.hide();
                                    } else {
                                        bring_window_to_front(app, &tray_menu_raising);
                                    }
                                }
                            }
                            "quit" => app.exit(0),
                            _ => {}
                        })
                        .build(app);
                }
            }
            let _ = initial_always_on_top;
            let _ = wake_port;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_selected_avatar,
            set_always_on_top,
            get_hardware_profile,
            set_performance_profile,
            get_llm_status,
            set_llm_power_mode,
            get_telemetry,
            get_weather,
            set_weather_location,
            send_message,
            execute_web_search,
            collect_page_to_mermaid,
            export_mermaid,
            run_confirmed_terminal,
            list_windows,
            list_running_apps,
            list_installed_apps,
            get_asmonux_ecosystem,
            detect_os_and_apps,
            calendar_open,
            calendar_add_event,
            calendar_list_events,
            get_system_locale,
            list_active_timers,
            cancel_timer,
            cancel_all_timers,
            list_ringing_alarms,
            dismiss_ringing_alarm,
            snooze_ringing_alarm,
            create_document,
            notify_os,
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
        .expect("Erro ao executar Asmonux.Assis Tauri");
}
