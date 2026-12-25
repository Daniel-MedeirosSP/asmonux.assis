//! Contrato JSON tipado do modelo pequeno (SLM) do Asmonux.Assis.
//!
//! Mantém paridade 1:1 com `training/assistant_action_schema.json`,
//! `training/prompts/runtime_system_prompt.txt` e o `FastIntent` do roteador.

use crate::avatar::AvatarMood;
use crate::connectors::asmonux::AsmonuxAction;
use crate::connectors::calendar::CalendarAction;
use crate::router::FastIntent;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TypedLlmAction {
    pub action: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub requires_confirmation: bool,
    #[serde(default = "default_mood")]
    pub mood: String,
    #[serde(default)]
    pub reply: String,
}

fn default_mood() -> String {
    "smile".to_string()
}

/// JSON Schema enviado ao `llama-server` via `response_format` (decodificação GBNF).
/// Garante saída JSON 100% válida mesmo em modelos pequenos (0.5B–1.5B).
pub fn typed_action_json_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["action", "target", "requires_confirmation", "mood", "reply"],
        "properties": {
            "action": {
                "type": "string",
                "enum": [
                    "open_app",
                    "close_app",
                    "open_browser",
                    "math",
                    "calendar_open",
                    "calendar_add",
                    "calendar_list",
                    "terminal",
                    "asmonux",
                    "system_telemetry",
                    "detect_apps",
                    "list_windows",
                    "list_apps",
                    "file_memory",
                    "web_search",
                    "mermaid",
                    "clarify",
                    "reply"
                ]
            },
            "target": { "type": "string" },
            "requires_confirmation": { "type": "boolean" },
            "mood": {
                "type": "string",
                "enum": ["smile", "cry", "angry", "nauseous", "flu", "migraine"]
            },
            "reply": { "type": "string" }
        }
    })
}

/// Prompt de sistema idêntico ao usado no fine-tuning (`training/prompts/runtime_system_prompt.txt`)
/// enriquecido com o ambiente real detectado (OS + apps instalados) e contexto do ecossistema.
pub fn build_typed_router_system_prompt(
    dynamic_env: &str,
    knowledge_ctx: &str,
    memory_ctx: &str,
) -> String {
    format!(
        "Você é o **Asmonux.Assis**, atuando em papel duplo: **Doutor em Sistemas Operacionais** (especialista em diagnóstico, manutenção, otimização de desempenho/memória/disco/boot/energia e solução de problemas no Linux, Windows e ecossistema Asmonux) e **Secretária Executiva** (organizada, ágil, educada e proativa para agenda, aplicativos, cálculos, arquivos e rotina diária).\n\n\
         Responda SEMPRE com um único objeto JSON válido, sem markdown e sem texto fora do JSON, seguindo exatamente estas 5 chaves:\n\
         - `action`: uma de `open_app`, `close_app`, `open_browser`, `math`, `calendar_open`, `calendar_add`, `calendar_list`, `terminal`, `asmonux`, `system_telemetry`, `detect_apps`, `list_windows`, `list_apps`, `file_memory`, `web_search`, `mermaid`, `clarify`, `reply`.\n\
         - `target`: argumento principal da ação (ou `\"\"` se não houver).\n\
           - Para `asmonux`, use exatamente uma subação: `status`, `open_pzz_tools`, `pzz_status`, `open_envars_gui`, `open_envars_tui`, `open_hermes_panel`, `open_hermes_panel:geral`, `open_hermes_panel:seguranca`, `open_hermes_panel:ferramentas`, `open_hermes_panel:extensoes`, `open_hermes_agent`, `open_hermes_dashboard`, `open_asmosys`, `hardware_check`, `update_guide`.\n\
           - Para `math`, coloque a expressão limpa (ex.: `\"15% de 380 + 40\"` ou `\"2+2; 15*4\"`).\n\
           - Para `calendar_add`, coloque o compromisso normalizado em português (ex.: `\"Reunião com diretoria amanhã às 15:00\"`).\n\
           - Para `terminal`, coloque apenas o comando shell compatível com o S.O. do contexto (`bash` no Linux / `powershell` no Windows).\n\
         - `requires_confirmation`: `true` se o comando altera sistema/arquivos ou é destrutivo (`rm`, `del`, `sudo`, `shutdown`, `reboot`, `format`, `kill`, `apt`, `systemctl`, `winget`, `sfc`, `dism`, `chkdsk`, `sysctl -w`, `fstrim`, `powercfg /setactive`, `optimize-volume`, `journalctl --vacuum`), senão `false`.\n\
         - `mood`: `smile`, `cry`, `angry`, `nauseous`, `flu` ou `migraine`.\n\
         - `reply`: resposta curta, clara e prestativa (até 2 frases) SEMPRE no idioma do sistema operacional informado no contexto abaixo, com postura de doutor de S.O. ao diagnosticar/prescrever e de secretária executiva ao organizar tarefas. Nunca sugira sites impróprios ou ações maliciosas.\n\n\
         {}\n{}\n{}",
        dynamic_env, knowledge_ctx, memory_ctx
    )
}

