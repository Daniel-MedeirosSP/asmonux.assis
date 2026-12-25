use calamine::{open_workbook, Reader, Xlsx};
use quick_xml::events::Event;
use quick_xml::Reader as XmlReader;
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeReadResult {
    pub file_path: String,
    pub format: String,
    pub preview_text: String,
}

/// Reads `.xlsx`, `.docx`, or `.pptx` directly via native OOXML parsers (< 50ms).
pub fn read_office_document(path: &Path) -> Result<OfficeReadResult, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "xlsx" | "xls" => read_xlsx(path),
        "docx" => read_ooxml_text(path, "word/document.xml", "docx"),
        "pptx" => read_pptx(path),
        _ => Err(format!("Formato Office não suportado: .{}", ext)),
    }
}

fn read_xlsx(path: &Path) -> Result<OfficeReadResult, String> {
    let mut workbook: Xlsx<_> = open_workbook::<Xlsx<_>, _>(path).map_err(|e| e.to_string())?;
    let sheet_names = workbook.sheet_names().to_vec();
    let mut out = String::new();
    for name in sheet_names.iter().take(3) {
        out.push_str(&format!("## Aba: {}\n", name));
        if let Ok(range) = workbook.worksheet_range(name) {
            for row in range.rows().take(25) {
                let cells: Vec<String> = row.iter().map(|c| c.to_string()).collect();
                out.push_str(&cells.join(" | "));
                out.push('\n');
            }
        }
    }
    Ok(OfficeReadResult {
        file_path: path.display().to_string(),
        format: "xlsx".to_string(),
        preview_text: out,
    })
}

fn read_ooxml_text(path: &Path, inner_xml: &str, format_name: &str) -> Result<OfficeReadResult, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut entry = archive.by_name(inner_xml).map_err(|e| e.to_string())?;
    let mut xml_content = String::new();
    entry
        .read_to_string(&mut xml_content)
        .map_err(|e| e.to_string())?;

    let text = extract_xml_text(&xml_content);
    Ok(OfficeReadResult {
        file_path: path.display().to_string(),
        format: format_name.to_string(),
        preview_text: text,
    })
}

fn read_pptx(path: &Path) -> Result<OfficeReadResult, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut slide_names: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            archive
                .by_index(i)
                .ok()
                .map(|f| f.name().to_string())
                .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
        })
        .collect();
    slide_names.sort();

    let mut combined = String::new();
    for (idx, sname) in slide_names.iter().take(15).enumerate() {
        if let Ok(mut entry) = archive.by_name(sname) {
            let mut xml = String::new();
            if entry.read_to_string(&mut xml).is_ok() {
                combined.push_str(&format!("Slide {}: {}\n", idx + 1, extract_xml_text(&xml)));
            }
        }
    }
    Ok(OfficeReadResult {
        file_path: path.display().to_string(),
        format: "pptx".to_string(),
        preview_text: combined,
    })
}

fn extract_xml_text(xml: &str) -> String {
    let mut reader = XmlReader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut parts = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Text(e)) => {
                if let Ok(txt) = e.unescape() {
                    let s = txt.trim();
                    if !s.is_empty() {
                        parts.push(s.to_string());
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    parts.join(" ")
}

/// Creates or overwrites an `.xlsx` spreadsheet natively.
pub fn write_xlsx_rows(path: &Path, sheet_name: &str, rows: &[Vec<String>]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name(sheet_name).map_err(|e| e.to_string())?;
    for (r_idx, row) in rows.iter().enumerate() {
        for (c_idx, val) in row.iter().enumerate() {
            worksheet
                .write_string(r_idx as u32, c_idx as u16, val)
                .map_err(|e| e.to_string())?;
        }
    }
    workbook.save(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Creates a minimal valid `.docx` document with the given paragraphs.
pub fn write_minimal_docx(path: &Path, paragraphs: &[String]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
    )
    .map_err(|e| e.to_string())?;

    zip.start_file("_rels/.rels", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;

    let mut body = String::new();
    for p in paragraphs {
        let esc = p
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        body.push_str(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", esc));
    }
    let doc_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}</w:body></w:document>"#,
        body
    );

    zip.start_file("word/document.xml", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(doc_xml.as_bytes())
        .map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_and_reads_xlsx_and_docx_cleanly() {
        let dir = tempdir().unwrap();
        let xlsx_path = dir.path().join("teste.xlsx");
        write_xlsx_rows(
            &xlsx_path,
            "Resumo",
            &[
                vec!["Rank".into(), "Item".into()],
                vec!["1".into(), "Rust".into()],
            ],
        )
        .unwrap();
        let read_x = read_office_document(&xlsx_path).unwrap();
        assert_eq!(read_x.format, "xlsx");
        assert!(read_x.preview_text.contains("Rust"));

        let docx_path = dir.path().join("nota.docx");
        write_minimal_docx(&docx_path, &["Relatorio Asmonux.Assis".into()]).unwrap();
        let read_d = read_office_document(&docx_path).unwrap();
        assert_eq!(read_d.format, "docx");
        assert!(read_d.preview_text.contains("Relatorio Asmonux.Assis"));
    }
}
