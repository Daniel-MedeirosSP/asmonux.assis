//! Conector de Calendário e Compromissos do Asmonux.Assis.
//! - Abre o calendário nativo do sistema (GNOME Calendar no Linux com `--date`, Calendar no macOS, Windows).
//! - Interpreta compromissos em português natural ("adicionar compromisso Reunião amanhã às 14h",
//!   "agendar dentista dia 28/12 às 10:30", "marcar deploy sexta às 09:00").
//! - Persiste em `~/.asmonux.assis/calendar/events.json` + arquivos RFC 5545 `.ics` e sincroniza
//!   com o calendário local do GNOME/Evolution (`~/.local/share/evolution/calendar/system/calendar.ics`).

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Utc, Weekday};
#[cfg(all(target_os = "macos", not(test)))]
use chrono::Timelike;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use uuid::Uuid;

use super::app_catalog::open_installed_app;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CalendarAction {
    OpenCalendar { date: Option<String> },
    AddEvent { raw_text: String },
    ListEvents,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    /// ISO local `YYYY-MM-DDTHH:MM:SS`
    pub start_iso: String,
    pub end_iso: String,
    pub ics_path: String,
    pub synced_to_os_calendar: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEventSpec {
    pub title: String,
    pub start: NaiveDateTime,
    pub duration_minutes: i64,
}

/// Abre o aplicativo de calendário nativo do sistema (opcionalmente posicionado em uma data `YYYY-MM-DD`).
pub fn open_system_calendar(date_iso: Option<&str>) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        for bin in ["gnome-calendar", "gsimplecal", "kalendar", "korganizer"] {
            let mut cmd = Command::new(bin);
            if bin == "gnome-calendar" {
                if let Some(d) = date_iso {
                    cmd.args(["--date", d]);
                }
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if cmd.spawn().is_ok() {
                return Ok(match date_iso {
                    Some(d) => format!("Abrindo Calendário na data {}.", d),
                    None => "Abrindo Calendário.".to_string(),
                });
            }
        }
        if let Some(name) = open_installed_app("calendar")? {
            return Ok(format!("Abrindo {}.", name));
        }
        Err("Nenhum aplicativo de calendário encontrado no sistema.".to_string())
    }

    #[cfg(target_os = "macos")]
    {
        let _ = date_iso;
        if let Some(name) = open_installed_app("Calendar")? {
            return Ok(format!("Abrindo {}.", name));
        }
        Command::new("open")
            .args(["-a", "Calendar"])
            .spawn()
            .map_err(|e| format!("Falha ao abrir Calendário: {}", e))?;
        Ok("Abrindo Calendário.".to_string())
    }

    #[cfg(target_os = "windows")]
    {
        let _ = date_iso;
        if let Ok(Some(name)) = open_installed_app("Calendário") {
            return Ok(format!("Abrindo {}.", name));
        }
        Command::new("cmd")
            .args(["/C", "start", "", "outlookcal:"])
            .spawn()
            .map_err(|e| format!("Falha ao abrir Calendário: {}", e))?;
        Ok("Abrindo Calendário do Windows.".to_string())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = date_iso;
        Err("Abertura do calendário nativo ainda não implementada no mobile.".to_string())
    }
}

/// Cria, salva (JSON + `.ics`) e sincroniza no calendário do sistema um compromisso a partir de texto livre.
pub fn add_calendar_event(raw_text: &str, data_dir: &Path) -> Result<CalendarEvent, String> {
    let now = Local::now().naive_local();
    let spec = parse_calendar_event_text(raw_text, now)
        .ok_or_else(|| "Informe o título do compromisso (ex.: \"adicionar compromisso Reunião amanhã às 14h\").".to_string())?;
    save_calendar_event(spec, data_dir)
}

