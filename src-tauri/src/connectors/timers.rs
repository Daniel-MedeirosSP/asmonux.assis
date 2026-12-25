//! Gerenciador multiplataforma de Alarmes e Contadores Regressivos Ilimitados (Linux, Windows e macOS).
//!
//! - Suporta **quantos alarmes simultâneos o usuário quiser** (sem limite fixo).
//! - Persiste em `<data_dir>/timers/alarms.json` e restaura automaticamente alarmes futuros ao reabrir o app.
//! - Aceita pedidos naturais em Português, Inglês e Espanhol:
//!   - "agendar um alarme para 10 minutos", "me avise daqui 15 min tomar remédio", "alarme às 17:30 reunião"
//!   - "set an alarm for 10 minutes", "timer 30s tea", "alarm at 17:30 standup"
//!   - "pon una alarma de 10 minutos", "avísame en 5 minutos", "alarma a las 17:30"
//!   - Múltiplos alarmes no mesmo pedido separados por `;` ou ` e ` (ex.: "alarme 5 min café; alarme 10 min reunião").
//! - Cancelamento seletivo por nome ("cancelar alarme do café") ou global ("cancelar todos os alarmes").
//! - Respostas, notificações nativas e hora/data respeitam automaticamente o idioma do S.O. (`AppLocale`).

