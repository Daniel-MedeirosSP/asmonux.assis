use crate::i18n::AppLocale;
use calamine::{open_workbook, Reader, Xlsx};
use chrono::Local;
use quick_xml::events::Event;
use quick_xml::Reader as XmlReader;
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DocumentFormat {
    Docx,
    Xlsx,
    Pptx,
    Markdown,
    Txt,
}

impl DocumentFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Markdown => "md",
            Self::Txt => "txt",
        }
    }

    pub fn label(&self, locale: AppLocale) -> &'static str {
        match (self, locale) {
            (Self::Docx, AppLocale::Pt) => "documento (.docx)",
            (Self::Docx, AppLocale::En) => "document (.docx)",
            (Self::Docx, AppLocale::Es) => "documento (.docx)",
            (Self::Xlsx, AppLocale::Pt) => "planilha (.xlsx)",
            (Self::Xlsx, AppLocale::En) => "spreadsheet (.xlsx)",
            (Self::Xlsx, AppLocale::Es) => "hoja de cálculo (.xlsx)",
            (Self::Pptx, AppLocale::Pt) => "apresentação (.pptx)",
            (Self::Pptx, AppLocale::En) => "presentation (.pptx)",
            (Self::Pptx, AppLocale::Es) => "presentación (.pptx)",
            (Self::Markdown, _) => "Markdown (.md)",
            (Self::Txt, AppLocale::Pt) => "arquivo de texto (.txt)",
            (Self::Txt, AppLocale::En) => "text file (.txt)",
            (Self::Txt, AppLocale::Es) => "archivo de texto (.txt)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CreateDocumentSpec {
    pub format: DocumentFormat,
    pub title: String,
    pub explicit_body: Option<String>,
    pub topic: Option<String>,
    pub generate_with_ai: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatedDocumentInfo {
    pub file_path: String,
    pub file_name: String,
    pub format: DocumentFormat,
    pub title: String,
}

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
    write_formatted_docx(path, None, paragraphs)
}

/// Creates a clean formatted `.docx` document (optional bold heading + body paragraphs)
/// compatible with LibreOffice Writer, Microsoft Word, Google Docs, and Apple Pages.
pub fn write_formatted_docx(
    path: &Path,
    heading: Option<&str>,
    paragraphs: &[String],
) -> Result<(), String> {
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

    let xml_esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };

    let mut body = String::new();
    if let Some(title) = heading {
        if !title.trim().is_empty() {
            body.push_str(&format!(
                r#"<w:p><w:pPr><w:spacing w:after="160"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="34"/><w:szCs w:val="34"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_esc(title.trim())
            ));
        }
    }
    for p in paragraphs {
        let trimmed = p.trim();
        if trimmed.is_empty() {
            body.push_str("<w:p/>");
            continue;
        }
        let is_subhead = trimmed.starts_with("## ") || trimmed.starts_with("# ");
        let clean = trimmed.trim_start_matches('#').trim();
        if is_subhead {
            body.push_str(&format!(
                r#"<w:p><w:pPr><w:spacing w:before="180" w:after="80"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="26"/><w:szCs w:val="26"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_esc(clean)
            ));
        } else {
            body.push_str(&format!(
                r#"<w:p><w:pPr><w:spacing w:after="120"/></w:pPr><w:r><w:rPr><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_esc(clean)
            ));
        }
    }
    let doc_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}<w:sectPr/></w:body></w:document>"#,
        body
    );

    zip.start_file("word/document.xml", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(doc_xml.as_bytes())
        .map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Creates a valid OOXML `.pptx` presentation compatible with LibreOffice Impress, PowerPoint, and Keynote.
pub fn write_minimal_pptx(
    path: &Path,
    slides: &[(String, Vec<String>)],
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let slides_nonempty: Vec<(String, Vec<String>)> = if slides.is_empty() {
        vec![("Apresentação".to_string(), vec!["Criado com Asmonux.Assis".to_string()])]
    } else {
        slides.to_vec()
    };

    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();

    let xml_esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };

    let mut slide_overrides = String::new();
    let mut pres_rels = String::new();
    let mut sld_id_lst = String::new();
    for i in 1..=slides_nonempty.len() {
        slide_overrides.push_str(&format!(
            r#"  <Override PartName="/ppt/slides/slide{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
"#
        ));
        pres_rels.push_str(&format!(
            r#"  <Relationship Id="rId{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i}.xml"/>
"#,
            rid = i + 1
        ));
        sld_id_lst.push_str(&format!(
            r#"<p:sldId id="{sid}" r:id="rId{rid}"/>"#,
            sid = 255 + i,
            rid = i + 1
        ));
    }

    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
{slide_overrides}</Types>"#
    );
    zip.start_file("[Content_Types].xml", opts).map_err(|e| e.to_string())?;
    zip.write_all(content_types.as_bytes()).map_err(|e| e.to_string())?;

    zip.start_file("_rels/.rels", opts).map_err(|e| e.to_string())?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;

    let presentation_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>
  <p:sldIdLst>{sld_id_lst}</p:sldIdLst>
  <p:sldSz cx="9144000" cy="6858000" type="screen4x3"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>"#
    );
    zip.start_file("ppt/presentation.xml", opts).map_err(|e| e.to_string())?;
    zip.write_all(presentation_xml.as_bytes()).map_err(|e| e.to_string())?;

    let presentation_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
{pres_rels}</Relationships>"#
    );
    zip.start_file("ppt/_rels/presentation.xml.rels", opts).map_err(|e| e.to_string())?;
    zip.write_all(presentation_rels.as_bytes()).map_err(|e| e.to_string())?;

    zip.start_file("ppt/slideMasters/slideMaster1.xml", opts).map_err(|e| e.to_string())?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
