//! Minimal editable ODF presentation, stored ZIP entries and escaped XML.
use crate::presentation_slide_model::{SlideDeck, validate_basic_layout};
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
// ODF collapses literal whitespace. Explicit elements preserve exact user text,
// including leading/repeated spaces, tabs and line breaks in speaker notes.
fn text(out: &mut String, value: &str) {
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' => {
                let mut count = 1;
                while chars.peek() == Some(&' ') {
                    chars.next();
                    count += 1;
                }
                write!(out, r#"<text:s text:c="{count}"/>"#).unwrap();
            }
            '\t' => out.push_str("<text:tab/>"),
            '\n' => out.push_str("<text:line-break/>"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}
fn frame(out: &mut String, name: &str, y: &str, h: &str, paragraphs: &[String], style: &str) {
    write!(out,r#"<draw:frame draw:name="{}" svg:x="1.5cm" svg:y="{y}" svg:width="25cm" svg:height="{h}"><draw:text-box>"#,xml(name)).unwrap();
    for p in paragraphs {
        write!(out, r#"<text:p text:style-name="{style}">"#).unwrap();
        text(out, p);
        out.push_str("</text:p>");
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
    validate_basic_layout(deck).map_err(str::to_owned)?;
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
                .map(|b| format!("• {b}"))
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
                &[notes.clone()],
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
                .windows(b"&lt;slide&gt;<text:s text:c=\"1\"/>&amp;".len())
                .any(|v| v == b"&lt;slide&gt;<text:s text:c=\"1\"/>&amp;")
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

    #[test]
    fn whitespace_is_explicit_and_overfull_slides_fail_without_truncation() {
        let mut out = String::new();
        text(&mut out, "  A & B\tC\nD  ");
        assert_eq!(
            out,
            "<text:s text:c=\"2\"/>A<text:s text:c=\"1\"/>&amp;<text:s text:c=\"1\"/>B<text:tab/>C<text:line-break/>D<text:s text:c=\"2\"/>"
        );
        let Content::Presentation(mut deck) = Content::starter(true) else {
            panic!()
        };
        deck.slides[0].bullets = vec!["x".repeat(320); 3];
        assert!(render(&deck).is_err());
        deck.slides[0].bullets.clear();
        deck.title = "Bad\u{ffff}".into();
        assert!(render(&deck).is_err());
    }

    // This is a pure model/export fixture, not native interaction or durable-save evidence.
    // The lead can independently parse both archives against the emitted saved-schema JSON.
    #[test]
    fn populated_pitch_edit_roundtrip_and_ordered_export_fixture() {
        use crate::presentation_slide_edit::{DeckEdit, edit_deck};
        use crate::presentation_slide_model::{PitchDeckBrief, Slide, pitch_deck};
        let mut deck = pitch_deck(PitchDeckBrief {
            title: "Synthetic repair cooperative".into(),
            summary: vec!["Supplied neighborhood repair concept".into()],
            problem: vec!["Booking small repairs is difficult".into()],
            solution: vec!["Scheduled community repair sessions".into()],
            audience: vec!["One volunteer neighborhood pilot".into()],
            business_model: vec!["Proposed fee; pricing unvalidated".into()],
            evidence: vec!["Synthetic example; no measured traction".into()],
            go_to_market: vec!["Proposed opt-in community pilot".into()],
            ask: vec!["Feedback on a single-session pilot".into()],
        })
        .unwrap();
        let appendix = Slide {
            id: 42,
            title: "Pilot details".into(),
            bullets: vec!["  Preserve  spacing & <text>  ".into()],
            speaker_notes: Some("Supplied notes\n\tSecond line  ".into()),
        };
        deck = edit_deck(
            &deck,
            &deck,
            DeckEdit::Insert {
                index: 8,
                slide: appendix,
            },
        )
        .unwrap();
        deck = edit_deck(
            &deck,
            &deck,
            DeckEdit::Insert {
                index: 9,
                slide: Slide {
                    id: 43,
                    title: "Scratch slide".into(),
                    bullets: vec![],
                    speaker_notes: None,
                },
            },
        )
        .unwrap();
        deck = edit_deck(&deck, &deck, DeckEdit::Move { id: 42, to: 1 }).unwrap();
        let updated = Slide {
            title: "Reviewed pilot details".into(),
            ..deck.slides[1].clone()
        };
        deck = edit_deck(&deck, &deck, DeckEdit::Replace(updated)).unwrap();
        deck = edit_deck(&deck, &deck, DeckEdit::Remove { id: 43 }).unwrap();
        let raw = Content::Presentation(deck.clone()).encode();
        assert_eq!(
            Content::parse(&raw).unwrap(),
            Content::Presentation(deck.clone())
        );
        assert_eq!(
            deck.slides.iter().map(|s| s.id).collect::<Vec<_>>(),
            [1, 42, 2, 3, 4, 5, 6, 7, 8]
        );
        let odp = render(&deck).unwrap();
        let pptx = crate::office_export::pptx(&deck).unwrap();
        let archive = String::from_utf8_lossy(&odp);
        let mut previous = 0;
        for slide in &deck.slides {
            let page = format!(r#"<draw:page draw:name="Slide {}""#, slide.id);
            let position = archive.find(&page).unwrap();
            assert!(position > previous);
            previous = position;
        }
        assert!(!archive.contains(r#"<draw:page draw:name="Slide 43""#));
        assert!(archive.contains("<text:line-break/><text:tab/>Second"));
        if let Some(dir) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("sr138-pitch.odp"), odp).unwrap();
            std::fs::write(dir.join("sr138-pitch.pptx"), pptx).unwrap();
            std::fs::write(dir.join("sr138-pitch.json"), raw).unwrap();
        }
    }
}
