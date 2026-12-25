use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Mmd,
    Md,
    Svg,
    Png,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MermaidOutput {
    pub title: String,
    pub items: Vec<String>,
    pub mermaid_code: String,
    pub used_llm: bool,
}

/// Extracts ranked items (e.g. Top 10 lists, table rows, headings) from HTML.
pub fn extract_ranked_items_from_html(raw_html: &str, max_items: usize) -> (String, Vec<String>) {
    let doc = Html::parse_document(raw_html);
    let title = Selector::parse("title")
        .ok()
        .and_then(|sel| doc.select(&sel).next())
        .map(|el| el.text().collect::<Vec<_>>().join(" ").trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Dados da Pagina".to_string());

    let mut items = Vec::new();

    // 1. Prefer ordered list items (<ol><li>)
    if let Ok(sel) = Selector::parse("ol li") {
        for el in doc.select(&sel) {
            let txt = clean_item_text(&el.text().collect::<Vec<_>>().join(" "));
            if txt.len() >= 2 && !items.contains(&txt) {
                items.push(txt);
                if items.len() >= max_items {
                    return (title, items);
                }
            }
        }
    }

    // 2. Fallback to table rows (<table><tr>)
    if items.is_empty() {
        if let Ok(tr_sel) = Selector::parse("table tr") {
            let td_sel = Selector::parse("td, th").ok();
            for row in doc.select(&tr_sel).skip(1) {
                let row_text = if let Some(ref td) = td_sel {
                    row.select(td)
                        .take(3)
                        .map(|c| clean_item_text(&c.text().collect::<Vec<_>>().join(" ")))
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" - ")
                } else {
                    clean_item_text(&row.text().collect::<Vec<_>>().join(" "))
                };
                if row_text.len() >= 2 && !items.contains(&row_text) {
                    items.push(row_text);
                    if items.len() >= max_items {
                        return (title, items);
                    }
                }
            }
        }
    }

    // 3. Fallback to list items or headings
    if items.is_empty() {
        if let Ok(sel) = Selector::parse("main li, article li, h2, h3") {
            for el in doc.select(&sel) {
                let txt = clean_item_text(&el.text().collect::<Vec<_>>().join(" "));
                if txt.len() >= 3 && !items.contains(&txt) {
                    items.push(txt);
                    if items.len() >= max_items {
                        break;
                    }
                }
            }
        }
    }

    (title, items)
}

/// Deterministic Mermaid builder (also acts as safe validator/fallback if LLM is off or malformed).
pub fn build_mermaid_from_items(title: &str, items: &[String]) -> String {
    let safe_title = sanitize_mermaid_label(title);
    let mut lines = vec![
        "flowchart LR".to_string(),
        format!("    ROOT[\"{}\"]", safe_title),
    ];

    if items.is_empty() {
        lines.push("    ROOT --> EMPTY[\"Nenhum item estruturado encontrado\"]".to_string());
    } else {
        for (idx, item) in items.iter().take(10).enumerate() {
            let label = sanitize_mermaid_label(item);
            let node_id = format!("N{}", idx + 1);
            lines.push(format!(
                "    ROOT --> {}[\"#{} {}\"]",
                node_id,
                idx + 1,
                label
            ));
        }
    }
    lines.join("\n")
}

pub fn validate_mermaid_syntax(code: &str) -> bool {
    let trimmed = code.trim();
    let valid_headers = [
        "flowchart ",
        "graph ",
        "sequenceDiagram",
        "pie",
        "xychart-beta",
        "mindmap",
        "stateDiagram",
        "classDiagram",
    ];
    valid_headers.iter().any(|h| trimmed.starts_with(h)) && trimmed.lines().count() >= 2
}

pub fn extract_mermaid_block(llm_text: &str) -> Option<String> {
    if let Some(start) = llm_text.find("```mermaid") {
        let rest = &llm_text[start + "```mermaid".len()..];
        if let Some(end) = rest.find("```") {
            let candidate = rest[..end].trim().to_string();
            if validate_mermaid_syntax(&candidate) {
                return Some(candidate);
            }
        }
    }
    if validate_mermaid_syntax(llm_text) {
        return Some(llm_text.trim().to_string());
    }
    None
}

