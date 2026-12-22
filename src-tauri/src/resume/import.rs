use std::io::Read;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("unsupported file type (use .pdf, .docx, .md or .txt)")]
    Unsupported,
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not parse file: {0}")]
    Parse(String),
}

impl serde::Serialize for ImportError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub fn import_file(path: &Path) -> Result<String, ImportError> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    match ext.as_str() {
        "md" | "txt" => Ok(std::fs::read_to_string(path)?),
        "pdf" => pdf_extract::extract_text(path)
            .map(|t| normalize(&t))
            .map_err(|e| ImportError::Parse(e.to_string())),
        "docx" => docx_text(&std::fs::read(path)?),
        _ => Err(ImportError::Unsupported),
    }
}

fn normalize(t: &str) -> String {
    let lines: Vec<&str> = t.lines().map(str::trim_end).collect();
    let mut out = String::new();
    let mut blank = 0;
    for l in lines {
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 { continue; }
        } else {
            blank = 0;
        }
        out.push_str(l);
        out.push('\n');
    }
    out.trim().to_string()
}

pub fn docx_text(bytes: &[u8]) -> Result<String, ImportError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| ImportError::Parse(e.to_string()))?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|e| ImportError::Parse(e.to_string()))?
        .read_to_string(&mut xml)?;
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(&xml);
    let (mut out, mut in_t) = (String::new(), false);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "t" => in_t = true,
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "t" => in_t = false,
                "p" => out.push('\n'),
                _ => {}
            },
            Ok(Event::Empty(e)) if matches!(e.local_name().as_ref(), "br" | "tab") => out.push(' '),
            Ok(Event::Text(t)) if in_t => out.push_str(&t.xml10_content()),
            // Entities such as &amp; arrive as separate events.
            Ok(Event::GeneralRef(r)) if in_t => {
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    out.push(c);
                } else {
                    match &*r {
                        "amp" => out.push('&'),
                        "lt" => out.push('<'),
                        "gt" => out.push('>'),
                        "quot" => out.push('"'),
                        "apos" => out.push('\''),
                        _ => {}
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(ImportError::Parse(e.to_string())),
            _ => {}
        }
    }
    Ok(normalize(&out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extracts_docx_paragraphs() {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(br#"<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>Experience</w:t></w:r></w:p><w:p><w:r><w:t>Rust &amp; </w:t></w:r><w:r><w:t>dev</w:t></w:r></w:p></w:body></w:document>"#).unwrap();
            z.finish().unwrap();
        }
        assert_eq!(docx_text(&buf.into_inner()).unwrap(), "Experience\nRust & dev");
    }

    #[test]
    fn rejects_unknown_extension() {
        assert!(matches!(import_file(Path::new("a.exe")), Err(ImportError::Unsupported)));
    }
}