use crate::connectors::notifications::close_os_notification;
#[cfg(not(test))]
use crate::connectors::notifications::{send_os_notification, OsNotificationRequest};
use crate::i18n::AppLocale;
use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveTime, Weekday};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Child;
#[cfg(not(test))]
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::AbortHandle;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimerAction {
    SetCountdown { duration_secs: u64, label: String },
    SetClockAlarm { hour: u32, minute: u32, label: String },
    SetMany { items: Vec<TimerAction> },
    ListTimers,
    CancelAll,
    CancelMatching { query: String },
    DismissRinging,
    SnoozeRinging { duration_secs: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveTimerSnapshot {
    pub id: String,
    pub label: String,
    pub total_secs: u64,
    pub fires_at_epoch_ms: i64,
    pub fires_at_hm: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimerFiredEvent {
    pub id: String,
    pub label: String,
    pub fired_at_hm: String,
    pub message: String,
}

struct RunningTimer {
    snapshot: ActiveTimerSnapshot,
    abort: AbortHandle,
}

#[derive(Clone, Default)]
pub struct TimerManager {
    inner: Arc<Mutex<HashMap<String, RunningTimer>>>,
    ringing: Arc<Mutex<Vec<TimerFiredEvent>>>,
    storage_path: Option<PathBuf>,
    sound_gen: Arc<AtomicU64>,
    active_sound_child: Arc<Mutex<Option<Child>>>,
    active_notif_ids: Arc<Mutex<Vec<u32>>>,
}

impl TimerManager {
    pub fn with_data_dir(data_dir: &Path) -> Self {
        let storage_path = data_dir.join("timers").join("alarms.json");
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            ringing: Arc::new(Mutex::new(Vec::new())),
            storage_path: Some(storage_path),
            sound_gen: Arc::new(AtomicU64::new(0)),
            active_sound_child: Arc::new(Mutex::new(None)),
            active_notif_ids: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn list_ringing(&self) -> Vec<TimerFiredEvent> {
        self.ringing.lock().unwrap().clone()
    }

    pub fn has_ringing(&self) -> bool {
        !self.ringing.lock().unwrap().is_empty()
    }

    fn stop_ringing_sound(&self) {
        self.sound_gen.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.active_sound_child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Ok(mut ids) = self.active_notif_ids.lock() {
            for nid in ids.drain(..) {
                close_os_notification(nid);
            }
        }
    }

    pub fn dismiss_ringing(&self, id: Option<&str>) -> Vec<TimerFiredEvent> {
        let (dismissed, still_ringing) = {
            let mut guard = self.ringing.lock().unwrap();
            let dismissed = if let Some(target_id) = id {
                let mut out = Vec::new();
                guard.retain(|ev| {
                    if ev.id == target_id {
                        out.push(ev.clone());
                        false
                    } else {
                        true
                    }
                });
                out
            } else {
                std::mem::take(&mut *guard)
            };
            (dismissed, !guard.is_empty())
        };
        if !still_ringing {
            self.stop_ringing_sound();
        }
        dismissed
    }

    pub fn list_active(&self) -> Vec<ActiveTimerSnapshot> {
        let now_ms = Local::now().timestamp_millis();
        let guard = self.inner.lock().unwrap();
        let mut items: Vec<ActiveTimerSnapshot> = guard
            .values()
            .map(|t| t.snapshot.clone())
            .filter(|t| t.fires_at_epoch_ms > now_ms)
            .collect();
        items.sort_by_key(|t| t.fires_at_epoch_ms);
        items
    }

    fn persist_snapshots(storage_path: &Option<PathBuf>, snapshots: &[ActiveTimerSnapshot]) {
        let Some(path) = storage_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(snapshots) {
            let _ = fs::write(path, json);
        }
    }

    /// Recarrega alarmes futuros salvos em disco após reiniciar o aplicativo.
    pub fn restore_from_disk<F>(&self, locale: AppLocale, on_fire_factory: F) -> Vec<ActiveTimerSnapshot>
    where
        F: Fn() -> Box<dyn FnOnce(TimerFiredEvent, Vec<ActiveTimerSnapshot>) + Send> + Sync,
    {
        let Some(path) = &self.storage_path else {
            return Vec::new();
        };
        let Ok(raw) = fs::read_to_string(path) else {
            return Vec::new();
        };
        let Ok(saved) = serde_json::from_str::<Vec<ActiveTimerSnapshot>>(&raw) else {
            return Vec::new();
        };
        let now_ms = Local::now().timestamp_millis();
        let mut restored = Vec::new();
        for item in saved {
            let rem_ms = item.fires_at_epoch_ms - now_ms;
            // Restaura alarmes futuros ou recém-vencidos (até 5 min durante reinício do app).
            if rem_ms > -300_000 {
                let rem_secs = if rem_ms > 0 {
                    ((rem_ms + 999) / 1000) as u64
                } else {
                    1
                };
                let cb = on_fire_factory();
                let snap = self.schedule_internal(
                    Some(item.id),
                    rem_secs,
                    item.total_secs,
                    item.label,
                    locale,
                    move |ev, remaining| cb(ev, remaining),
                );
                restored.push(snap);
            }
        }
        let active = self.list_active();
        Self::persist_snapshots(&self.storage_path, &active);
        restored
    }

    pub fn schedule<F>(
        &self,
        duration_secs: u64,
        label: String,
        locale: AppLocale,
        on_fire: F,
    ) -> ActiveTimerSnapshot
    where
        F: FnOnce(TimerFiredEvent, Vec<ActiveTimerSnapshot>) + Send + 'static,
    {
        self.schedule_internal(None, duration_secs, duration_secs, label, locale, on_fire)
    }

    fn schedule_internal<F>(
        &self,
        existing_id: Option<String>,
        wait_secs: u64,
        total_secs: u64,
        label: String,
        locale: AppLocale,
        on_fire: F,
    ) -> ActiveTimerSnapshot
    where
        F: FnOnce(TimerFiredEvent, Vec<ActiveTimerSnapshot>) + Send + 'static,
    {
        let secs = wait_secs.max(1);
        let id = existing_id.unwrap_or_else(|| Uuid::new_v4().to_string());
        let clean_label = if label.trim().is_empty() {
            default_alarm_label(locale).to_string()
        } else {
            label.trim().to_string()
        };
        let fires_at = Local::now() + ChronoDuration::seconds(secs as i64);
        let snapshot = ActiveTimerSnapshot {
            id: id.clone(),
            label: clean_label.clone(),
            total_secs: total_secs.max(secs),
            fires_at_epoch_ms: fires_at.timestamp_millis(),
            fires_at_hm: fires_at.format("%H:%M:%S").to_string(),
        };

        let map_ref = self.inner.clone();
        let ringing_ref = self.ringing.clone();
        let storage_ref = self.storage_path.clone();
        let sound_gen_ref = self.sound_gen.clone();
        let sound_child_ref = self.active_sound_child.clone();
        let notif_ids_ref = self.active_notif_ids.clone();
        let id_clone = id.clone();
        let label_clone = clean_label.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            let remaining = {
                let mut guard = map_ref.lock().unwrap();
                guard.remove(&id_clone);
                let now_ms = Local::now().timestamp_millis();
                let mut items: Vec<ActiveTimerSnapshot> = guard
                    .values()
                    .map(|t| t.snapshot.clone())
                    .filter(|t| t.fires_at_epoch_ms > now_ms)
                    .collect();
                items.sort_by_key(|t| t.fires_at_epoch_ms);
                items
            };
            Self::persist_snapshots(&storage_ref, &remaining);
            let now_hm = Local::now().format("%H:%M").to_string();
            let message = match locale {
                AppLocale::Pt => format!("⏰ Tempo esgotado ({}): {}!", now_hm, label_clone),
                AppLocale::En => format!("⏰ Time's up ({}): {}!", now_hm, label_clone),
                AppLocale::Es => format!("⏰ ¡Tiempo cumplido ({}): {}!", now_hm, label_clone),
            };
            let event = TimerFiredEvent {
                id: id_clone,
                label: label_clone.clone(),
                fired_at_hm: now_hm,
                message: message.clone(),
            };
            {
                let mut r_guard = ringing_ref.lock().unwrap();
                r_guard.push(event.clone());
            }
            let notify_title = format!("Asmonux.Assis — {}", label_clone);
            let my_gen = sound_gen_ref.fetch_add(1, Ordering::SeqCst) + 1;
            let loop_gen = sound_gen_ref.clone();
            let loop_ringing = ringing_ref.clone();
            let loop_child = sound_child_ref.clone();
            let loop_notifs = notif_ids_ref.clone();
            #[cfg(not(test))]
            std::thread::spawn(move || {
                let req = OsNotificationRequest::alarm(&notify_title, &message);
                if let Ok(Some(nid)) = send_os_notification(&req) {
                    if let Ok(mut guard) = loop_notifs.lock() {
                        guard.push(nid);
                    }
                }
                // Loop nativo de áudio estilo Alexa (até ~3 min) — independe de autoplay do WebView
                // e é interrompido imediatamente quando o usuário clica em Parar ou Soneca.
                for _ in 0..65 {
                    if loop_gen.load(Ordering::SeqCst) != my_gen
                        || loop_ringing.lock().map(|g| g.is_empty()).unwrap_or(true)
                    {
                        break;
                    }
                    play_os_alarm_sound_blocking(&loop_child);
                    // Espera em fatias curtas para responder rápido ao botão Parar.
                    for _ in 0..16 {
                        if loop_gen.load(Ordering::SeqCst) != my_gen
                            || loop_ringing.lock().map(|g| g.is_empty()).unwrap_or(true)
                        {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            });
            #[cfg(test)]
            let _ = (&notify_title, my_gen, loop_gen, loop_ringing, loop_child, loop_notifs);
            on_fire(event, remaining);
        });

        let active_after = {
            let mut guard = self.inner.lock().unwrap();
            guard.insert(
                id,
                RunningTimer {
                    snapshot: snapshot.clone(),
                    abort: handle.abort_handle(),
                },
            );
            let now_ms = Local::now().timestamp_millis();
            let mut items: Vec<ActiveTimerSnapshot> = guard
                .values()
                .map(|t| t.snapshot.clone())
                .filter(|t| t.fires_at_epoch_ms > now_ms)
                .collect();
            items.sort_by_key(|t| t.fires_at_epoch_ms);
            items
        };
        Self::persist_snapshots(&self.storage_path, &active_after);
        snapshot
    }

    pub fn cancel_by_id(&self, id: &str) -> Option<ActiveTimerSnapshot> {
        let removed = {
            let mut guard = self.inner.lock().unwrap();
            guard.remove(id).map(|rt| {
                rt.abort.abort();
                rt.snapshot
            })
        };
        let active = self.list_active();
        Self::persist_snapshots(&self.storage_path, &active);
        removed
    }

    pub fn cancel_all(&self) -> usize {
        let count = {
            let mut guard = self.inner.lock().unwrap();
            let n = guard.len();
            for (_, rt) in guard.drain() {
                rt.abort.abort();
            }
            n
        };
        Self::persist_snapshots(&self.storage_path, &[]);
        count
    }

    pub fn cancel_matching(&self, query: &str) -> Vec<ActiveTimerSnapshot> {
        let q = query.trim().to_lowercase();
        let removed = {
            let mut guard = self.inner.lock().unwrap();
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, rt)| q.is_empty() || rt.snapshot.label.to_lowercase().contains(&q))
                .map(|(id, _)| id.clone())
                .collect();
            let mut out = Vec::new();
            for id in ids {
                if let Some(rt) = guard.remove(&id) {
                    rt.abort.abort();
                    out.push(rt.snapshot);
                }
            }
            out
        };
        let active = self.list_active();
        Self::persist_snapshots(&self.storage_path, &active);
        removed
    }
}

pub fn default_alarm_label(locale: AppLocale) -> &'static str {
    match locale {
        AppLocale::Pt => "Alarme",
        AppLocale::En => "Alarm",
        AppLocale::Es => "Alarma",
    }
}

/// Calcula quantos segundos faltam até o próximo `HH:MM` no fuso local (hoje ou amanhã).
pub fn secs_until_clock_time(hour: u32, minute: u32) -> Option<u64> {
    let target_time = NaiveTime::from_hms_opt(hour, minute, 0)?;
    let now = Local::now();
    let today_naive = now.date_naive().and_time(target_time);
    let now_naive = now.naive_local();
    let delta = if today_naive > now_naive {
        today_naive - now_naive
    } else {
        (today_naive + ChronoDuration::days(1)) - now_naive
    };
    Some(delta.num_seconds().max(1) as u64)
}

/// Formata duração em segundos respeitando o idioma do sistema operacional.
pub fn format_duration_localized(total_secs: u64, locale: AppLocale) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    let mut parts = Vec::new();
    match locale {
        AppLocale::Pt => {
            if h > 0 {
                parts.push(format!("{} {}", h, if h == 1 { "hora" } else { "horas" }));
            }
            if m > 0 {
                parts.push(format!("{} {}", m, if m == 1 { "minuto" } else { "minutos" }));
            }
            if s > 0 || parts.is_empty() {
                parts.push(format!("{} {}", s, if s == 1 { "segundo" } else { "segundos" }));
            }
            parts.join(" e ")
        }
        AppLocale::En => {
            if h > 0 {
                parts.push(format!("{} {}", h, if h == 1 { "hour" } else { "hours" }));
            }
            if m > 0 {
                parts.push(format!("{} {}", m, if m == 1 { "minute" } else { "minutes" }));
            }
            if s > 0 || parts.is_empty() {
                parts.push(format!("{} {}", s, if s == 1 { "second" } else { "seconds" }));
            }
            parts.join(" and ")
        }
        AppLocale::Es => {
            if h > 0 {
                parts.push(format!("{} {}", h, if h == 1 { "hora" } else { "horas" }));
            }
            if m > 0 {
                parts.push(format!("{} {}", m, if m == 1 { "minuto" } else { "minutos" }));
            }
            if s > 0 || parts.is_empty() {
                parts.push(format!("{} {}", s, if s == 1 { "segundo" } else { "segundos" }));
            }
            parts.join(" y ")
        }
    }
}

/// Formata a data e hora local atual respeitando o idioma do S.O.
pub fn format_current_datetime(locale: AppLocale) -> String {
    let now = Local::now();
    match locale {
        AppLocale::Pt => {
            let weekday = match now.weekday() {
                Weekday::Mon => "segunda-feira",
                Weekday::Tue => "terça-feira",
                Weekday::Wed => "quarta-feira",
                Weekday::Thu => "quinta-feira",
                Weekday::Fri => "sexta-feira",
                Weekday::Sat => "sábado",
                Weekday::Sun => "domingo",
            };
            let month = match now.month() {
                1 => "janeiro",
                2 => "fevereiro",
                3 => "março",
                4 => "abril",
                5 => "maio",
                6 => "junho",
                7 => "julho",
                8 => "agosto",
                9 => "setembro",
                10 => "outubro",
                11 => "novembro",
                _ => "dezembro",
            };
            format!(
                "Agora são {} ({}, {} de {} de {}).",
                now.format("%H:%M"),
                weekday,
                now.day(),
                month,
                now.year()
            )
        }
        AppLocale::En => {
            let weekday = match now.weekday() {
                Weekday::Mon => "Monday",
                Weekday::Tue => "Tuesday",
                Weekday::Wed => "Wednesday",
                Weekday::Thu => "Thursday",
                Weekday::Fri => "Friday",
                Weekday::Sat => "Saturday",
                Weekday::Sun => "Sunday",
            };
            let month = match now.month() {
                1 => "January",
                2 => "February",
                3 => "March",
                4 => "April",
                5 => "May",
                6 => "June",
                7 => "July",
                8 => "August",
                9 => "September",
                10 => "October",
                11 => "November",
                _ => "December",
            };
            format!(
                "It is {} ({}, {} {}, {}).",
                now.format("%H:%M"),
                weekday,
                month,
                now.day(),
                now.year()
            )
        }
        AppLocale::Es => {
            let weekday = match now.weekday() {
                Weekday::Mon => "lunes",
                Weekday::Tue => "martes",
                Weekday::Wed => "miércoles",
                Weekday::Thu => "jueves",
                Weekday::Fri => "viernes",
                Weekday::Sat => "sábado",
                Weekday::Sun => "domingo",
            };
            let month = match now.month() {
                1 => "enero",
                2 => "febrero",
                3 => "marzo",
                4 => "abril",
                5 => "mayo",
                6 => "junio",
                7 => "julio",
                8 => "agosto",
                9 => "septiembre",
                10 => "octubre",
                11 => "noviembre",
                _ => "diciembre",
            };
            format!(
                "Son las {} ({}, {} de {} de {}).",
                now.format("%H:%M"),
                weekday,
                now.day(),
                month,
                now.year()
            )
        }
    }
}

static DURATION_PART_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\b(\d+)\s*(horas?|hours?|hrs?|h|minutos?|minutes?|mins?|m|segundos?|seconds?|segs?|secs?|s)\b",
    )
    .unwrap()
});