pub fn export_mermaid_file(
    target_path: &Path,
    format: ExportFormat,
    mermaid_code: &str,
    rendered_svg_or_base64_png: Option<&str>,
) -> Result<PathBuf, String> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    match format {
        ExportFormat::Mmd => {
            fs::write(target_path, mermaid_code).map_err(|e| e.to_string())?;
        }
        ExportFormat::Md => {
            let md = format!("# Diagrama Asmonux.Assis\n\n```mermaid\n{}\n```\n", mermaid_code);
            fs::write(target_path, md).map_err(|e| e.to_string())?;
        }
        ExportFormat::Svg => {
            let svg = rendered_svg_or_base64_png
                .ok_or_else(|| "Conteúdo SVG não fornecido para exportação.".to_string())?;
            fs::write(target_path, svg).map_err(|e| e.to_string())?;
        }
        ExportFormat::Png => {
            let b64 = rendered_svg_or_base64_png
                .ok_or_else(|| "Conteúdo PNG base64 não fornecido para exportação.".to_string())?;
            let stripped = b64.strip_prefix("data:image/png;base64,").unwrap_or(b64);
            let bytes = decode_base64(stripped)?;
            fs::write(target_path, bytes).map_err(|e| e.to_string())?;
        }
    }
    Ok(target_path.to_path_buf())
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() % 4 != 0 {
        return Err("Base64 inválido".to_string());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks(4) {
        let vals = [
            b64_val(chunk[0])?,
            b64_val(chunk[1])?,
            if chunk[2] == b'=' { 64 } else { b64_val(chunk[2])? },
            if chunk[3] == b'=' { 64 } else { b64_val(chunk[3])? },
        ];
        out.push((vals[0] << 2) | (vals[1] >> 4));
        if vals[2] != 64 {
            out.push((vals[1] << 4) | (vals[2] >> 2));
        }
        if vals[3] != 64 {
            out.push((vals[2] << 6) | vals[3]);
        }
    }
    Ok(out)
}

fn b64_val(b: u8) -> Result<u8, String> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(format!("Caractere base64 inválido: {}", b as char)),
    }
}

fn clean_item_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sanitize_mermaid_label(raw: &str) -> String {
    let cleaned = raw
        .replace('"', "'")
        .replace('[', "(")
        .replace(']', ")")
        .replace('\n', " ");
    cleaned.chars().take(72).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn extracts_top10_and_exports_valid_mermaid() {
        let html = r#"
        <html><head><title>Portal Top 10 Linguagens</title></head>
        <body>
          <ol>
            <li>Rust</li><li>TypeScript</li><li>Python</li><li>Go</li><li>Java</li>
            <li>C#</li><li>C++</li><li>Swift</li><li>Kotlin</li><li>SQL</li>
          </ol>
        </body></html>
        "#;
        let (title, items) = extract_ranked_items_from_html(html, 10);
        assert_eq!(title, "Portal Top 10 Linguagens");
        assert_eq!(items.len(), 10);
        assert_eq!(items[0], "Rust");
        assert_eq!(items[9], "SQL");

        let mmd = build_mermaid_from_items(&title, &items);
        assert!(validate_mermaid_syntax(&mmd));
        assert!(mmd.contains("#1 Rust"));
        assert!(mmd.contains("#10 SQL"));

        let dir = tempdir().unwrap();
        let out_mmd = dir.path().join("top10.mmd");
        export_mermaid_file(&out_mmd, ExportFormat::Mmd, &mmd, None).unwrap();
        assert!(fs::read_to_string(&out_mmd).unwrap().contains("flowchart LR"));

        let out_md = dir.path().join("top10.md");
        export_mermaid_file(&out_md, ExportFormat::Md, &mmd, None).unwrap();
        assert!(fs::read_to_string(&out_md).unwrap().contains("```mermaid"));
    }
}