</p:sldMaster>"#,
    )
    .map_err(|e| e.to_string())?;

    zip.start_file("ppt/slideMasters/_rels/slideMaster1.xml.rels", opts).map_err(|e| e.to_string())?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;

    zip.start_file("ppt/slideLayouts/slideLayout1.xml", opts).map_err(|e| e.to_string())?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
</p:sldLayout>"#,
    )
    .map_err(|e| e.to_string())?;

    zip.start_file("ppt/slideLayouts/_rels/slideLayout1.xml.rels", opts).map_err(|e| e.to_string())?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;

    for (idx, (stitle, bullets)) in slides_nonempty.iter().enumerate() {
        let i = idx + 1;
        let mut body_paras = String::new();
        for b in bullets {
            let line = b.trim();
            if !line.is_empty() {
                body_paras.push_str(&format!(
                    r#"<a:p><a:r><a:rPr lang="pt-BR" sz="2000"/><a:t>{}</a:t></a:r></a:p>"#,
                    xml_esc(line)
                ));
            }
        }
        if body_paras.is_empty() {
            body_paras.push_str("<a:p><a:endParaRPr lang=\"pt-BR\"/></a:p>");
        }
        let slide_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="685800" y="548640"/><a:ext cx="7772400" cy="1143000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="pt-BR" sz="3600" b="1"/><a:t>{title}</a:t></a:r></a:p></p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Body"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="685800" y="1828800"/><a:ext cx="7772400" cy="4343400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{body_paras}</p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sld>"#,
            title = xml_esc(stitle.trim())
        );
        zip.start_file(format!("ppt/slides/slide{i}.xml"), opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(slide_xml.as_bytes()).map_err(|e| e.to_string())?;

        zip.start_file(format!("ppt/slides/_rels/slide{i}.xml.rels"), opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#,
        )
        .map_err(|e| e.to_string())?;
    }

    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Pasta padrão de documentos do usuário (ex.: `~/Documentos` ou `~/Documents` no Linux/Windows/macOS).