static CLOCK_TIME_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(?:às|as|at|a\s+las|para(?:\s+as|\s+às|\s+las)?|pra(?:\s+as|\s+às)?)\s+(\d{1,2})(?:[:h](\d{2})|h)?(?:\s*(am|pm|da\s+manh[aã]|da\s+tarde|da\s+noite|de\s+la\s+ma[nñ]ana|de\s+la\s+tarde|de\s+la\s+noche))?\b").unwrap()
});

/// Verifica se o usuário pediu para parar ou adiar (soneca) um alarme que está tocando agora (estilo Alexa).
pub fn classify_ringing_control(lower: &str) -> Option<TimerAction> {
    let clean = lower
        .trim()
        .trim_matches(|c: char| matches!(c, '!' | '.' | '?' | ','));

    // Soneca / adiar ("soneca", "adiar", "adiar 10 minutos", "mais 5 minutos", "snooze", "posponer")
    if [
        "soneca",
        "adiar",
        "adia",
        "mais ",
        "snooze",
        "posponer",
        "pospon",
        "daqui mais",
    ]
    .iter()
    .any(|kw| clean.starts_with(kw) || clean.contains("soneca") || clean.contains("snooze"))
    {
        let dur = parse_duration_secs(clean).unwrap_or(300); // padrão Alexa: 5 min
        return Some(TimerAction::SnoozeRinging {
            duration_secs: dur.max(10),
        });
    }

    // Parar / dispensar ("parar", "para", "ok", "chega", "dispensar", "silenciar", "desligar", "stop", "dismiss")
    if matches!(
        clean,
        "parar"
            | "para"
            | "pare"
            | "ok"
            | "beleza"
            | "chega"
            | "dispensar"
            | "dispensa"
            | "silenciar"
            | "silencia"
            | "desligar"
            | "desliga"
            | "calar"
            | "cala"
            | "stop"
            | "dismiss"
            | "silence"
            | "off"
            | "detener"
            | "apagar"
            | "parar alarme"
            | "para o alarme"
            | "desliga o alarme"
            | "desligar alarme"
            | "silenciar alarme"
            | "stop alarm"
            | "dismiss alarm"
    ) {
        return Some(TimerAction::DismissRinging);
    }

    None
}