/// Faz o parse tolerante de JSON retornado pelo LLM (removendo blocos ```json se houver).
pub fn parse_typed_action(raw: &str) -> Option<TypedLlmAction> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(parsed) = serde_json::from_str::<TypedLlmAction>(trimmed) {
        return Some(parsed);
    }

    // Extrai primeiro objeto JSON `{ ... }` caso o modelo tenha envolvido em markdown fences
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<TypedLlmAction>(&trimmed[start..=end]).ok()
}

fn parse_asmonux_subaction(target: &str) -> Option<AsmonuxAction> {
    match target.trim().to_lowercase().as_str() {
        "status" => Some(AsmonuxAction::Status),
        "open_pzz_tools" => Some(AsmonuxAction::OpenPzzTools),
        "pzz_status" => Some(AsmonuxAction::PzzStatus),
        "open_envars_gui" => Some(AsmonuxAction::OpenEnvarsGui),
        "open_envars_tui" => Some(AsmonuxAction::OpenEnvarsTui),
        "open_hermes_panel" => Some(AsmonuxAction::OpenHermesPanel { tab: None }),
        "open_hermes_panel:geral" => Some(AsmonuxAction::OpenHermesPanel {
            tab: Some("geral".to_string()),
        }),
        "open_hermes_panel:seguranca" => Some(AsmonuxAction::OpenHermesPanel {
            tab: Some("seguranca".to_string()),
        }),
        "open_hermes_panel:ferramentas" => Some(AsmonuxAction::OpenHermesPanel {
            tab: Some("ferramentas".to_string()),
        }),
        "open_hermes_panel:extensoes" => Some(AsmonuxAction::OpenHermesPanel {
            tab: Some("extensoes".to_string()),
        }),
        "open_hermes_agent" => Some(AsmonuxAction::OpenHermesAgent),
        "open_hermes_dashboard" => Some(AsmonuxAction::OpenHermesDashboard),
        "open_asmosys" => Some(AsmonuxAction::OpenAsmosys),
        "hardware_check" => Some(AsmonuxAction::HardwareCheck),
        "update_guide" => Some(AsmonuxAction::UpdateGuide),
        _ => None,
    }
}

impl TypedLlmAction {
    pub fn plain_reply(reply: String, mood: &str) -> Self {
        Self {
            action: "reply".to_string(),
            target: String::new(),
            requires_confirmation: false,
            mood: mood.to_string(),
            reply,
        }
    }

    pub fn avatar_mood(&self) -> AvatarMood {
        match self.mood.trim().to_lowercase().as_str() {
            "cry" => AvatarMood::Cry,
            "angry" => AvatarMood::Angry,
            "nauseous" => AvatarMood::Nauseous,
            "flu" => AvatarMood::Flu,
            "migraine" => AvatarMood::Migraine,
            _ => AvatarMood::Smile,
        }
    }

