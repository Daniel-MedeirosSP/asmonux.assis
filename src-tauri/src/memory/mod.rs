use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub timestamp: String,
    pub intent: String,
    pub user_input: String,
    pub assistant_response: String,
    pub opened: Vec<String>,
    pub modified: Vec<String>,
    pub consumed: Vec<String>,
    pub raw_line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHistorySummary {
    pub opened: Vec<String>,
    pub modified: Vec<String>,
    pub consumed: Vec<String>,
}

/// Reads `logs/interactions.txt` and indexes entries for fast BM25/keyword recall (< 20ms)
/// without overflowing the local 2GB LLM context window.
pub struct TxtMemoryStore {
    interactions_path: PathBuf,
}

impl TxtMemoryStore {
    pub fn new(interactions_path: impl AsRef<Path>) -> Self {
        Self {
            interactions_path: interactions_path.as_ref().to_path_buf(),
        }
    }

    pub fn load_records(&self) -> Vec<MemoryRecord> {
        let Ok(content) = fs::read_to_string(&self.interactions_path) else {
            return Vec::new();
        };
        content
            .lines()
            .filter_map(parse_interaction_line)
            .collect()
    }

    pub fn recent_files_summary(&self, limit: usize) -> FileHistorySummary {
        let records = self.load_records();
        let mut opened = Vec::new();
        let mut modified = Vec::new();
        let mut consumed = Vec::new();
        let mut seen_o = HashSet::new();
        let mut seen_m = HashSet::new();
        let mut seen_c = HashSet::new();

        for rec in records.iter().rev() {
            for f in &rec.opened {
                if seen_o.insert(f.clone()) && opened.len() < limit {
                    opened.push(f.clone());
                }
            }
            for f in &rec.modified {
                if seen_m.insert(f.clone()) && modified.len() < limit {
                    modified.push(f.clone());
                }
            }
            for f in &rec.consumed {
                if seen_c.insert(f.clone()) && consumed.len() < limit {
                    consumed.push(f.clone());
                }
            }
        }

        FileHistorySummary {
            opened,
            modified,
            consumed,
        }
    }

    /// BM25-inspired keyword recall over `interactions.txt` returning top-k relevant memories.
    pub fn recall(&self, query: &str, top_k: usize) -> Vec<MemoryRecord> {
        let records = self.load_records();
        if records.is_empty() || top_k == 0 {
            return Vec::new();
        }
        let query_tokens = tokenize(query);
        if query_tokens.is_empty() {
            return records.into_iter().rev().take(top_k).collect();
        }

        let n = records.len() as f64;
        let mut df: HashMap<String, usize> = HashMap::new();
        let docs_tokens: Vec<Vec<String>> = records
            .iter()
            .map(|r| {
                let text = format!(
                    "{} {} {} {} {}",
                    r.user_input,
                    r.assistant_response,
                    r.opened.join(" "),
                    r.modified.join(" "),
                    r.consumed.join(" ")
                );
                let toks = tokenize(&text);
                let uniq: HashSet<&String> = toks.iter().collect();
                for t in uniq {
                    *df.entry(t.clone()).or_insert(0) += 1;
                }
                toks
            })
            .collect();

        let avgdl = (docs_tokens.iter().map(|d| d.len()).sum::<usize>() as f64 / n).max(1.0);
        let k1 = 1.5;
        let b = 0.75;

        let mut scored: Vec<(f64, usize)> = docs_tokens
            .iter()
            .enumerate()
            .map(|(idx, d_toks)| {
                let dl = d_toks.len() as f64;
                let mut tf_map: HashMap<&str, usize> = HashMap::new();
                for t in d_toks {
                    *tf_map.entry(t.as_str()).or_insert(0) += 1;
                }
                let mut score = 0.0;
                for qt in &query_tokens {
                    let tf = *tf_map.get(qt.as_str()).unwrap_or(&0) as f64;
                    if tf == 0.0 {
                        continue;
                    }
                    let doc_freq = *df.get(qt).unwrap_or(&0) as f64;
                    let idf = ((n - doc_freq + 0.5) / (doc_freq + 0.5) + 1.0).ln();
                    let denom = tf + k1 * (1.0 - b + b * (dl / avgdl));
                    score += idf * ((tf * (k1 + 1.0)) / denom);
                }
                // Slight recency boost so newer file memories win ties
                let recency = (idx as f64 / n) * 0.15;
                (score + if score > 0.0 { recency } else { 0.0 }, idx)
            })
            .filter(|(s, _)| *s > 0.0)
            .collect();

        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut results: Vec<MemoryRecord> = scored
            .into_iter()
            .take(top_k)
            .map(|(_, idx)| records[idx].clone())
            .collect();

        if results.is_empty() {
            results = records.into_iter().rev().take(top_k.min(3)).collect();
        }
        results
    }