fn parse_duration_secs(lower: &str) -> Option<u64> {
    let mut total_secs: u64 = 0;
    let mut matched = false;
    for cap in DURATION_PART_RE.captures_iter(lower) {
        let val: u64 = cap.get(1)?.as_str().parse().ok()?;
        let unit = cap.get(2)?.as_str().to_lowercase();
        if unit.starts_with('h') {
            total_secs = total_secs.saturating_add(val.saturating_mul(3600));
            matched = true;
        } else if unit.starts_with('m') {
            total_secs = total_secs.saturating_add(val.saturating_mul(60));
            matched = true;
        } else if unit.starts_with('s') {
            total_secs = total_secs.saturating_add(val);
            matched = true;
        }
    }
    if lower.contains("meio minuto") || lower.contains("half a minute") || lower.contains("medio minuto") {
        total_secs = total_secs.saturating_add(30);
        matched = true;
    }
    if lower.contains("meia hora") || lower.contains("half an hour") || lower.contains("media hora") {
        total_secs = total_secs.saturating_add(1800);
        matched = true;
    }
    if !matched && (lower.contains("uma hora") || lower.contains("one hour") || lower.contains("una hora")) {
        total_secs = 3600;
        matched = true;
    }
    if !matched && (lower.contains("um minuto") || lower.contains("one minute") || lower.contains("un minuto")) {
        total_secs = 60;
        matched = true;
    }
    if matched && (lower.contains(" e meio") || lower.contains(" e meia") || lower.contains(" and a half")) {
        if lower.contains("hora") || lower.contains("hour") {
            total_secs = total_secs.saturating_add(1800);
        } else if lower.contains("min") {
            total_secs = total_secs.saturating_add(30);
        }
    }
    if matched && total_secs > 0 {
        Some(total_secs)
    } else {
        None
    }
}

