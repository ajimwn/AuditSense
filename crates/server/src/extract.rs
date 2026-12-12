use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::OnceLock;
use zip::ZipArchive;

pub const MAX_UPLOAD_FILE_BYTES: usize = 10 * 1024 * 1024;
const MAX_DOCX_XML_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug)]
pub enum ExtractError {
    UnsupportedFormat(String),
    FileTooLarge(String),
    InvalidContent(String),
    ExtractionFailed(String),
}

impl ExtractError {
    pub fn message(&self) -> &str {
        match self {
            Self::UnsupportedFormat(m)
            | Self::FileTooLarge(m)
            | Self::InvalidContent(m)
            | Self::ExtractionFailed(m) => m,
        }
    }
}

pub enum EvidenceContent {
    Text(String),
}

pub fn validate_and_extract_document(
    filename: &str,
    content_type: Option<&str>,
    bytes: &[u8],
) -> Result<(String, &'static str), ExtractError> {
    let clean_name = validate_filename_only(filename)?;
    if bytes.is_empty() {
        return Err(ExtractError::InvalidContent(
            "Uploaded file is empty.".to_string(),
        ));
    }
    if bytes.len() > MAX_UPLOAD_FILE_BYTES {
        return Err(ExtractError::FileTooLarge(format!(
            "File '{clean_name}' exceeds the 10 MB upload size limit."
        )));
    }

    let lower = clean_name.to_ascii_lowercase();
    if let Some(ct) = content_type {
        let ct_lower = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let blocked_mime = !ct_lower.is_empty()
            && (ct_lower.starts_with("text/html")
                || ct_lower.contains("javascript")
                || ct_lower.contains("x-msdownload")
                || ct_lower.contains("x-executable")
                || ct_lower.contains("x-sh")
                || ct_lower.starts_with("image/")
                || ct_lower.starts_with("video/")
                || ct_lower.starts_with("audio/"));
        if blocked_mime {
            return Err(ExtractError::UnsupportedFormat(format!(
                "Blocked MIME type '{ct_lower}'. Only PDF, DOCX, and TXT files are permitted."
            )));
        }
    }

    if lower.ends_with(".pdf") {
        if !bytes.starts_with(b"%PDF-") {
            return Err(ExtractError::InvalidContent(
                "Invalid PDF header: uploaded file does not match PDF magic bytes (%PDF-)."
                    .to_string(),
            ));
        }
        let raw = pdf_extract::extract_text_from_mem(bytes)
            .map_err(|e| ExtractError::ExtractionFailed(format!("PDF extraction error: {e}")))?;
        Ok((sanitize_extracted_text(&raw), "application/pdf"))
    } else if lower.ends_with(".docx") {
        if !bytes.starts_with(b"PK\x03\x04") {
            return Err(ExtractError::InvalidContent(
                "Invalid DOCX container: uploaded file does not match ZIP/OOXML magic bytes."
                    .to_string(),
            ));
        }
        let raw = extract_docx_text(bytes)?;
        Ok((
            sanitize_extracted_text(&raw),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ))
    } else if lower.ends_with(".txt") {
        if bytes.contains(&0)
            || bytes.starts_with(b"MZ")
            || bytes.starts_with(b"\x7fELF")
            || bytes.starts_with(b"#!")
            || bytes.starts_with(b"\xfe\xed\xfa")
            || bytes.starts_with(b"\xcf\xfa\xed\xfe")
            || bytes.starts_with(b"%PDF-")
            || bytes.starts_with(b"PK\x03\x04")
        {
            return Err(ExtractError::InvalidContent(
                "Rejected binary or spoofed executable content inside .txt file.".to_string(),
            ));
        }
        let utf8 = std::str::from_utf8(bytes).map_err(|_| {
            ExtractError::InvalidContent("TXT file must contain valid UTF-8 text.".to_string())
        })?;
        Ok((sanitize_extracted_text(utf8), "text/plain"))
    } else {
        Err(ExtractError::UnsupportedFormat(
            "Unsupported file format. Only sanitized PDF, DOCX, and TXT files are permitted."
                .to_string(),
        ))
    }
}

pub fn extract_text_from_bytes(filename: &str, bytes: &[u8]) -> Result<String, ExtractError> {
    let (text, _) = validate_and_extract_document(filename, None, bytes)?;
    Ok(text)
}

