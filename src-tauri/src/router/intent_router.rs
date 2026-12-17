use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FastIntent {
    SystemTelemetry,
    OpenTarget { target: String },
    CloseApp { target: String },
    WebSearchPrompt { query: String },
    ListOpenWindows,
    QueryFileMemory { query: String },
    CollectAndMermaid { url: Option<String>, use_active_tab: bool },
    TerminalCommand { command: String },
    ConversationalLlm,
}

/// Deterministic fast-intent classifier (< 10ms) that routes latency-critical actions
/// without waiting for LLM boot/generation, guaranteeing SLA <= 5s.
pub fn classify_intent(input: &str) -> FastIntent {
    let trimmed = input.trim();
    let lower = trimmed.to_lowercase();

    // 0. Close a running app ("feche o Excel"): starts with the verb, so it can't clash with the rest.
    if let Some(target) = verb_request(trimmed, CLOSE_VERBS) {
        return FastIntent::CloseApp { target };
    }

    // 1. Collect page / Top 10 / Mermaid diagram
    if contains_any(
        &lower,
        &[
            "mermaid",
            "diagrama",
            "fluxograma",
            "grafico da pagina",
            "gráfico da página",
            "coletar pagina",
            "coletar página",
            "top 10",
            "aba aberta",
        ],
    ) {
        let url = extract_http_url(trimmed);
        return FastIntent::CollectAndMermaid {
            use_active_tab: url.is_none(),
            url,
        };
    }

    // 2. System Telemetry (RAM / CPU / Memory)
    if contains_any(
        &lower,
        &[
            "consumo de memoria",
            "consumo de memória",
            "uso de memoria",
            "uso de memória",
            "memoria ram",
            "memória ram",
            "quanto de ram",
            "uso de cpu",
            "status do sistema",
            "processos",
        ],
    ) {
        return FastIntent::SystemTelemetry;
    }

    // 3. Query file memory from interactions.txt
    if contains_any(
        &lower,
        &[
            "quais arquivos",
            "que arquivos",
            "arquivo que abri",
            "arquivos abertos recentemente",
            "arquivos alterados",
            "arquivos consumidos",
            "historico de arquivos",
            "histórico de arquivos",
        ],
    ) {
        return FastIntent::QueryFileMemory {
            query: trimmed.to_string(),
        };
    }

    // 4. List open windows/apps
    if contains_any(
        &lower,
        &[
            "aplicativos abertos",
            "apps abertos",
            "janelas abertas",
            "o que esta aberto",
            "o que está aberto",
        ],
    ) {
        return FastIntent::ListOpenWindows;
    }

    // 5. Web search (must prompt user for search engines)
    for prefix in [
        "pesquisar na internet ",
        "pesquisar na web ",
        "pesquisar por ",
        "pesquisar ",
        "pesquise por ",
        "pesquise ",
        "buscar na internet ",
        "buscar na web ",
        "buscar ",
        "busque por ",
        "busque ",
        "search ",
    ] {
        if let Some(idx) = lower.find(prefix) {
            let query = trimmed[idx + prefix.len()..].trim().to_string();
            if !query.is_empty() {
                return FastIntent::WebSearchPrompt { query };
            }
        }
    }

    // 6. Terminal command execution
    for prefix in [
        "rodar comando ",
        "executar comando ",
        "terminal:",
        "shell:",
        "cmd:",
        "powershell:",
    ] {
        if lower.starts_with(prefix) {
            let command = trimmed[prefix.len()..].trim().to_string();
            if !command.is_empty() {
                return FastIntent::TerminalCommand { command };
            }
        }
    }

    // 7. Open app or file ("abra o Excel", "pode abrir a calculadora pra mim?")
    if let Some(target) = verb_request(trimmed, OPEN_VERBS) {
        return FastIntent::OpenTarget { target };
    }

    FastIntent::ConversationalLlm
}

const POLITE: &[&str] = &[
    "por favor", "por gentileza", "você pode", "voce pode", "você poderia", "voce poderia",
    "poderia", "pode", "consegue", "eu quero", "quero", "preciso", "gostaria de",
];
const OPEN_VERBS: &[&str] = &["abrir", "abra", "abre", "iniciar", "inicie", "inicia", "open", "launch"];
const CLOSE_VERBS: &[&str] = &[
    "fechar", "feche", "fecha", "encerrar", "encerre", "encerra", "finalizar", "finalize", "finaliza",
    "sair do", "sair da", "saia do", "saia da", "quit", "close",
];
// Artigos e tipos que vêm antes do nome ("o app", "a planilha").
const OPEN_FILLERS: &[&str] = &[
    "pra mim", "para mim", "o", "a", "os", "as", "the", "meu", "minha", "aplicativo", "app",
    "programa", "planilha", "arquivo", "documento", "apresentação", "apresentacao",
];
const OPEN_TRAILERS: &[&str] = &["por favor", "pra mim", "para mim", "agora"];

