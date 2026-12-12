//! Bounded PDF 1.4 with standard Courier fonts; unsupported glyphs fail closed.
use crate::structured_store::Content;
use std::fmt::Write;
fn line_bytes(s: &str) -> Result<String, String> {
    let mut hex = String::new();
    for c in s.chars() {
        let n = u32::from(c);
        if !(32..=126).contains(&n) && !(160..=255).contains(&n) {
            return Err("PDF standard-font export supports printable Latin-1 only; use editable presentation or text for other scripts.".into());
        }
        write!(hex, "{n:02X}").unwrap();
    }
    Ok(hex)
}
fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in s.replace('\t', "    ").split('\n') {
        let mut current = String::new();
        for c in line.chars() {
            if current.chars().count() >= width {
                out.push(std::mem::take(&mut current));
            }
            current.push(c);
        }
        out.push(current);
    }
    out
}
type Line = (String, u32, bool);
fn page_stream(lines: &[Line], height: u32) -> Result<String, String> {
    let mut out = String::new();
    let mut y = height - 54;
    for (line, size, bold) in lines {
        if y < 42 {
            return Err("Content exceeds page height.".into());
        }
        writeln!(
            out,
            "BT /{} {} Tf 0.12 0.15 0.20 rg 48 {} Td <{}> Tj ET",
            if *bold { "F2" } else { "F1" },
            size,
            y,
            line_bytes(line)?
        )
        .unwrap();
        y = y.checked_sub(size + 8).ok_or("Page overflow.")?;
    }
    Ok(out)
}
pub fn render(content: &Content) -> Result<Vec<u8>, String> {
    content.validate()?;
    let (w, h, pages) = match content {
        Content::Document(d) => {
            let mut lines: Vec<Line> = wrap(&d.title, 43)
                .into_iter()
                .map(|s| (s, 20, true))
                .collect();
            for b in &d.blocks {
                use crate::document_block_model::BlockKind::*;
                let (size, width, bold) = if b.kind == Heading {
                    (15, 56, true)
                } else {
                    (11, 76, false)
                };
                let text = if b.kind == Bullet {
                    format!("- {}", b.text)
                } else {
                    b.text.clone()
                };
                lines.push(("".into(), 6, false));
                lines.extend(wrap(&text, width).into_iter().map(|s| (s, size, bold)));
            }
            let mut pages = Vec::new();
            let mut page = Vec::new();
            let mut used = 0;
            for line in lines {
                let step = line.1 + 8;
                if used + step > 690 && !page.is_empty() {
                    pages.push(std::mem::take(&mut page));
                    used = 0;
                }
                used += step;
                page.push(line);
            }
            if !page.is_empty() {
                pages.push(page);
            }
            (612, 792, pages)
        }
        Content::Presentation(d) => {
            let mut pages = Vec::new();
            for s in &d.slides {
                let mut page: Vec<Line> = wrap(&s.title, 45)
                    .into_iter()
                    .map(|s| (s, 30, true))
                    .collect();
                page.push(("".into(), 10, false));
                for bullet in &s.bullets {
                    page.extend(
                        wrap(&format!("- {bullet}"), 64)
                            .into_iter()
                            .map(|s| (s, 21, false)),
                    );
                }
                pages.push(page);
            }
            (960, 540, pages)
        }
    };
    if pages.is_empty() || pages.len() > 200 {
        return Err("Export exceeds 200 pages.".into());
    }
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            pages.len(),
            (0..pages.len())
                .map(|i| format!("{} 0 R", 5 + i * 2))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>"
            .into(),
    ];
    for (i, page) in pages.iter().enumerate() {
        let stream = page_stream(page, h)?;
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",6+i*2));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}endstream",
            stream.len(),
            stream
        ));
    }
    let mut out = "%PDF-1.4\n".to_owned();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        writeln!(out, "{} 0 obj\n{}\nendobj", i + 1, o).unwrap();
    }
    let xref = out.len();
    writeln!(out, "xref\n0 {}\n0000000000 65535 f ", offsets.len() + 1).unwrap();
    for offset in offsets {
        writeln!(out, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
        objects.len() + 1
    )
    .unwrap();
    if out.len() > 2 * 1024 * 1024 {
        return Err("PDF exceeds 2 MiB.".into());
    }
    Ok(out.into_bytes())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_pages_and_content_are_literal() {
        let doc = Content::starter(false);
        let bytes = render(&doc).unwrap();
        let s = String::from_utf8(bytes).unwrap();
        assert!(s.starts_with("%PDF-1.4"));
        assert!(s.contains("/Count 1"));
        assert!(s.contains("53756D6D617279"));
        let mut doc = doc;
        let Content::Document(d) = &mut doc else {
            panic!()
        };
        d.blocks[0].text = "α".into();
        assert!(render(&doc).is_err());
        let deck = render(&Content::starter(true)).unwrap();
        assert!(
            String::from_utf8(deck)
                .unwrap()
                .contains("/MediaBox [0 0 960 540]")
        );
    }
}
