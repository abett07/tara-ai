//! Minimal editable ODF presentation, stored ZIP entries and escaped XML.
use crate::presentation_slide_model::{SlideDeck, validate_deck};
use std::fmt::Write;
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
const MIME: &str = "application/vnd.oasis.opendocument.presentation";
const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.2""#;
fn frame(out: &mut String, name: &str, y: &str, h: &str, paragraphs: &[String], style: &str) {
    write!(out,r#"<draw:frame draw:name="{}" svg:x="1.5cm" svg:y="{y}" svg:width="25cm" svg:height="{h}"><draw:text-box>"#,xml(name)).unwrap();
    for p in paragraphs {
        write!(
            out,
            r#"<text:p text:style-name="{style}">{}</text:p>"#,
            xml(p)
        )
        .unwrap();
    }
    out.push_str("</draw:text-box></draw:frame>");
}
fn u16le(v: &mut Vec<u8>, n: u16) {
    v.extend(n.to_le_bytes());
}
fn u32le(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_le_bytes());
}
// Only fixed internal names, stored entries, no ZIP64, no compression or external files.
pub(crate) fn zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = u32::try_from(out.len()).map_err(|_| "Archive limit.")?;
        let size = u32::try_from(data.len()).map_err(|_| "Archive limit.")?;
        let len = u16::try_from(name.len()).map_err(|_| "Archive name limit.")?;
        let crc = crc32fast::hash(data);
        u32le(&mut out, 0x04034b50);
        for n in [20, 0, 0, 0, 33] {
            u16le(&mut out, n);
        }
        for n in [crc, size, size] {
            u32le(&mut out, n);
        }
        u16le(&mut out, len);
        u16le(&mut out, 0);
        out.extend(name.as_bytes());
        out.extend(*data);
        u32le(&mut central, 0x02014b50);
        for n in [20, 20, 0, 0, 0, 33] {
            u16le(&mut central, n);
        }
        for n in [crc, size, size] {
            u32le(&mut central, n);
        }
        for n in [len, 0, 0, 0, 0] {
            u16le(&mut central, n);
        }
        u32le(&mut central, 0);
        u32le(&mut central, offset);
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    let size = central.len() as u32;
    out.extend(central);
    u32le(&mut out, 0x06054b50);
    for n in [0, 0, entries.len() as u16, entries.len() as u16] {
        u16le(&mut out, n);
    }
    u32le(&mut out, size);
    u32le(&mut out, start);
    u16le(&mut out, 0);
    if out.len() > 2 * 1024 * 1024 {
        return Err("Presentation exceeds 2 MiB.".into());
    }
    Ok(out)
}
pub fn render(deck: &SlideDeck) -> Result<Vec<u8>, String> {
    validate_deck(deck).map_err(str::to_owned)?;
    if deck
        .slides
        .iter()
        .flat_map(|s| {
            std::iter::once(s.title.as_str())
                .chain(s.bullets.iter().map(String::as_str))
                .chain(s.speaker_notes.as_deref())
        })
        .any(|s| s.chars().any(|c| matches!(c, '\u{fffe}' | '\u{ffff}')))
    {
        return Err("Text contains an invalid XML character.".into());
    }
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles {NS}><office:styles><style:style style:name="Title" style:family="paragraph"><style:text-properties fo:font-size="28pt" fo:font-weight="bold"/></style:style><style:style style:name="Body" style:family="paragraph"><style:text-properties fo:font-size="18pt"/></style:style></office:styles><office:automatic-styles><style:page-layout style:name="Page"><style:page-layout-properties fo:page-width="28cm" fo:page-height="15.75cm" style:print-orientation="landscape"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name="Master" style:page-layout-name="Page"/></office:master-styles></office:document-styles>"#
    );
    let mut content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {NS}><office:body><office:presentation>"#
    );
    for s in &deck.slides {
        write!(
            content,
            r#"<draw:page draw:name="Slide {}" draw:master-page-name="Master">"#,
            s.id
        )
        .unwrap();
        frame(
            &mut content,
            "Title",
            "1cm",
            "3cm",
            std::slice::from_ref(&s.title),
            "Title",
        );
        frame(
            &mut content,
            "Body",
            "4cm",
            "10cm",
            &s.bullets
                .iter()
                .map(|b| format!("- {b}"))
                .collect::<Vec<_>>(),
            "Body",
        );
        if let Some(notes) = &s.speaker_notes {
            content.push_str("<presentation:notes>");
            frame(
                &mut content,
                "Notes",
                "1cm",
                "10cm",
                &notes.split('\n').map(str::to_owned).collect::<Vec<_>>(),
                "Body",
            );
            content.push_str("</presentation:notes>");
        }
        content.push_str("</draw:page>");
    }
    content.push_str("</office:presentation></office:body></office:document-content>");
    let manifest = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2"><manifest:file-entry manifest:full-path="/" manifest:media-type="{MIME}" manifest:version="1.2"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/></manifest:manifest>"#
    );
    zip(&[
        ("mimetype", MIME.as_bytes()),
        ("content.xml", content.as_bytes()),
        ("styles.xml", styles.as_bytes()),
        ("META-INF/manifest.xml", manifest.as_bytes()),
    ])
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::structured_store::Content;
    #[test]
    fn exported_fixture_has_real_zip_and_escaped_xml() {
        let Content::Presentation(mut d) = Content::starter(true) else {
            panic!()
        };
        d.slides[0].title = "Synthetic <slide> & café".into();
        d.slides[0].bullets = vec!["Test result".into()];
        d.slides[0].speaker_notes = Some("Notes".into());
        let bytes = render(&d).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        assert!(
            bytes
                .windows(b"&lt;slide&gt; &amp;".len())
                .any(|v| v == b"&lt;slide&gt; &amp;")
        );
        if let Some(dir) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("synthetic.odp"), bytes).unwrap();
            std::fs::write(
                dir.join("synthetic-slides.pdf"),
                crate::artifact_pdf::render(&Content::Presentation(d)).unwrap(),
            )
            .unwrap();
            std::fs::write(
                dir.join("synthetic-report.pdf"),
                crate::artifact_pdf::render(&Content::starter(false)).unwrap(),
            )
            .unwrap();
        }
    }
}
