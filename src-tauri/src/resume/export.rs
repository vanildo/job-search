//! ATS-friendly exports: plain single-column DOCX and PDF with real, selectable text.
use std::io::Write;

enum Line<'a> {
    Heading(&'a str),
    Bullet(&'a str),
    Text(&'a str),
    Blank,
}

fn classify(l: &str) -> Line<'_> {
    let t = l.trim();
    if t.is_empty() {
        Line::Blank
    } else if t.starts_with('#') {
        Line::Heading(t.trim_start_matches('#').trim())
    } else if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        Line::Bullet(r.trim())
    } else {
        Line::Text(t)
    }
}

fn strip_emphasis(s: &str) -> String {
    s.replace("**", "").replace("__", "")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn to_docx(text: &str) -> Vec<u8> {
    let mut body = String::new();
    for l in text.lines() {
        match classify(l) {
            Line::Blank => body.push_str("<w:p/>"),
            Line::Heading(h) => body.push_str(&format!(
                "<w:p><w:r><w:rPr><w:b/><w:sz w:val=\"26\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                xml_escape(&strip_emphasis(h))
            )),
            Line::Bullet(t) => body.push_str(&format!(
                "<w:p><w:r><w:t xml:space=\"preserve\">\u{2022} {}</w:t></w:r></w:p>",
                xml_escape(&strip_emphasis(t))
            )),
            Line::Text(t) => body.push_str(&format!(
                "<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                xml_escape(&strip_emphasis(t))
            )),
        }
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}\
<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr>\
</w:body></w:document>"
    );
    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
</Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";

    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in [("[Content_Types].xml", content_types), ("_rels/.rels", rels), ("word/document.xml", document.as_str())] {
            z.start_file(name, opts).expect("zip entry");
            z.write_all(data.as_bytes()).expect("zip write");
        }
        z.finish().expect("zip finish");
    }
    buf.into_inner()
}

// ---- PDF (Helvetica, WinAnsi) ----

const PAGE_W: f32 = 595.0;
const PAGE_H: f32 = 842.0;
const MARGIN: f32 = 54.0;
const LINE_H: f32 = 14.0;
const WRAP_AT: usize = 92;

/// Map a char to a WinAnsi byte; unsupported chars become '?'.
fn winansi(c: char) -> u8 {
    match c {
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2026}' => 0x85,
        '\u{20AC}' => 0x80,
        c if (c as u32) < 0x100 => c as u8,
        _ => b'?',
    }
}

fn pdf_string(s: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for c in s.chars() {
        let b = winansi(c);
        match b {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(b);
            }
            0x20..=0x7E => out.push(b),
            _ => out.extend(format!("\\{:03o}", b).bytes()),
        }
    }
    out.push(b')');
    out
}

fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for w in s.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > width {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

pub fn to_pdf(text: &str) -> Vec<u8> {
    // (bold, text) per output line
    let mut rows: Vec<(bool, String)> = Vec::new();
    for l in text.lines() {
        match classify(l) {
            Line::Blank => rows.push((false, String::new())),
            Line::Heading(h) => rows.extend(wrap(&strip_emphasis(h), WRAP_AT).into_iter().map(|t| (true, t))),
            Line::Bullet(t) => {
                for (i, w) in wrap(&strip_emphasis(t), WRAP_AT - 2).into_iter().enumerate() {
                    rows.push((false, if i == 0 { format!("\u{2022} {w}") } else { format!("  {w}") }));
                }
            }
            Line::Text(t) => rows.extend(wrap(&strip_emphasis(t), WRAP_AT).into_iter().map(|t| (false, t))),
        }
    }
    let per_page = ((PAGE_H - 2.0 * MARGIN) / LINE_H) as usize;
    let pages: Vec<&[(bool, String)]> = if rows.is_empty() { vec![&[][..]] } else { rows.chunks(per_page).collect() };

    // Objects: 1 catalog, 2 pages, 3 regular font, 4 bold font, then (page, content) pairs.
    let first_page_obj = 5;
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", first_page_obj + 2 * i)).collect();
    let mut objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    for (i, page) in pages.iter().enumerate() {
        let content_obj = first_page_obj + 2 * i + 1;
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_obj} 0 R >>"
            )
            .into_bytes(),
        );
        let mut stream: Vec<u8> = Vec::new();
        let mut y = PAGE_H - MARGIN;
        for (bold, line) in page.iter() {
            if !line.is_empty() {
                let font = if *bold { "F2 12" } else { "F1 10.5" };
                stream.extend(format!("BT /{font} Tf {MARGIN} {y} Td ").bytes());
                stream.extend(pdf_string(line));
                stream.extend(b" Tj ET\n");
            }
            y -= LINE_H;
        }
        let mut obj = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        obj.extend(stream);
        obj.extend(b"\nendstream");
        objs.push(obj);
    }

    let mut out: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Jane Doe\njane@x.com\n\n## Experience\n- Built **fast** systems & tools (2020–2024)\n- Café <menu> \\ ops\n";

    #[test]
    fn docx_round_trips_through_the_importer() {
        let back = crate::resume::import::docx_text(&to_docx(SAMPLE)).unwrap();
        assert!(back.contains("Jane Doe") && back.contains("Experience"), "{back}");
        assert!(back.contains("\u{2022} Built fast systems & tools"), "{back}");
        assert!(back.contains("Café <menu>"), "{back}");
    }

    #[test]
    fn pdf_is_well_formed_and_text_is_extractable() {
        let pdf = to_pdf(SAMPLE);
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
        let text = pdf_extract::extract_text_from_mem(&pdf).unwrap();
        assert!(text.contains("Jane Doe") && text.contains("Experience"), "{text}");
        assert!(text.contains("Caf"), "{text}");
    }

    #[test]
    fn pdf_paginates_long_resumes() {
        let long = "word ".repeat(40).trim().to_string();
        let doc = (0..200).map(|_| long.clone()).collect::<Vec<_>>().join("\n");
        let pdf = to_pdf(&doc);
        let pages = String::from_utf8_lossy(&pdf).matches("/Type /Page ").count();
        assert!(pages > 1, "pages = {pages}");
        assert!(pdf_extract::extract_text_from_mem(&pdf).is_ok());
    }

    #[test]
    fn pdf_xref_offsets_point_at_objects() {
        let pdf = to_pdf(SAMPLE);
        let s = String::from_utf8_lossy(&pdf).to_string();
        let xref_pos = s.rfind("startxref\n").unwrap();
        let start: usize = s[xref_pos + 10..].lines().next().unwrap().parse().unwrap();
        assert!(s[start..].starts_with("xref"));
        let first_entry = s[start..].lines().nth(3).unwrap();
        let off: usize = first_entry[..10].parse().unwrap();
        assert!(s[off..].starts_with("1 0 obj"));
    }
}