    pub fn build_prompt_context(&self, query: &str, top_k: usize) -> String {
        let recalled = self.recall(query, top_k);
        if recalled.is_empty() {
            return String::new();
        }
        let mut out = String::from("Memoria recente (logs/interactions.txt):\n");
        for rec in recalled {
            let mut files_parts = Vec::new();
            if !rec.opened.is_empty() {
                files_parts.push(format!("abertos=[{}]", rec.opened.join(", ")));
            }
            if !rec.modified.is_empty() {
                files_parts.push(format!("alterados=[{}]", rec.modified.join(", ")));
            }
            if !rec.consumed.is_empty() {
                files_parts.push(format!("consumidos=[{}]", rec.consumed.join(", ")));
            }
            let files_info = if files_parts.is_empty() {
                String::new()
            } else {
                format!(" | arquivos: {}", files_parts.join("; "))
            };
            out.push_str(&format!(
                "- [{}] Usuario: {} | Assistente: {}{}\n",
                rec.timestamp, rec.user_input, rec.assistant_response, files_info
            ));
        }
        out
    }
}

fn parse_list(val: &str) -> Vec<String> {
    if val == "-" || val.trim().is_empty() {
        Vec::new()
    } else {
        val.split(';')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }
}

fn parse_interaction_line(line: &str) -> Option<MemoryRecord> {
    let trimmed = line.trim();
    if !trimmed.starts_with('[') {
        return None;
    }
    let close_bracket = trimmed.find(']')?;
    let timestamp = trimmed[1..close_bracket].to_string();
    let rest = trimmed[close_bracket + 1..].trim();

    let mut intent = String::new();
    let mut user_input = String::new();
    let mut assistant_response = String::new();
    let mut opened = Vec::new();
    let mut modified = Vec::new();
    let mut consumed = Vec::new();

    for part in rest.split(" | ") {
        if let Some(v) = part.strip_prefix("INTENT=") {
            intent = v.to_string();
        } else if let Some(v) = part.strip_prefix("OPENED=") {
            opened = parse_list(v);
        } else if let Some(v) = part.strip_prefix("MODIFIED=") {
            modified = parse_list(v);
        } else if let Some(v) = part.strip_prefix("CONSUMED=") {
            consumed = parse_list(v);
        } else if let Some(v) = part.strip_prefix("USER=") {
            user_input = v.replace("\\n", "\n");
        } else if let Some(v) = part.strip_prefix("ASSISTANT=") {
            assistant_response = v.replace("\\n", "\n");
        }
    }

    Some(MemoryRecord {
        timestamp,
        intent,
        user_input,
        assistant_response,
        opened,
        modified,
        consumed,
        raw_line: trimmed.to_string(),
    })
}

fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
        .filter(|t| t.len() >= 2)
        .map(|t| t.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::{DualAsyncLogger, FileActivity, InteractionLogEntry};
    use chrono::Utc;
    use std::time::Instant;
    use tempfile::tempdir;

    #[tokio::test]
    async fn recall_finds_relevant_file_memory_under_50ms() {
        let dir = tempdir().unwrap();
        let logger = DualAsyncLogger::spawn(dir.path()).unwrap();

        logger.log_interaction(InteractionLogEntry {
            timestamp: Utc::now(),
            intent: "office_edit".to_string(),
            user_input: "atualizar planilha orcamento_2026.xlsx".to_string(),
            assistant_response: "Planilha orcamento_2026.xlsx atualizada com sucesso".to_string(),
            llm_state: "off".to_string(),
            avatar_mood: "smile".to_string(),
            latency_ms: 25,
            files: FileActivity {
                opened: vec!["orcamento_2026.xlsx".to_string()],
                modified: vec!["orcamento_2026.xlsx".to_string()],
                consumed: vec!["dados_vendas.csv".to_string()],
            },
        });
        logger.log_interaction(InteractionLogEntry {
            timestamp: Utc::now(),
            intent: "chat".to_string(),
            user_input: "ola tudo bem".to_string(),
            assistant_response: "Tudo otimo!".to_string(),
            llm_state: "ready".to_string(),
            avatar_mood: "smile".to_string(),
            latency_ms: 150,
            files: FileActivity::default(),
        });
        logger.flush().await;

        let store = TxtMemoryStore::new(logger.interactions_path());
        let start = Instant::now();
        let hits = store.recall("qual planilha orcamento eu alterei", 3);
        let elapsed = start.elapsed();

        assert!(elapsed.as_millis() < 50, "Recall took {:?}", elapsed);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].modified, vec!["orcamento_2026.xlsx".to_string()]);

        let summary = store.recent_files_summary(5);
        assert_eq!(summary.opened, vec!["orcamento_2026.xlsx".to_string()]);
        assert_eq!(summary.consumed, vec!["dados_vendas.csv".to_string()]);
    }
}