pub fn extract_evidence_content(
    filename: &str,
    content_type: Option<&str>,
    bytes: &[u8],
) -> Result<(EvidenceContent, &'static str), ExtractError> {
    let (text, mime) = validate_and_extract_document(filename, content_type, bytes)?;
    Ok((EvidenceContent::Text(text), mime))
}

fn validate_filename_only(filename: &str) -> Result<String, ExtractError> {
    if filename.trim().is_empty()
        || filename.contains('\0')
        || filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
    {
        return Err(ExtractError::UnsupportedFormat(
            "Invalid or unsafe filename detected.".to_string(),
        ));
    }
    let clean = Path::new(filename)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| ExtractError::UnsupportedFormat("Invalid filename.".to_string()))?;
    Ok(clean.to_string())
}

pub fn sanitize_extracted_text(input: &str) -> String {
    static SCRIPT_RE: OnceLock<Regex> = OnceLock::new();
    static STYLE_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();

    let script_re =
        SCRIPT_RE.get_or_init(|| Regex::new(r"(?is)<script\b[^>]*>.*?</script>").unwrap());
    let style_re = STYLE_RE.get_or_init(|| Regex::new(r"(?is)<style\b[^>]*>.*?</style>").unwrap());
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"(?s)<[^>]+>").unwrap());

    let no_scripts = script_re.replace_all(input, " ");
    let no_styles = style_re.replace_all(&no_scripts, " ");
    let no_tags = tag_re.replace_all(&no_styles, " ");

    no_tags
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\r' || *c == '\t')
        .collect::<String>()
        .trim()
        .to_string()
}

fn extract_docx_text(bytes: &[u8]) -> Result<String, ExtractError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|e| ExtractError::InvalidContent(format!("Invalid DOCX archive: {e}")))?;

    let doc_xml = archive
        .by_name("word/document.xml")
        .map_err(|e| ExtractError::InvalidContent(format!("Missing word/document.xml: {e}")))?;

    if doc_xml.size() > MAX_DOCX_XML_BYTES {
        return Err(ExtractError::FileTooLarge(
            "DOCX inner XML exceeds maximum decompressed safety limit.".to_string(),
        ));
    }

    let mut xml_bytes = Vec::new();
    doc_xml
        .take(MAX_DOCX_XML_BYTES + 1)
        .read_to_end(&mut xml_bytes)
        .map_err(|e| ExtractError::ExtractionFailed(format!("Failed reading document.xml: {e}")))?;
    if xml_bytes.len() as u64 > MAX_DOCX_XML_BYTES {
        return Err(ExtractError::FileTooLarge(
            "DOCX inner XML exceeded maximum decompressed safety limit.".to_string(),
        ));
    }
    let xml_content = String::from_utf8(xml_bytes).map_err(|_| {
        ExtractError::InvalidContent("DOCX document.xml is not valid UTF-8.".to_string())
    })?;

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
        assert!(matches!(
            extract_text_from_bytes("script.html", b"<html><script>alert(1)</script></html>"),
            Err(ExtractError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn rejects_spoofed_magic_bytes_oversized_and_sanitizes_scripts() {
        assert!(matches!(
            validate_and_extract_document("fake.pdf", Some("application/pdf"), b"NOT_A_PDF"),
            Err(ExtractError::InvalidContent(_))
        ));
        assert!(matches!(
            validate_and_extract_document("fake.docx", None, b"NOT_A_ZIP"),
            Err(ExtractError::InvalidContent(_))
        ));
        assert!(matches!(
            validate_and_extract_document("payload.txt", Some("text/plain"), b"MZ\x90\x00binary"),
            Err(ExtractError::InvalidContent(_))
        ));
        assert!(matches!(
            validate_and_extract_document("../escape.txt", None, b"hello"),
            Err(ExtractError::UnsupportedFormat(_))
        ));
        assert!(matches!(
            validate_and_extract_document(
                "huge.txt",
                Some("text/plain"),
                &vec![b'a'; MAX_UPLOAD_FILE_BYTES + 1]
            ),
            Err(ExtractError::FileTooLarge(_))
        ));

        let cleaned = extract_text_from_bytes(
            "notes.txt",
            b"MFA required<script>alert('xss')</script> <b>for all users</b>.",
        )
        .unwrap();
        assert!(!cleaned.contains("<script"));
        assert!(!cleaned.contains("<b>"));
        assert!(cleaned.contains("MFA required"));
        assert!(cleaned.contains("for all users"));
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