/// Classifica pedidos de alarme/timer (inclui múltiplos alarmes separados por `;` e idiomas PT/EN/ES).
pub fn classify_timer_action(raw: &str, lower: &str) -> Option<TimerAction> {
    if raw.contains(';') {
        let mut batch = Vec::new();
        for seg in raw.split(';') {
            let s = seg.trim();
            if s.is_empty() {
                continue;
            }
            if let Some(act) = classify_single_timer_action(s, &s.to_lowercase()) {
                match act {
                    TimerAction::SetCountdown { .. } | TimerAction::SetClockAlarm { .. } => {
                        batch.push(act);
                    }
                    _ => {}
                }
            }
        }
        if batch.len() >= 2 {
            return Some(TimerAction::SetMany { items: batch });
        }
    }
    classify_single_timer_action(raw, lower)
}

fn classify_single_timer_action(raw: &str, lower: &str) -> Option<TimerAction> {
    let mentions_timer_word = [
        "alarme",
        "alarmes",
        "alarm",
        "alarms",
        "alarma",
        "alarmas",
        "alerta",
        "alertas",
        "alert",
        "alerts",
        "aleta",
        "aviso",
        "avisos",
        "lembrete",
        "lembretes",
        "reminder",
        "reminders",
        "recordatorio",
        "recordatorios",
        "timer",
        "timers",
        "temporizador",
        "despertador",
        "contador",
        "cronometro",
        "cronômetro",
        "contagem regressiva",
        "countdown",
    ]
    .iter()
    .any(|kw| lower.contains(kw));

    let mentions_relative_remind = [
        "me avise em",
        "me avisa em",
        "me avise daqui",
        "me avisa daqui",
        "avisar em",
        "avisar daqui",
        "me lembre em",
        "me lembra em",
        "me lembre daqui",
        "me lembra daqui",
        "lembrete em",
        "lembrete daqui",
        "lembrete para",
        "lembrete de",
        "remind me in",
        "notify me in",
        "wake me in",
        "avísame en",
        "avisame en",
        "recuérdame en",
        "recuerdame en",
    ]
    .iter()
    .any(|kw| lower.contains(kw));

    if !mentions_timer_word && !mentions_relative_remind {
        return None;
    }

    // 1. Cancelar alarme/timer (seletivo por nome ou todos)
    if [
        "cancelar",
        "cancela",
        "cancel",
        "parar",
        "para o",
        "stop",
        "desativar",
        "desativa",
        "remover",
        "remove",
        "delete",
        "clear",
        "apagar",
        "apaga",
        "encerrar",
        "encerra",
        "limpar",
        "borrar",
        "quitar",
    ]
    .iter()
    .any(|v| lower.contains(v))
    {
        if lower.contains("todos")
            || lower.contains("tudo")
            || lower.contains("all")
            || lower.contains("todas")
        {
            return Some(TimerAction::CancelAll);
        }
        let query = extract_cancel_query(raw);
        if query.is_empty() {
            return Some(TimerAction::CancelAll);
        }
        return Some(TimerAction::CancelMatching { query });
    }

    // 2. Listar ou checar tempo restante
    if [
        "quais alarmes",
        "meus alarmes",
        "listar alarmes",
        "quais timers",
        "meus timers",
        "listar timers",
        "quanto tempo falta",
        "quanto falta",
        "status do alarme",
        "alarmes ativos",
        "timers ativos",
        "contadores ativos",
        "active alarms",
        "active timers",
        "list alarms",
        "list timers",
        "my alarms",
        "my timers",
        "how much time left",
        "mis alarmas",
        "alarmas activas",
        "listar alarmas",
        "cuánto falta",
        "cuanto falta",
    ]
    .iter()
    .any(|v| lower.contains(v))
    {
        return Some(TimerAction::ListTimers);
    }

    // 3. Duração relativa ("10 minutos", "1 hora e 30 minutos", "45s", "meio minuto", "meia hora")
    let parsed_dur = parse_duration_secs(lower);
    let looks_like_clock_alarm = CLOCK_TIME_RE.captures(lower).is_some_and(|c| {
        // Exige separador de horário (`:`, `h`) OU período (`da manhã/tarde/noite`, `am/pm`)
        // para não confundir "para 2 minutos" com relógio!
        c.get(2).is_some()
            || c.get(3).is_some()
            || c.get(0).is_some_and(|m| m.as_str().to_lowercase().contains('h'))
    });
    if let Some(total_secs) = parsed_dur {
        if !(looks_like_clock_alarm
            && !lower.contains("min")
            && !lower.contains("seg")
            && !lower.contains("sec")
            && !lower.contains("hora")
            && !lower.contains("hour"))
        {
            let label = extract_timer_label(raw);
            return Some(TimerAction::SetCountdown {
                duration_secs: total_secs,
                label,
            });
        }
    }

    // 4. Alarme de horário fixo ("alarme às 17:30", "alarme às 8 da noite", "alarm at 7:30 pm")
    if let Some(cap) = CLOCK_TIME_RE.captures(lower) {
        let has_clock_marker = cap.get(2).is_some()
            || cap.get(3).is_some()
            || cap.get(0).is_some_and(|m| m.as_str().to_lowercase().contains('h'));
        if has_clock_marker {
            let mut hour: u32 = cap.get(1)?.as_str().parse().ok()?;
            let minute: u32 = cap
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(0);
            if let Some(period_m) = cap.get(3) {
                let p = period_m.as_str().to_lowercase();
                if (p == "pm" || p.contains("tarde") || p.contains("noite") || p.contains("noche"))
                    && hour >= 1
                    && hour < 12
                {
                    hour += 12;
                } else if (p == "am" || p.contains("manh") || p.contains("mañ") || p.contains("man"))
                    && hour == 12
                {
                    hour = 0;
                }
            }
            if hour < 24 && minute < 60 {
                let label = extract_timer_label(raw);
                return Some(TimerAction::SetClockAlarm {
                    hour,
                    minute,
                    label,
                });
            }
        }
    }

    None
}