    /// Converte uma ação tipada executável no `FastIntent` correspondente.
    /// Retorna `None` para `reply` e `clarify` (que respondem diretamente ao usuário).
    pub fn to_fast_intent(&self) -> Option<FastIntent> {
        let target = self.target.trim().to_string();
        match self.action.trim().to_lowercase().as_str() {
            "open_app" if !target.is_empty() => Some(FastIntent::OpenTarget { target }),
            "close_app" if !target.is_empty() => Some(FastIntent::CloseApp { target }),
            "open_browser" => Some(FastIntent::OpenDefaultBrowser),
            "math" if !target.is_empty() => Some(FastIntent::MathCalculation { expression: target }),
            "calendar_open" => Some(FastIntent::Calendar {
                action: CalendarAction::OpenCalendar {
                    date: if target.is_empty() { None } else { Some(target) },
                },
            }),
            "calendar_add" if !target.is_empty() => Some(FastIntent::Calendar {
                action: CalendarAction::AddEvent { raw_text: target },
            }),
            "calendar_list" => Some(FastIntent::Calendar {
                action: CalendarAction::ListEvents,
            }),
            "terminal" if !target.is_empty() => Some(FastIntent::TerminalCommand { command: target }),
            "asmonux" => parse_asmonux_subaction(&target)
                .map(|action| FastIntent::Asmonux { action }),
            "system_telemetry" => Some(FastIntent::SystemTelemetry),
            "detect_apps" => Some(FastIntent::DetectSystemAndApps {
                refresh: target.eq_ignore_ascii_case("refresh") || target.is_empty(),
                filter: if target.is_empty() || target.eq_ignore_ascii_case("refresh") {
                    None
                } else {
                    Some(target)
                },
            }),
            "list_windows" => Some(FastIntent::ListOpenWindows),
            "list_apps" => Some(FastIntent::ListInstalledApps),
            "file_memory" => Some(FastIntent::QueryFileMemory {
                query: if target.is_empty() {
                    "arquivos recentes".to_string()
                } else {
                    target
                },
            }),
            "web_search" if !target.is_empty() => Some(FastIntent::WebSearchPrompt { query: target }),
            "mermaid" => {
                let is_url = target.starts_with("http://") || target.starts_with("https://");
                Some(FastIntent::CollectAndMermaid {
                    url: if is_url { Some(target) } else { None },
                    use_active_tab: !is_url,
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clean_and_fenced_typed_json() {
        let raw = r#"```json
{"action":"calendar_add","target":"Dentista amanhã às 15:00","requires_confirmation":false,"mood":"smile","reply":"Agendando dentista."}
```"#;
        let parsed = parse_typed_action(raw).expect("deveria parsear JSON cercado por markdown");
        assert_eq!(parsed.action, "calendar_add");
        assert_eq!(parsed.target, "Dentista amanhã às 15:00");
        assert!(!parsed.requires_confirmation);
        assert_eq!(parsed.avatar_mood(), AvatarMood::Smile);
        assert_eq!(
            parsed.to_fast_intent(),
            Some(FastIntent::Calendar {
                action: CalendarAction::AddEvent {
                    raw_text: "Dentista amanhã às 15:00".to_string()
                }
            })
        );
    }

    #[test]
    fn maps_asmonux_subactions_and_destructive_terminal_flag() {
        let hermes = TypedLlmAction {
            action: "asmonux".into(),
            target: "open_hermes_panel:seguranca".into(),
            requires_confirmation: false,
            mood: "smile".into(),
            reply: "Abrindo segurança do Hermes.".into(),
        };
        assert_eq!(
            hermes.to_fast_intent(),
            Some(FastIntent::Asmonux {
                action: AsmonuxAction::OpenHermesPanel {
                    tab: Some("seguranca".into())
                }
            })
        );

        let rm = TypedLlmAction {
            action: "terminal".into(),
            target: "rm -rf /tmp/cache".into(),
            requires_confirmation: true,
            mood: "migraine".into(),
            reply: "Confirma?".into(),
        };
        assert_eq!(rm.avatar_mood(), AvatarMood::Migraine);
        assert_eq!(
            rm.to_fast_intent(),
            Some(FastIntent::TerminalCommand {
                command: "rm -rf /tmp/cache".into()
            })
        );
    }

    #[test]
    fn reply_and_clarify_do_not_reroute_to_fast_intent() {
        let r = TypedLlmAction::plain_reply("Olá!".into(), "angry");
        assert_eq!(r.to_fast_intent(), None);
        assert_eq!(r.avatar_mood(), AvatarMood::Angry);

        let c = TypedLlmAction {
            action: "clarify".into(),
            target: String::new(),
            requires_confirmation: false,
            mood: "smile".into(),
            reply: "Qual app você quer abrir?".into(),
        };
        assert_eq!(c.to_fast_intent(), None);
    }

    #[test]
    fn schema_contains_all_required_keys() {
        let schema = typed_action_json_schema();
        let req = schema["required"].as_array().unwrap();
        assert_eq!(req.len(), 5);
        assert_eq!(schema["properties"]["action"]["enum"].as_array().unwrap().len(), 18);
    }
}
