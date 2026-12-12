//! Produces plain text only. Caller owns the guarded local save dialog and I/O.

use crate::document_block_model::{BlockKind, Document, validate_document};

pub fn render_plain_text(doc: &Document) -> Result<String, &'static str> {
    validate_document(doc)?;
    let mut out = doc.title.clone();
    out.push('\n');
    for block in &doc.blocks {
        if block.kind != BlockKind::Bullet {
            out.push('\n');
        }
        if block.kind == BlockKind::Bullet {
            out.push_str("- ");
        }
        out.push_str(&block.text);
        out.push('\n');
    }
    // 64 KiB validated content plus at most 3 bytes of framing per block.
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_block_model::DocumentBlock;
    fn block(id: i64, kind: BlockKind, text: &str) -> DocumentBlock {
        DocumentBlock {
            id,
            kind,
            text: text.into(),
        }
    }

    #[test]
    fn renders_deterministic_order_unicode_and_literal_text() {
        use BlockKind::*;
        let doc = Document {
            title: "Résumé".into(),
            blocks: vec![
                block(8, Heading, "Overview"),
                block(1, Paragraph, "Line one\n<literal>"),
                block(6, Bullet, "α"),
                block(2, Bullet, "β"),
            ],
        };
        assert_eq!(
            render_plain_text(&doc).unwrap(),
            "Résumé\n\nOverview\n\nLine one\n<literal>\n- α\n- β\n"
        );
    }

    #[test]
    fn rejects_invalid_input_and_bounds_valid_output() {
        let mut doc = Document {
            title: "X".into(),
            blocks: vec![],
        };
        assert_eq!(render_plain_text(&doc), Ok("X\n".into()));
        doc.blocks = vec![block(1, BlockKind::Bullet, &"x".repeat(65535))];
        assert!(render_plain_text(&doc).unwrap().len() <= 65536 + 301);
        doc.blocks[0].text.push('x');
        assert!(render_plain_text(&doc).is_err());
    }
}