pub fn save_calendar_event(spec: ParsedEventSpec, data_dir: &Path) -> Result<CalendarEvent, String> {
    let cal_dir = data_dir.join("calendar");
    fs::create_dir_all(&cal_dir).map_err(|e| e.to_string())?;

    let id = Uuid::new_v4().to_string();
    let end = spec.start + Duration::minutes(spec.duration_minutes.max(15));
    let vevent = build_vevent_block(&id, &spec.title, spec.start, end);
    let ics_content = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Asmonux.Assis//Calendar//PT\r\nCALSCALE:GREGORIAN\r\n{}END:VCALENDAR\r\n",
        vevent
    );

    let ics_path = cal_dir.join(format!("{}.ics", id));
    fs::write(&ics_path, &ics_content).map_err(|e| e.to_string())?;

    let synced = sync_vevent_to_os_calendar(&spec.title, spec.start, end, &vevent, &ics_path);

    let event = CalendarEvent {
        id,
        title: spec.title,
        start_iso: spec.start.format("%Y-%m-%dT%H:%M:%S").to_string(),
        end_iso: end.format("%Y-%m-%dT%H:%M:%S").to_string(),
        ics_path: ics_path.display().to_string(),
        synced_to_os_calendar: synced,
    };

    let json_path = cal_dir.join("events.json");
    let mut events = load_stored_events(&json_path);
    events.push(event.clone());
    events.sort_by(|a, b| a.start_iso.cmp(&b.start_iso));
    let serialized = serde_json::to_string_pretty(&events).map_err(|e| e.to_string())?;
    fs::write(&json_path, serialized).map_err(|e| e.to_string())?;

    Ok(event)
}

/// Lista os compromissos salvos pelo Asmonux.Assis (mais eventos encontrados no GNOME Calendar local, se houver).
pub fn list_calendar_events(data_dir: &Path) -> Vec<CalendarEvent> {
    let json_path = data_dir.join("calendar").join("events.json");
    let mut events = load_stored_events(&json_path);

    #[cfg(target_os = "linux")]
    {
        for evo_ev in read_evolution_calendar_events() {
            if !events.iter().any(|e| e.id == evo_ev.id || (e.title == evo_ev.title && e.start_iso == evo_ev.start_iso)) {
                events.push(evo_ev);
            }
        }
    }

    events.sort_by(|a, b| a.start_iso.cmp(&b.start_iso));
    events
}

/// Executa uma ação de calendário a partir do roteador de intenções e devolve resposta pronta ao usuário.
pub fn execute_calendar_action(action: &CalendarAction, data_dir: &Path) -> Result<String, String> {
    match action {
        CalendarAction::OpenCalendar { date } => open_system_calendar(date.as_deref()),
        CalendarAction::AddEvent { raw_text } => {
            let ev = add_calendar_event(raw_text, data_dir)?;
            let dt = NaiveDateTime::parse_from_str(&ev.start_iso, "%Y-%m-%dT%H:%M:%S")
                .map(|d| d.format("%d/%m/%Y às %H:%M").to_string())
                .unwrap_or_else(|_| ev.start_iso.clone());
            let sync_note = if ev.synced_to_os_calendar {
                " e sincronizado com o Calendário do sistema"
            } else {
                ""
            };
            Ok(format!(
                "Compromisso \"{}\" agendado para {}{} (arquivo .ics salvo em {}).",
                ev.title, dt, sync_note, ev.ics_path
            ))
        }
        CalendarAction::ListEvents => {
            let events = list_calendar_events(data_dir);
            if events.is_empty() {
                return Ok("Nenhum compromisso salvo ainda. Diga por exemplo: \"adicionar compromisso Reunião amanhã às 14h\" ou \"abrir calendário\".".to_string());
            }
            let lines: Vec<String> = events
                .iter()
                .take(12)
                .map(|e| {
                    let dt = NaiveDateTime::parse_from_str(&e.start_iso, "%Y-%m-%dT%H:%M:%S")
                        .map(|d| d.format("%d/%m/%Y %H:%M").to_string())
                        .unwrap_or_else(|_| e.start_iso.clone());
                    format!("• {} — {}", dt, e.title)
                })
                .collect();
            Ok(format!("Compromissos na agenda ({}):\n{}", events.len(), lines.join("\n")))
        }
    }
}

fn load_stored_events(json_path: &Path) -> Vec<CalendarEvent> {
    fs::read_to_string(json_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<CalendarEvent>>(&raw).ok())
        .unwrap_or_default()
}

fn build_vevent_block(uid: &str, title: &str, start: NaiveDateTime, end: NaiveDateTime) -> String {
    let dtstamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let dtstart = start.format("%Y%m%dT%H%M%S");
    let dtend = end.format("%Y%m%dT%H%M%S");
    let safe_title = title
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', " ");
    format!(
        "BEGIN:VEVENT\r\nUID:{}@asmonux.assis\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:{}\r\nCREATED:{}\r\nLAST-MODIFIED:{}\r\nEND:VEVENT\r\n",
        uid, dtstamp, dtstart, dtend, safe_title, dtstamp, dtstamp
    )
}