fn extract_cancel_query(raw: &str) -> String {
    static CANCEL_NOISE_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(
            r"(?i)\b(cancelar|cancela|cancel|parar|para|stop|desativar|desativa|remover|remove|delete|clear|apagar|apaga|encerrar|encerra|limpar|borrar|quitar|o|a|os|as|um|uma|the|my|meus|minhas|mis|do|da|de|del|of|for|alarme|alarmes|alarm|alarms|alarma|alarmas|alerta|alertas|alert|alerts|aleta|aviso|avisos|lembrete|lembretes|reminder|reminders|recordatorio|recordatorios|timer|timers|temporizador|despertador|contador|cronometro|cronômetro|ativo|ativos|active|por|favor|please)\b",
        )
        .unwrap()
    });
    CANCEL_NOISE_RE
        .replace_all(raw, " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, ':' | '-' | ',' | '.' | '!' | '?'))
        .trim()
        .to_string()
}

fn extract_timer_label(raw: &str) -> String {
    static NATURAL_DUR_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(
            r"(?i)\b(meio\s+minuto|meia\s+hora|uma\s+hora|um\s+minuto|half\s+a\s+minute|half\s+an\s+hour|one\s+hour|one\s+minute|medio\s+minuto|media\s+hora|una\s+hora|un\s+minuto|e\s+meio|e\s+meia|and\s+a\s+half)\b",
        )
        .unwrap()
    });
    let cleaned = DURATION_PART_RE.replace_all(raw, " ");
    let cleaned = CLOCK_TIME_RE.replace_all(&cleaned, " ");
    let cleaned = NATURAL_DUR_RE.replace_all(&cleaned, " ");
    static NOISE_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(
            r"(?i)\b(agendar|agende|agenda|criar|crie|cria|colocar|coloca|coloque|definir|defina|marcar|marque|ativar|ativa|ative|iniciar|inicia|inicie|configurar|configure|programar|programe|botar|bota|set|create|start|add|schedule|pon|poner|crear|programa|um|uma|o|a|an|the|un|una|alarme|alarmes|alarm|alarms|alarma|alarmas|alerta|alertas|alert|alerts|aleta|aviso|avisos|lembrete|lembretes|reminder|reminders|recordatorio|recordatorios|timer|timers|temporizador|despertador|contador|cronometro|cronômetro|contagem|regressiva|countdown|me|avise|avisa|avisar|lembre|lembra|remind|notify|wake|avísame|avisame|recuérdame|recuerdame|daqui|em|in|en|de|for|to|para|pra|por|favor|please|com|with|con|nome|titulo|título|chamado|called|sobre|about|e|and|y|às|as|at|las)\b",
        )
        .unwrap()
    });
    let stripped = NOISE_RE.replace_all(&cleaned, " ");
    let compact: String = stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, ':' | '-' | ',' | '.' | '!' | '?'))
        .trim()
        .to_string();
    if compact.len() >= 2 {
        let mut chars = compact.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    } else {
        String::new()
    }
}