/// Extracts what to open/close from a request that starts with one of `verbs`
/// (after polite words); `None` when the text is not such a request.
fn verb_request(text: &str, verbs: &[&str]) -> Option<String> {
    let mut s = text.trim();
    while let Some(rest) = strip_word(s, POLITE) {
        s = rest;
    }
    s = strip_word(s, verbs)?;
    while let Some(rest) = strip_word(s, OPEN_FILLERS) {
        s = rest;
    }
    loop {
        let before = s;
        s = s.trim_end_matches(['?', '!', '.', ',', ' ']);
        for trailer in OPEN_TRAILERS {
            if let Some(rest) = strip_suffix_ci(s, trailer) {
                if rest.ends_with([' ', ',']) {
                    s = rest;
                }
            }
        }
        if s == before {
            break;
        }
    }
    (!s.is_empty()).then(|| s.to_string())
}

/// Removes one of `words` from the start when it is a whole word (followed by space or comma).
fn strip_word<'a>(s: &'a str, words: &[&str]) -> Option<&'a str> {
    words.iter().find_map(|w| {
        let rest = strip_prefix_ci(s, w)?;
        rest.starts_with([' ', ',']).then(|| rest.trim_start_matches([' ', ',']))
    })
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let n = prefix.len();
    (s.len() >= n && s.is_char_boundary(n) && s[..n].to_lowercase() == prefix).then(|| &s[n..])
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let at = s.len().checked_sub(suffix.len())?;
    (s.is_char_boundary(at) && s[at..].to_lowercase() == suffix).then(|| &s[..at])
}

fn contains_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| text.contains(p))
}

fn extract_http_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|w| w.starts_with("http://") || w.starts_with("https://"))
        .map(|s| s.trim_end_matches(&[',', '.', ';', ')'][..]).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn fast_intent_routing_runs_in_microseconds_well_under_5s_sla() {
        let start = Instant::now();
        assert_eq!(
            classify_intent("Qual o consumo de memória agora?"),
            FastIntent::SystemTelemetry
        );
        assert_eq!(
            classify_intent("abrir planilha orcamento.xlsx"),
            FastIntent::OpenTarget {
                target: "orcamento.xlsx".to_string()
            }
        );
        assert_eq!(
            classify_intent("pesquisar arquitetura tauri rust"),
            FastIntent::WebSearchPrompt {
                query: "arquitetura tauri rust".to_string()
            }
        );
        assert_eq!(
            classify_intent("coletar pagina https://example.com/top10 e gerar mermaid"),
            FastIntent::CollectAndMermaid {
                url: Some("https://example.com/top10".to_string()),
                use_active_tab: false
            }
        );
        assert_eq!(
            classify_intent("quais arquivos eu alterei ontem?"),
            FastIntent::QueryFileMemory {
                query: "quais arquivos eu alterei ontem?".to_string()
            }
        );
        assert_eq!(
            classify_intent("explique como funciona memoria virtual"),
            FastIntent::ConversationalLlm
        );
        assert!(start.elapsed().as_millis() < 20);
    }

    #[test]
    fn understands_natural_requests_to_open_apps() {
        let open = |text: &str| match classify_intent(text) {
            FastIntent::OpenTarget { target } => Some(target),
            _ => None,
        };
        assert_eq!(open("abrir calculadora").as_deref(), Some("calculadora"));
        assert_eq!(open("Abra o Excel").as_deref(), Some("Excel"));
        assert_eq!(open("abre a calculadora pra mim").as_deref(), Some("calculadora"));
        assert_eq!(open("pode abrir o Slack?").as_deref(), Some("Slack"));
        assert_eq!(open("Por favor, abra o app Visual Studio Code.").as_deref(), Some("Visual Studio Code"));
        assert_eq!(open("você pode iniciar o Google Chrome por favor").as_deref(), Some("Google Chrome"));
        assert_eq!(open("abrir aplicativo Ajustes do Sistema").as_deref(), Some("Ajustes do Sistema"));
        assert_eq!(open("open Terminal").as_deref(), Some("Terminal"));
        // Busca e terminal continuam com prioridade; "abertos" não é pedido para abrir.
        assert_eq!(
            classify_intent("abra o navegador e pesquise por gatos"),
            FastIntent::WebSearchPrompt { query: "gatos".to_string() }
        );
        assert_eq!(classify_intent("quais aplicativos abertos?"), FastIntent::ListOpenWindows);
        assert_eq!(open("abrir"), None);
        assert_eq!(open("aberto o dia todo?"), None);
    }

    #[test]
    fn understands_requests_to_close_apps() {
        let close = |text: &str| match classify_intent(text) {
            FastIntent::CloseApp { target } => Some(target),
            _ => None,
        };
        assert_eq!(close("fechar calculadora").as_deref(), Some("calculadora"));
        assert_eq!(close("Feche o Excel").as_deref(), Some("Excel"));
        assert_eq!(close("pode fechar o Slack pra mim?").as_deref(), Some("Slack"));
        assert_eq!(close("encerre o app Microsoft Teams, por favor").as_deref(), Some("Microsoft Teams"));
        assert_eq!(close("sair do Spotify").as_deref(), Some("Spotify"));
        assert_eq!(close("fechar"), None);
        // "fechamento" não é o verbo "fechar".
        assert_eq!(close("fechamento do mês"), None);
        assert_eq!(classify_intent("abra o Excel"), FastIntent::OpenTarget { target: "Excel".to_string() });
    }
}