fn sync_vevent_to_os_calendar(
    title: &str,
    start: NaiveDateTime,
    end: NaiveDateTime,
    vevent: &str,
    _ics_path: &Path,
) -> bool {
    #[cfg(all(target_os = "linux", not(test)))]
    {
        let _ = (title, start, end);
        // 1. Via Evolution Data Server (D-Bus): atualiza o GNOME Calendar e o calendário da barra superior
        //    AO VIVO em tempo real (sem precisar reiniciar o GNOME Calendar!).
        if sync_vevent_via_eds_dbus(vevent) {
            return true;
        }
        // 2. Fallback direto no arquivo calendar.ics do Evolution caso o serviço D-Bus não esteja ativo.
        if let Some(home) = dirs::home_dir() {
            let evo_path = home.join(".local/share/evolution/calendar/system/calendar.ics");
            if evo_path.is_file() {
                if let Ok(existing) = fs::read_to_string(&evo_path) {
                    if let Some(pos) = existing.rfind("END:VCALENDAR") {
                        let mut updated = String::with_capacity(existing.len() + vevent.len() + 16);
                        updated.push_str(&existing[..pos]);
                        if !updated.ends_with('\n') {
                            updated.push_str("\r\n");
                        }
                        updated.push_str(vevent);
                        updated.push_str(&existing[pos..]);
                        let tmp = evo_path.with_extension("ics.tmp");
                        if fs::write(&tmp, &updated).is_ok() && fs::rename(&tmp, &evo_path).is_ok() {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    #[cfg(all(target_os = "windows", not(test)))]
    {
        let _ = vevent;
        // 1. Tenta inserir diretamente via Outlook COM (silencioso, sem diálogo);
        // 2. Fallback: abre o arquivo .ics no aplicativo de Calendário/New Outlook/Thunderbird padrão do Windows.
        let t_ps = title.replace('\'', "''");
        let start_iso = start.format("%Y-%m-%d %H:%M:%S").to_string();
        let dur_mins = (end - start).num_minutes().max(15);
        let ics_ps = _ics_path.display().to_string().replace('\'', "''");
        let ps = format!(
            "try {{ \
               $ol = New-Object -ComObject Outlook.Application; \
               $appt = $ol.CreateItem(1); \
               $appt.Subject = '{t_ps}'; \
               $appt.Start = [DateTime]::ParseExact('{start_iso}', 'yyyy-MM-dd HH:mm:ss', $null); \
               $appt.Duration = {dur_mins}; \
               $appt.Save(); \
               exit 0 \
             }} catch {{ \
               Start-Process -FilePath '{ics_ps}'; \
               exit 0 \
             }}"
        );
        Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }

    #[cfg(all(target_os = "macos", not(test)))]
    {
        let _ = vevent;
        // 1. Insere diretamente no Apple Calendar via AppleScript independente do idioma do macOS;
        // 2. Fallback: abre o arquivo .ics se a permissão de Automação ainda não foi concedida.
        let safe_title = title.replace('\\', "\\\\").replace('"', "'");
        let s_secs = start.hour() * 3600 + start.minute() * 60 + start.second();
        let e_secs = end.hour() * 3600 + end.minute() * 60 + end.second();
        let script = format!(
            "set sDate to current date\n\
             set year of sDate to {sy}\n\
             set month of sDate to {sm}\n\
             set day of sDate to {sd}\n\
             set time of sDate to {ss}\n\
             set eDate to current date\n\
             set year of eDate to {ey}\n\
             set month of eDate to {em}\n\
             set day of eDate to {ed}\n\
             set time of eDate to {es}\n\
             tell application \"Calendar\"\n\
               set targetCal to first calendar whose writable is true\n\
               tell targetCal\n\
                 make new event at end with properties {{summary:\"{safe_title}\", start date:sDate, end date:eDate}}\n\
               end tell\n\
             end tell",
            sy = start.year(),
            sm = start.month(),
            sd = start.day(),
            ss = s_secs,
            ey = end.year(),
            em = end.month(),
            ed = end.day(),
            es = e_secs,
        );
        let ok = Command::new("osascript")
            .args(["-e", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return true;
        }
        Command::new("open")
            .arg(_ics_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }

    #[cfg(any(
        all(not(target_os = "linux"), not(target_os = "windows"), not(target_os = "macos")),
        test
    ))]
    {
        let _ = (title, start, end, vevent);
        false
    }
}

#[cfg(all(target_os = "linux", not(test)))]
fn sync_vevent_via_eds_dbus(vevent: &str) -> bool {
    let Ok(open_out) = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.evolution.dataserver.Calendar8",
            "--object-path",
            "/org/gnome/evolution/dataserver/CalendarFactory",
            "--method",
            "org.gnome.evolution.dataserver.CalendarFactory.OpenCalendar",
            "system-calendar",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !open_out.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&open_out.stdout);
    // Formato: ('/org/gnome/evolution/dataserver/Subprocess/6734/2', 'org.gnome.evolution.dataserver.Calendar8')
    let parts: Vec<&str> = stdout.split('\'').collect();
    if parts.len() < 4 {
        return false;
    }
    let obj_path = parts[1];
    let bus_name = parts[3];
    let escaped = vevent
        .replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('\r', "\\r")
        .replace('\n', "\\n");
    let array_arg = format!("['{}']", escaped);
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            bus_name,
            "--object-path",
            obj_path,
            "--method",
            "org.gnome.evolution.dataserver.Calendar.CreateObjects",
            &array_arg,
            "0",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn read_evolution_calendar_events() -> Vec<CalendarEvent> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let evo_path = home.join(".local/share/evolution/calendar/system/calendar.ics");
    let Ok(raw) = fs::read_to_string(&evo_path) else {
        return Vec::new();
    };
    let mut events = Vec::new();
    let mut in_event = false;
    let mut uid = String::new();
    let mut summary = String::new();
    let mut dtstart = String::new();
    let mut dtend = String::new();

    for line in raw.lines() {
        let l = line.trim();
        if l == "BEGIN:VEVENT" {
            in_event = true;
            uid.clear();
            summary.clear();
            dtstart.clear();
            dtend.clear();
        } else if l == "END:VEVENT" && in_event {
            in_event = false;
            if !summary.is_empty() && !dtstart.is_empty() {
                let start_iso = parse_ics_datetime(&dtstart).unwrap_or_else(|| dtstart.clone());
                let end_iso = parse_ics_datetime(&dtend).unwrap_or_else(|| start_iso.clone());
                events.push(CalendarEvent {
                    id: if uid.is_empty() { Uuid::new_v4().to_string() } else { uid.clone() },
                    title: summary.clone(),
                    start_iso,
                    end_iso,
                    ics_path: evo_path.display().to_string(),
                    synced_to_os_calendar: true,
                });
            }
        } else if in_event {
            if let Some(v) = l.strip_prefix("UID:") {
                uid = v.trim().to_string();
            } else if let Some(v) = l.strip_prefix("SUMMARY:") {
                summary = v.trim().to_string();
            } else if let Some((_, v)) = l.split_once(':') {
                if l.starts_with("DTSTART") {
                    dtstart = v.trim().to_string();
                } else if l.starts_with("DTEND") {
                    dtend = v.trim().to_string();
                }
            }
        }
    }
    events
}

#[cfg(target_os = "linux")]
fn parse_ics_datetime(raw: &str) -> Option<String> {
    let clean = raw.trim_end_matches('Z');
    if let Ok(dt) = NaiveDateTime::parse_from_str(clean, "%Y%m%dT%H%M%S") {
        return Some(dt.format("%Y-%m-%dT%H:%M:%S").to_string());
    }
    if let Ok(d) = NaiveDate::parse_from_str(clean, "%Y%m%d") {
        return Some(format!("{}T09:00:00", d.format("%Y-%m-%d")));
    }
    None
}

// --------------------------------------------------------------------------- Portuguese parser

/// Extrai título, data e hora de pedidos naturais em português:
/// - "adicionar compromisso Reunião de sprint amanhã às 14h30"
/// - "agendar dentista dia 28/12 às 10:00"
/// - "marcar deploy sexta às 9h"
pub fn parse_calendar_event_text(raw: &str, now: NaiveDateTime) -> Option<ParsedEventSpec> {
    let mut s = raw.trim().trim_end_matches(['.', '!', '?']).trim().to_string();
    let lower_orig = s.to_lowercase();

    // Remove prefixos e trechos genéricos de agendamento (PT/EN/ES)
    const PREFIXES: &[&str] = &[
        "por favor ",
        "pode ",
        "poderia ",
        "quero ",
        "gostaria de ",
        "eu quero ",
        "preciso ",
        "adicionar um compromisso ",
        "adicione um compromisso ",
        "adiciona um compromisso ",
        "incluir um compromisso ",
        "inclua um compromisso ",
        "colocar um compromisso ",
        "coloque um compromisso ",
        "adicionar um evento ",
        "adicione um evento ",
        "adiciona um evento ",
        "incluir um evento ",
        "inclua um evento ",
        "colocar um evento ",
        "coloque um evento ",
        "adicionar compromisso no calendario ",
        "adicionar compromisso no calendário ",
        "adicionar evento no calendario ",
        "adicionar evento no calendário ",
        "adicionar compromisso na agenda ",
        "adicionar no calendario ",
        "adicionar no calendário ",
        "adicionar na agenda ",
        "adicionar compromisso ",
        "adicionar evento ",
        "adicione compromisso ",
        "adicione evento ",
        "adiciona compromisso ",
        "incluir compromisso ",
        "incluir evento ",
        "criar um compromisso ",
        "criar um evento ",
        "criar compromisso no calendario ",
        "criar compromisso no calendário ",
        "criar compromisso ",
        "criar evento ",
        "novo compromisso ",
        "novo evento ",
        "agendar um compromisso ",
        "agendar um evento ",
        "agendar compromisso ",
        "agendar evento ",
        "agendar na agenda ",
        "agendar no calendario ",
        "agendar no calendário ",
        "agendar ",
        "marcar um compromisso ",
        "marcar um evento ",
        "marcar compromisso ",
        "marcar evento ",
        "marcar na agenda ",
        "marcar no calendario ",
        "marcar no calendário ",
        "marcar ",
        "add an event ",
        "add event ",
        "add appointment ",
        "schedule an event ",
        "schedule ",
        "añadir un evento ",
        "agregar un evento ",
        "lembrete ",
    ];
    let mut work = s.clone();
    loop {
        let wl = work.to_lowercase();
        let mut stripped = false;
        for p in PREFIXES {
            if wl.starts_with(p) {
                work = work[p.len()..].trim().to_string();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    // Remove frases de destino ("na minha agenda", "em minha agenda", "naminha agenda", "no meu calendário") em qualquer posição
    if let Ok(re_dest) = regex::Regex::new(
        r"(?i)\b(?:na\s+minha\s+agenda|em\s+minha\s+agenda|naminha\s+agenda|na\s+agenda|no\s+meu\s+calend[aá]rio|em\s+meu\s+calend[aá]rio|no\s+calend[aá]rio|to\s+my\s+calendar|on\s+my\s+calendar|in\s+my\s+calendar|en\s+mi\s+agenda|en\s+mi\s+calendario)\b",
    ) {
        work = re_dest.replace_all(&work, " ").to_string();
    }
    if work.is_empty() && lower_orig.is_empty() {
        return None;
    }

    let today = now.date();
    let mut chosen_date: Option<NaiveDate> = None;
    let mut chosen_time: Option<NaiveTime> = None;

    // 1. Extrai horário (ex.: "às 14h30", "as 14:30", "as 12:00am", "as 12:00 am", "3pm", "8 da noite")
    if let Some((t, range)) = extract_time(&work) {
        chosen_time = Some(t);
        work.replace_range(range, " ");
    }

    // 2. Extrai data explícita (YYYY-MM-DD ou DD/MM[/YYYY]) ou relativa ("hoje", "amanhã", dia da semana)
    if let Some((d, range)) = extract_date(&work, today) {
        chosen_date = Some(d);
        work.replace_range(range, " ");
    }

    // Limpa preposições soltas ("dia", "para", "às", "as", "em", "na", "no", "de") nas bordas
    let mut title = work.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let before = title.clone();
        let tl = title.to_lowercase();
        for lead in ["de ", "para ", "pra ", "no ", "na ", "em ", "dia ", "às ", "as ", "- ", ": "] {
            if tl.starts_with(lead) {
                title = title[lead.len()..].trim().to_string();
                break;
            }
        }
        let tl2 = title.to_lowercase();
        for trail in [" para", " pra", " no", " na", " em", " dia", " às", " as", " -", " :"] {
            if tl2.ends_with(trail) {
                title = title[..title.len() - trail.len()].trim().to_string();
                break;
            }
        }
        if title == before {
            break;
        }
    }

    // Se o usuário só informou data/hora sem um nome específico (ex.: "adicione um compromisso dia 26/12/2026 as 12:00am"),
    // usa título padrão "Compromisso" em vez de falhar!
    let tl_final = title.to_lowercase();
    if title.is_empty()
        || matches!(
            tl_final.as_str(),
            "no" | "na" | "em" | "de" | "dia" | "as" | "às" | "am" | "pm"
        )
    {
        if chosen_date.is_some() || chosen_time.is_some() {
            title = "Compromisso".to_string();
        } else {
            s = work.trim().to_string();
            if s.is_empty() {
                return None;
            }
            title = s;
        }
    }

    let date = chosen_date.unwrap_or(today);
    let time = chosen_time.unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let start = NaiveDateTime::new(date, time);

    Some(ParsedEventSpec {
        title,
        start,
        duration_minutes: 60,
    })
}

fn extract_time(text: &str) -> Option<(NaiveTime, std::ops::Range<usize>)> {
    // Suporta: "às 14h30", "as 14:30", "14h", "09:15", "as 12:00am", "12:00 am", "3pm", "8 da noite", "3 da tarde"
    let re = regex::Regex::new(
        r"(?i)(?:\b(?:às|as|at|a\s+las|a)\s+)?\b([01]?\d|2[0-3])(?:[:h]([0-5]\d)|h)?\s*(am|pm|da\s+manh[aã]|da\s+tarde|da\s+noite)?\b",
    )
    .ok()?;
    for caps in re.captures_iter(text) {
        let has_min = caps.get(2).is_some();
        let has_period = caps.get(3).is_some();
        let full = caps.get(0)?;
        let full_str = full.as_str().to_lowercase();
        let has_h = full_str.contains('h');
        let has_colon = full_str.contains(':');
        // Exige marcador real de horário (':', 'h' ou período am/pm/da tarde/da noite) para não capturar o dia "26"!
        if !has_min && !has_period && !has_h && !has_colon {
            continue;
        }
        let mut hour: u32 = caps.get(1)?.as_str().parse().ok()?;
        let min: u32 = caps
            .get(2)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0);
        if let Some(period_m) = caps.get(3) {
            let p = period_m.as_str().to_lowercase();
            if (p == "pm" || p.contains("tarde") || p.contains("noite")) && hour >= 1 && hour < 12 {
                hour += 12;
            } else if (p == "am" || p.contains("manh")) && hour == 12 {
                hour = 0;
            }
        }
        if let Some(time) = NaiveTime::from_hms_opt(hour, min, 0) {
            return Some((time, full.start()..full.end()));
        }
    }
    None
}

fn extract_date(text: &str, today: NaiveDate) -> Option<(NaiveDate, std::ops::Range<usize>)> {
    // ISO YYYY-MM-DD
    if let Ok(re_iso) = regex::Regex::new(r"(?i)(?:\b(?:dia|em|para)\s+)?\b(\d{4})-(\d{2})-(\d{2})\b") {
        if let Some(caps) = re_iso.captures(text) {
            let y: i32 = caps[1].parse().ok()?;
            let m: u32 = caps[2].parse().ok()?;
            let d: u32 = caps[3].parse().ok()?;
            if let Some(nd) = NaiveDate::from_ymd_opt(y, m, d) {
                let full = caps.get(0)?;
                return Some((nd, full.start()..full.end()));
            }
        }
    }
    // BR DD/MM ou DD/MM/YYYY
    if let Ok(re_br) = regex::Regex::new(r"(?i)(?:\b(?:dia|em|para)\s+)?\b(\d{1,2})/(\d{1,2})(?:/(\d{2,4}))?\b") {
        if let Some(caps) = re_br.captures(text) {
            let d: u32 = caps[1].parse().ok()?;
            let m: u32 = caps[2].parse().ok()?;
            let y: i32 = match caps.get(3).and_then(|y| y.as_str().parse::<i32>().ok()) {
                Some(yr) if yr < 100 => 2000 + yr,
                Some(yr) => yr,
                None => {
                    let cand = NaiveDate::from_ymd_opt(today.year(), m, d);
                    if cand.map(|c| c < today).unwrap_or(false) {
                        today.year() + 1
                    } else {
                        today.year()
                    }
                }
            };
            if let Some(nd) = NaiveDate::from_ymd_opt(y, m, d) {
                let full = caps.get(0)?;
                return Some((nd, full.start()..full.end()));
            }
        }
    }

    // Relativas: depois de amanhã, amanhã, hoje
    let lower = text.to_lowercase();
    for (kw, delta) in [
        ("depois de amanhã", 2),
        ("depois de amanha", 2),
        ("amanhã", 1),
        ("amanha", 1),
        ("hoje", 0),
    ] {
        if let Some(idx) = lower.find(kw) {
            return Some((today + Duration::days(delta), idx..idx + kw.len()));
        }
    }

    // Dias da semana em português
    let weekdays = [
        ("segunda-feira", Weekday::Mon),
        ("segunda", Weekday::Mon),
        ("terça-feira", Weekday::Tue),
        ("terca-feira", Weekday::Tue),
        ("terça", Weekday::Tue),
        ("terca", Weekday::Tue),
        ("quarta-feira", Weekday::Wed),
        ("quarta", Weekday::Wed),
        ("quinta-feira", Weekday::Thu),
        ("quinta", Weekday::Thu),
        ("sexta-feira", Weekday::Fri),
        ("sexta", Weekday::Fri),
        ("sábado", Weekday::Sat),
        ("sabado", Weekday::Sat),
        ("domingo", Weekday::Sun),
    ];
    for (kw, target_wd) in weekdays {
        if let Some(idx) = lower.find(kw) {
            let cur = today.weekday().num_days_from_monday() as i64;
            let tgt = target_wd.num_days_from_monday() as i64;
            let mut diff = tgt - cur;
            if diff <= 0 {
                diff += 7;
            }
            return Some((today + Duration::days(diff), idx..idx + kw.len()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_portuguese_calendar_appointments() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 25)
            .unwrap()
            .and_hms_opt(10, 0, 0)
            .unwrap();

        let e1 = parse_calendar_event_text("adicionar compromisso Reunião de projeto amanhã às 14h30", now).unwrap();
        assert_eq!(e1.title, "Reunião de projeto");
        assert_eq!(e1.start.format("%Y-%m-%d %H:%M").to_string(), "2026-12-26 14:30");

        let e2 = parse_calendar_event_text("agendar dentista dia 28/12 às 10:15", now).unwrap();
        assert_eq!(e2.title, "dentista");
        assert_eq!(e2.start.format("%Y-%m-%d %H:%M").to_string(), "2026-12-28 10:15");

        let e3 = parse_calendar_event_text("marcar Deploy segunda às 9h", now).unwrap();
        assert_eq!(e3.title, "Deploy");
        assert_eq!(e3.start.format("%Y-%m-%d %H:%M").to_string(), "2026-12-28 09:00");

        let e4 = parse_calendar_event_text(
            "adicione um compromisso na minha agenda dia 26/12/2026 as 12:00am",
            now,
        )
        .unwrap();
        assert_eq!(e4.title, "Compromisso");
        assert_eq!(e4.start.format("%Y-%m-%d %H:%M").to_string(), "2026-12-26 00:00");

        let e5 = parse_calendar_event_text(
            "quero incluir um evento em minha agenda Reunião dia 26/12/2026 as 3:30 pm",
            now,
        )
        .unwrap();
        assert_eq!(e5.title, "Reunião");
        assert_eq!(e5.start.format("%Y-%m-%d %H:%M").to_string(), "2026-12-26 15:30");
    }

    #[test]
    fn saves_event_as_ics_and_json_and_lists_it() {
        let dir = tempdir().unwrap();
        let ev = add_calendar_event("adicionar compromisso Review Asmonux amanhã às 15h", dir.path()).unwrap();
        assert_eq!(ev.title, "Review Asmonux");
        assert!(Path::new(&ev.ics_path).is_file());
        let ics = fs::read_to_string(&ev.ics_path).unwrap();
        assert!(ics.contains("BEGIN:VEVENT"));
        assert!(ics.contains("SUMMARY:Review Asmonux"));
        let listed = list_calendar_events(dir.path());
        assert!(listed.iter().any(|e| e.title == "Review Asmonux"));
    }
}