#[cfg(not(test))]
fn run_sound_cmd(
    active_child: &Arc<Mutex<Option<Child>>>,
    program: &str,
    args: &[&str],
) -> bool {
    let Ok(child) = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    {
        if let Ok(mut guard) = active_child.lock() {
            if let Some(mut prev) = guard.replace(child) {
                let _ = prev.kill();
                let _ = prev.wait();
            }
        }
    }
    // Aguarda término sem segurar o mutex durante toda a reprodução para permitir kill imediato.
    loop {
        let done = {
            let Ok(mut guard) = active_child.lock() else {
                return true;
            };
            match guard.as_mut() {
                None => return true,
                Some(c) => match c.try_wait() {
                    Ok(Some(status)) => {
                        guard.take();
                        Some(status.success())
                    }
                    Ok(None) => None,
                    Err(_) => {
                        guard.take();
                        Some(false)
                    }
                },
            }
        };
        if let Some(ok) = done {
            return ok;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

#[cfg(not(test))]
fn play_os_alarm_sound_blocking(active_child: &Arc<Mutex<Option<Child>>>) {
    #[cfg(target_os = "linux")]
    {
        for sound in [
            "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga",
            "/usr/share/sounds/freedesktop/stereo/complete.oga",
            "/usr/share/sounds/freedesktop/stereo/bell.oga",
        ] {
            if Path::new(sound).exists() {
                // PipeWire nativo (/usr/bin/pw-play) primeiro — funciona mesmo via .desktop sem Homebrew no PATH.
                if run_sound_cmd(active_child, "pw-play", &[sound]) {
                    return;
                }
                if run_sound_cmd(active_child, "paplay", &[sound]) {
                    return;
                }
            }
        }
        let _ = run_sound_cmd(active_child, "canberra-gtk-play", &["-i", "alarm-clock-elapsed"]);
    }
    #[cfg(target_os = "windows")]
    {
        let _ = run_sound_cmd(
            active_child,
            "powershell",
            &[
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "[console]::beep(523,140); [console]::beep(659,140); [console]::beep(784,140); [console]::beep(1046,260)",
            ],
        );
    }
    #[cfg(target_os = "macos")]
    {
        if !run_sound_cmd(active_child, "afplay", &["/System/Library/Sounds/Glass.aiff"]) {
            let _ = run_sound_cmd(active_child, "afplay", &["/System/Library/Sounds/Ping.aiff"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_countdown_alarms_in_pt_en_es_and_batch() {
        assert_eq!(
            classify_timer_action(
                "crie um alerta para 2 minutos",
                "crie um alerta para 2 minutos",
            ),
            Some(TimerAction::SetCountdown {
                duration_secs: 120,
                label: String::new(),
            })
        );

        assert_eq!(
            classify_timer_action(
                "agendar um alarme para 10 minutos",
                "agendar um alarme para 10 minutos",
            ),
            Some(TimerAction::SetCountdown {
                duration_secs: 600,
                label: String::new(),
            })
        );

        assert_eq!(
            classify_timer_action(
                "set an alarm for 5 minutes coffee",
                "set an alarm for 5 minutes coffee",
            ),
            Some(TimerAction::SetCountdown {
                duration_secs: 300,
                label: "Coffee".to_string(),
            })
        );

        assert_eq!(
            classify_timer_action(
                "pon una alarma de 2 minutos té",
                "pon una alarma de 2 minutos té",
            ),
            Some(TimerAction::SetCountdown {
                duration_secs: 120,
                label: "Té".to_string(),
            })
        );

        let batch = classify_timer_action(
            "alarme 5 min café; alarme 10 min reunião; alarme 15 min deploy",
            "alarme 5 min café; alarme 10 min reunião; alarme 15 min deploy",
        );
        assert!(matches!(batch, Some(TimerAction::SetMany { items }) if items.len() == 3));
    }

    #[test]
    fn parses_selective_cancel_and_cancel_all() {
        assert_eq!(
            classify_timer_action("cancelar alarme do café", "cancelar alarme do café"),
            Some(TimerAction::CancelMatching {
                query: "café".to_string()
            })
        );
        assert_eq!(
            classify_timer_action("cancelar todos os alarmes", "cancelar todos os alarmes"),
            Some(TimerAction::CancelAll)
        );
        assert_eq!(
            classify_timer_action("cancel alarm meeting", "cancel alarm meeting"),
            Some(TimerAction::CancelMatching {
                query: "meeting".to_string()
            })
        );
    }

    #[test]
    fn formats_datetime_and_durations_per_os_locale() {
        assert_eq!(format_duration_localized(600, AppLocale::Pt), "10 minutos");
        assert_eq!(format_duration_localized(600, AppLocale::En), "10 minutes");
        assert_eq!(format_duration_localized(3665, AppLocale::Es), "1 hora y 1 minuto y 5 segundos");
        assert!(format_current_datetime(AppLocale::Pt).starts_with("Agora são "));
        assert!(format_current_datetime(AppLocale::En).starts_with("It is "));
        assert!(format_current_datetime(AppLocale::Es).starts_with("Son las "));
    }

    #[test]
    fn parses_alexa_natural_phrases_and_ringing_controls() {
        assert_eq!(
            classify_timer_action("alarme às 8 da noite jantar", "alarme às 8 da noite jantar"),
            Some(TimerAction::SetClockAlarm {
                hour: 20,
                minute: 0,
                label: "Jantar".to_string(),
            })
        );
        assert_eq!(
            classify_timer_action("timer de meio minuto", "timer de meio minuto"),
            Some(TimerAction::SetCountdown {
                duration_secs: 30,
                label: String::new(),
            })
        );
        assert_eq!(
            classify_timer_action("alarme de 1 minuto e meio café", "alarme de 1 minuto e meio café"),
            Some(TimerAction::SetCountdown {
                duration_secs: 90,
                label: "Café".to_string(),
            })
        );
        assert_eq!(classify_ringing_control("parar"), Some(TimerAction::DismissRinging));
        assert_eq!(classify_ringing_control("stop"), Some(TimerAction::DismissRinging));
        assert_eq!(
            classify_ringing_control("soneca"),
            Some(TimerAction::SnoozeRinging { duration_secs: 300 })
        );
        assert_eq!(
            classify_ringing_control("adiar 10 minutos"),
            Some(TimerAction::SnoozeRinging { duration_secs: 600 })
        );
    }

    #[tokio::test]
    async fn supports_many_concurrent_timers_and_persists_to_disk() {
        let dir = tempdir().unwrap();
        let mgr = TimerManager::with_data_dir(dir.path());
        for i in 1..=6 {
            mgr.schedule(60 * i, format!("Alarme {}", i), AppLocale::Pt, |_, _| {});
        }
        assert_eq!(mgr.list_active().len(), 6);
        let removed = mgr.cancel_matching("Alarme 3");
        assert_eq!(removed.len(), 1);
        assert_eq!(mgr.list_active().len(), 5);
        assert!(dir.path().join("timers/alarms.json").exists());
        mgr.cancel_all();
        assert!(mgr.list_active().is_empty());
    }

    #[tokio::test]
    async fn fires_alarm_into_ringing_queue_and_dismisses_cleanly() {
        let dir = tempdir().unwrap();
        let mgr = TimerManager::with_data_dir(dir.path());
        let fired = Arc::new(Mutex::new(false));
        let fired_cb = fired.clone();
        mgr.schedule(1, "Café".to_string(), AppLocale::Pt, move |ev, _| {
            assert_eq!(ev.label, "Café");
            *fired_cb.lock().unwrap() = true;
        });
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(*fired.lock().unwrap());
        assert!(mgr.has_ringing());
        assert_eq!(mgr.list_ringing().len(), 1);
        let dismissed = mgr.dismiss_ringing(None);
        assert_eq!(dismissed.len(), 1);
        assert!(!mgr.has_ringing());
    }
}
