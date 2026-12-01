use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::{Cursor, Read};
use zip::ZipArchive;

#[derive(Debug)]
pub enum ExtractError {
    UnsupportedFormat(String),
    ExtractionFailed(String),
}

pub enum EvidenceContent {
    Text(String),
    NonTextArtifact(String),
}

pub fn extract_text_from_bytes(filename: &str, bytes: &[u8]) -> Result<String, ExtractError> {
    let lower = filename.to_lowercase();
    if lower.ends_with(".pdf") {
        pdf_extract::extract_text_from_mem(bytes)
            .map_err(|e| ExtractError::ExtractionFailed(format!("PDF extraction error: {e}")))
    } else if lower.ends_with(".docx") {
        extract_docx_text(bytes)
    } else if lower.ends_with(".txt")
        || lower.ends_with(".md")
        || lower.ends_with(".csv")
        || lower.ends_with(".json")
        || lower.ends_with(".log")
        || lower.ends_with(".yaml")
        || lower.ends_with(".yml")
        || lower.ends_with(".xml")
    {
        Ok(String::from_utf8_lossy(bytes).into_owned())
    } else {
        Err(ExtractError::UnsupportedFormat(
            "Unsupported file format. Please upload PDF, DOCX, TXT, MD, CSV, or JSON.".to_string(),
        ))
    }
}

pub fn extract_evidence_content(filename: &str, bytes: &[u8]) -> Result<EvidenceContent, ExtractError> {
    let lower = filename.to_lowercase();
    if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".svg")
    {
        return Ok(EvidenceContent::NonTextArtifact(
            "Visual screenshot / diagram evidence attached for auditor inspection.".to_string(),
        ));
    }
    if lower.ends_with(".xlsx") || lower.ends_with(".xls") || lower.ends_with(".zip") {
        return Ok(EvidenceContent::NonTextArtifact(
            "Structured archive / spreadsheet evidence package attached.".to_string(),
        ));
    }

    match extract_text_from_bytes(filename, bytes) {
        Ok(text) => Ok(EvidenceContent::Text(text)),
        Err(ExtractError::UnsupportedFormat(_)) => Ok(EvidenceContent::NonTextArtifact(
            "Supporting audit artifact attached.".to_string(),
        )),
        Err(e) => Err(e),
    }
}

fn extract_docx_text(bytes: &[u8]) -> Result<String, ExtractError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|e| ExtractError::ExtractionFailed(format!("Invalid DOCX archive: {e}")))?;

    let mut doc_xml = archive
        .by_name("word/document.xml")
        .map_err(|e| ExtractError::ExtractionFailed(format!("Missing document.xml: {e}")))?;

    let mut xml_content = String::new();
    doc_xml
        .read_to_string(&mut xml_content)
        .map_err(|e| ExtractError::ExtractionFailed(format!("Failed reading document.xml: {e}")))?;

    let mut reader = Reader::from_str(&xml_content);
    reader.config_mut().trim_text(false);

    let mut paragraphs: Vec<String> = Vec::new();
    let mut current_para = String::new();
    let mut in_text_node = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let qname = e.name();
                let name = qname.as_ref();
                if name == "w:t" || name == "t" {
                    in_text_node = true;
                } else if name == "w:p" || name == "p" {
                    current_para.clear();
                } else if name == "w:tab" {
                    current_para.push('\t');
                } else if name == "w:br" {
                    current_para.push('\n');
                }
            }
            Ok(Event::Empty(ref e)) => {
                let qname = e.name();
                let name = qname.as_ref();
                if name == "w:tab" {
                    current_para.push('\t');
                } else if name == "w:br" {
                    current_para.push('\n');
                }
            }
            Ok(Event::Text(e)) => {
                if in_text_node {
                    let raw = e.xml10_content();
                    match quick_xml::escape::unescape(&raw) {
                        Ok(decoded) => current_para.push_str(&decoded),
                        Err(_) => current_para.push_str(&raw),
                    }
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_text_node {
                    if let Ok(Some(ch)) = e.resolve_char_ref() {
                        current_para.push(ch);
                    } else if let Some(entity) =
                        quick_xml::escape::resolve_xml_entity(&e.xml10_content())
                    {
                        current_para.push_str(entity);
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let qname = e.name();
                let name = qname.as_ref();
                if name == "w:t" || name == "t" {
                    in_text_node = false;
                } else if name == "w:p" || name == "p" {
                    if !current_para.trim().is_empty() {
                        paragraphs.push(current_para.clone());
                    }
                    current_para.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(ExtractError::ExtractionFailed(format!(
                    "DOCX XML parse error: {e}"
                )));
            }
            _ => {}
        }
    }

    Ok(paragraphs.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    #[test]
    fn extracts_txt_and_rejects_unknown_ext() {
        let txt = extract_text_from_bytes("policy.txt", b"Information security policy").unwrap();
        assert_eq!(txt, "Information security policy");
        assert!(matches!(
            extract_text_from_bytes("policy.exe", b"123"),
            Err(ExtractError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn evidence_extractor_handles_screenshots() {
        let res = extract_evidence_content("mfa_settings.png", &[137, 80, 78, 71]).unwrap();
        assert!(matches!(res, EvidenceContent::NonTextArtifact(_)));
    }

    #[test]
    fn extracts_docx_paragraphs() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut buf);
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
                <w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
                  <w:body>
                    <w:p><w:r><w:t>Access Control &amp; Policy</w:t></w:r></w:p>
                    <w:p><w:r><w:t>All employees must follow MFA.</w:t></w:r></w:p>
                  </w:body>
                </w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let extracted = extract_text_from_bytes("test.docx", buf.get_ref()).unwrap();
        assert_eq!(
            extracted,
            "Access Control & Policy\nAll employees must follow MFA."
        );
    }
}