pub fn resolve_documents_dir(fallback_data_dir: &Path) -> PathBuf {
    if let Some(dir) = dirs::document_dir() {
        if dir.exists() || std::fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    let fallback = fallback_data_dir.join("documents");
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

/// Sanitiza o título em um nome de arquivo portátil e evita sobrescrever arquivos já existentes.
pub fn build_unique_doc_path(dir: &Path, title: &str, ext: &str) -> PathBuf {
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in title.trim().chars() {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => '_',
        };
        if mapped == '_' {
            if !slug.is_empty() && !prev_sep {
                slug.push('_');
                prev_sep = true;
            }
        } else {
            slug.push(mapped);
            prev_sep = false;
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let clean_slug = slug.trim_matches('_');
    let base = if clean_slug.is_empty() {
        format!("documento_{}", Local::now().format("%Y%m%d_%H%M%S"))
    } else {
        clean_slug.to_string()
    };
    let candidate = dir.join(format!("{}.{}", base, ext));
    if !candidate.exists() {
        return candidate;
    }
    for n in 2..=999 {
        let next = dir.join(format!("{}_{}.{}", base, n, ext));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{}_{}.{}", base, Local::now().format("%H%M%S"), ext))
}

/// Interpreta pedidos naturais para criar documentos (`.docx`, `.xlsx`, `.pptx`, `.md`, `.txt`)
/// em Português, Inglês e Espanhol.
pub fn parse_create_document_command(raw: &str, lower: &str) -> Option<CreateDocumentSpec> {
    let create_verbs = [
        "criar ", "crie ", "cria ", "novo ", "nova ", "gerar ", "gere ", "fazer ", "faça ",
        "faca ", "redigir ", "redija ", "escrever ", "escreva ", "montar ", "monte ",
        "create ", "new ", "make ", "write ", "draft ", "generate ",
        "crear ", "nuevo ", "nueva ", "redactar ", "escribir ",
    ];
    if !create_verbs.iter().any(|v| lower.contains(v)) {
        return None;
    }

    // Identifica o tipo de documento pedido (não dispara para alarmes/diagramas/compromissos).
    let (format, matched_noun) = if contains_any_term(
        lower,
        &["planilha", "spreadsheet", "hoja de cálculo", "hoja de calculo", "excel", ".xlsx", "xlsx"],
    ) {
        (DocumentFormat::Xlsx, true)
    } else if contains_any_term(
        lower,
        &[
            "apresentação",
            "apresentacao",
            "slides",
            "slide",
            "presentation",
            "presentación",
            "presentacion",
            "powerpoint",
            "impress",
            ".pptx",
            "pptx",
        ],
    ) {
        (DocumentFormat::Pptx, true)
    } else if contains_any_term(lower, &["markdown", ".md", "readme"]) {
        (DocumentFormat::Markdown, true)
    } else if contains_any_term(
        lower,
        &[
            "arquivo de texto",
            "arquivo txt",
            "bloco de notas",
            "nota de texto",
            "text file",
            "archivo de texto",
            ".txt",
            " txt",
        ],
    ) {
        (DocumentFormat::Txt, true)
    } else if contains_any_term(
        lower,
        &[
            "documento",
            "doc ",
            "docx",
            ".docx",
            "word",
            "writer",
            "relatório",
            "relatorio",
            "carta ",
            "contrato",
            "currículo",
            "curriculo",
            "ofício",
            "oficio",
            "document",
            "report",
            "informe",
        ],
    ) || lower.ends_with(" doc")
    {
        (DocumentFormat::Docx, true)
    } else {
        (DocumentFormat::Docx, false)
    };

    if !matched_noun {
        return None;
    }

    // Separa corpo explícito se o usuário forneceu "com texto: ...", "com o conteúdo: ...", "com: ...", "dizendo: ..."
    let mut header_part = raw.trim().to_string();
    let mut explicit_body: Option<String> = None;
    for marker in [
        "com o texto:",
        "com texto:",
        "com o conteúdo:",
        "com o conteudo:",
        "com conteúdo:",
        "com conteudo:",
        "escrevendo:",
        "dizendo:",
        "with text:",
        "with content:",
        "con texto:",
        "con contenido:",
        "com:",
    ] {
        if let Some(pos) = lower.find(marker) {
            let after = raw[pos + marker.len()..].trim();
            if !after.is_empty() {
                explicit_body = Some(after.to_string());
                header_part = raw[..pos].trim().to_string();
                break;
            }
        }
    }

    // Detecta se pediu conteúdo sobre um tema ("sobre ...", "about ...")
    let header_lower = header_part.to_lowercase();
    let mut topic: Option<String> = None;
    let mut title = String::new();

    for named_kw in ["chamado ", "chamada ", "com nome ", "intitulado ", "named ", "called ", "llamado ", "llamada "] {
        if let Some(pos) = header_lower.find(named_kw) {
            let rest = header_part[pos + named_kw.len()..].trim();
            let rest_clean = rest
                .split(" sobre ")
                .next()
                .unwrap_or(rest)
                .trim_matches(|c: char| matches!(c, '"' | '\'' | '.' | ',' | '!' | '?'))
                .trim();
            if !rest_clean.is_empty() {
                title = rest_clean.to_string();
            }
        }
    }

    for about_kw in [" sobre ", " about ", " acerca de "] {
        if let Some(pos) = header_lower.find(about_kw) {
            let rest = header_part[pos + about_kw.len()..]
                .trim_matches(|c: char| matches!(c, '"' | '\'' | '.' | ',' | '!' | '?'))
                .trim();
            if !rest.is_empty() {
                topic = Some(rest.to_string());
                if title.is_empty() {
                    title = rest.to_string();
                }
                break;
            }
        }
    }

    // Se ainda não achou título, limpa verbos/palavras de comando e usa o restante (ex.: "criar documento orçamento")
    if title.is_empty() {
        let stripped = strip_doc_command_noise(&header_part);
        // Remove extensão explícita do título se o usuário digitou "notas.txt"
        let stripped_no_ext = stripped
            .strip_suffix(".docx")
            .or_else(|| stripped.strip_suffix(".xlsx"))
            .or_else(|| stripped.strip_suffix(".pptx"))
            .or_else(|| stripped.strip_suffix(".txt"))
            .or_else(|| stripped.strip_suffix(".md"))
            .unwrap_or(&stripped)
            .trim();
        if stripped_no_ext.len() >= 2 {
            title = capitalize_first(stripped_no_ext);
        }
    } else {
        title = capitalize_first(&title);
    }

    if title.is_empty() {
        title = match format {
            DocumentFormat::Docx => format!("Documento {}", Local::now().format("%d-%m-%Y")),
            DocumentFormat::Xlsx => format!("Planilha {}", Local::now().format("%d-%m-%Y")),
            DocumentFormat::Pptx => format!("Apresentação {}", Local::now().format("%d-%m-%Y")),
            DocumentFormat::Markdown => format!("Nota {}", Local::now().format("%d-%m-%Y")),
            DocumentFormat::Txt => format!("Texto {}", Local::now().format("%d-%m-%Y")),
        };
    }

    let generate_with_ai = topic.is_some() && explicit_body.is_none();

    Some(CreateDocumentSpec {
        format,
        title,
        explicit_body,
        topic,
        generate_with_ai,
    })
}

fn contains_any_term(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn strip_doc_command_noise(raw: &str) -> String {
    use once_cell::sync::Lazy;
    use regex::Regex;
    static NOISE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(
            r"(?i)\b(por|favor|please|pode|poderia|consegue|quero|preciso|gostaria|eu|você|voce|criar|crie|cria|novo|nova|gerar|gere|fazer|faça|faca|redigir|redija|escrever|escreva|montar|monte|create|new|make|write|draft|generate|crear|nuevo|nueva|redactar|escribir|um|uma|o|a|os|as|an|the|un|una|de|do|da|dos|das|para|pra|mim|me|documento|document|doc|docx|word|writer|planilha|spreadsheet|excel|xlsx|apresentação|apresentacao|presentation|presentación|presentacion|slides|slide|powerpoint|impress|pptx|arquivo|file|archivo|texto|text|txt|markdown|md|nota|chamado|chamada|nome|named|called)\b",
        )
        .unwrap()
    });
    NOISE
        .replace_all(raw, " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, ':' | '-' | ',' | '.' | '!' | '?' | '"' | '\''))
        .trim()
        .to_string()
}

/// Cria fisicamente o documento solicitado na pasta de Documentos do usuário.
pub fn create_document_file(
    spec: &CreateDocumentSpec,
    generated_content: Option<&str>,
    locale: AppLocale,
    fallback_data_dir: &Path,
) -> Result<CreatedDocumentInfo, String> {
    let docs_dir = resolve_documents_dir(fallback_data_dir);
    let path = build_unique_doc_path(&docs_dir, &spec.title, spec.format.extension());
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("documento")
        .to_string();

    let today = Local::now().format("%d/%m/%Y %H:%M").to_string();
    let date_line = match locale {
        AppLocale::Pt => format!("Criado em {} via Asmonux.Assis", today),
        AppLocale::En => format!("Created on {} via Asmonux.Assis", today),
        AppLocale::Es => format!("Creado el {} vía Asmonux.Assis", today),
    };

    let body_text = spec
        .explicit_body
        .as_deref()
        .or(generated_content)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let paragraphs: Vec<String> = if let Some(text) = body_text {
        let mut lines = vec![date_line.clone(), String::new()];
        for l in text.lines() {
            lines.push(l.trim().to_string());
        }
        lines
    } else {
        match locale {
            AppLocale::Pt => vec![
                date_line.clone(),
                String::new(),
                "## Resumo".to_string(),
                "Escreva aqui os pontos principais deste documento.".to_string(),
                String::new(),
                "## Próximos passos".to_string(),
                "- Item 1".to_string(),
                "- Item 2".to_string(),
            ],
            AppLocale::En => vec![
                date_line.clone(),
                String::new(),
                "## Summary".to_string(),
                "Write the key points of this document here.".to_string(),
                String::new(),
                "## Next steps".to_string(),
                "- Item 1".to_string(),
                "- Item 2".to_string(),
            ],
            AppLocale::Es => vec![
                date_line.clone(),
                String::new(),
                "## Resumen".to_string(),
                "Escribe aquí los puntos principales de este documento.".to_string(),
                String::new(),
                "## Próximos pasos".to_string(),
                "- Punto 1".to_string(),
                "- Punto 2".to_string(),
            ],
        }
    };

    match spec.format {
        DocumentFormat::Docx => {
            write_formatted_docx(&path, Some(&spec.title), &paragraphs)?;
        }
        DocumentFormat::Xlsx => {
            let mut rows: Vec<Vec<String>> = match locale {
                AppLocale::Pt => vec![vec!["Item".into(), "Descrição".into(), "Valor / Status".into()]],
                AppLocale::En => vec![vec!["Item".into(), "Description".into(), "Value / Status".into()]],
                AppLocale::Es => vec![vec!["Elemento".into(), "Descripción".into(), "Valor / Estado".into()]],
            };
            if let Some(text) = body_text {
                for (idx, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
                    let cols: Vec<String> = line
                        .split([';', '|', ','])
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if cols.len() >= 2 {
                        rows.push(cols);
                    } else {
                        rows.push(vec![(idx + 1).to_string(), line.trim().to_string(), String::new()]);
                    }
                }
            } else {
                rows.push(vec!["1".into(), spec.title.clone(), today]);
            }
            write_xlsx_rows(&path, "Dados", &rows)?;
        }
        DocumentFormat::Pptx => {
            let mut slides: Vec<(String, Vec<String>)> = vec![(spec.title.clone(), vec![date_line])];
            if let Some(text) = body_text {
                let items: Vec<String> = text
                    .lines()
                    .map(|l| l.trim().trim_start_matches('#').trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                for chunk in items.chunks(4) {
                    let slide_title = chunk.first().cloned().unwrap_or_else(|| spec.title.clone());
                    let bullets = if chunk.len() > 1 {
                        chunk[1..].to_vec()
                    } else {
                        chunk.to_vec()
                    };
                    slides.push((slide_title, bullets));
                }
            } else {
                let (s2_title, s2_bullets) = match locale {
                    AppLocale::Pt => (
                        "Tópicos Principais".to_string(),
                        vec!["• Ponto 1".to_string(), "• Ponto 2".to_string(), "• Ponto 3".to_string()],
                    ),
                    AppLocale::En => (
                        "Key Topics".to_string(),
                        vec!["• Point 1".to_string(), "• Point 2".to_string(), "• Point 3".to_string()],
                    ),
                    AppLocale::Es => (
                        "Temas Principales".to_string(),
                        vec!["• Punto 1".to_string(), "• Punto 2".to_string(), "• Punto 3".to_string()],
                    ),
                };
                slides.push((s2_title, s2_bullets));
            }
            write_minimal_pptx(&path, &slides)?;
        }
        DocumentFormat::Markdown => {
            let mut out = format!("# {}\n\n", spec.title);
            for p in &paragraphs {
                out.push_str(p);
                out.push('\n');
            }
            std::fs::write(&path, out).map_err(|e| e.to_string())?;
        }
        DocumentFormat::Txt => {
            let mut out = format!("{}\n{}\n\n", spec.title, "=".repeat(spec.title.chars().count().min(48)));
            for p in &paragraphs {
                out.push_str(p.trim_start_matches('#').trim());
                out.push('\n');
            }
            std::fs::write(&path, out).map_err(|e| e.to_string())?;
        }
    }

    Ok(CreatedDocumentInfo {
        file_path: path.display().to_string(),
        file_name,
        format: spec.format,
        title: spec.title.clone(),
    })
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

        let pptx_path = dir.path().join("slides.pptx");
        write_minimal_pptx(
            &pptx_path,
            &[("Asmonux.Assis".into(), vec!["Slide 1 ok".into()])],
        )
        .unwrap();
        let read_p = read_office_document(&pptx_path).unwrap();
        assert_eq!(read_p.format, "pptx");
        assert!(read_p.preview_text.contains("Asmonux.Assis"));
    }

    #[test]
    fn parses_natural_document_creation_commands() {
        let doc = parse_create_document_command(
            "criar um documento chamado relatório semanal",
            "criar um documento chamado relatório semanal",
        )
        .unwrap();
        assert_eq!(doc.format, DocumentFormat::Docx);
        assert_eq!(doc.title, "Relatório semanal");
        assert!(!doc.generate_with_ai);

        let topic_doc = parse_create_document_command(
            "criar um documento sobre segurança no Linux",
            "criar um documento sobre segurança no linux",
        )
        .unwrap();
        assert_eq!(topic_doc.format, DocumentFormat::Docx);
        assert!(topic_doc.generate_with_ai);
        assert_eq!(topic_doc.topic.as_deref(), Some("segurança no Linux"));

        let body_doc = parse_create_document_command(
            "criar arquivo notas.txt com texto: Comprar café e revisar PR",
            "criar arquivo notas.txt com texto: comprar café e revisar pr",
        )
        .unwrap();
        assert_eq!(body_doc.format, DocumentFormat::Txt);
        assert_eq!(body_doc.explicit_body.as_deref(), Some("Comprar café e revisar PR"));

        let sheet = parse_create_document_command(
            "criar uma planilha orçamento mensal",
            "criar uma planilha orçamento mensal",
        )
        .unwrap();
        assert_eq!(sheet.format, DocumentFormat::Xlsx);

        let deck = parse_create_document_command(
            "criar uma apresentação sobre Asmonux",
            "criar uma apresentação sobre asmonux",
        )
        .unwrap();
        assert_eq!(deck.format, DocumentFormat::Pptx);
        assert!(deck.generate_with_ai);
    }
}
