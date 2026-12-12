//! Exact-snapshot, copy-on-write edit of a native document block.

use crate::document_block_model::{Document, DocumentBlock, validate_document};

pub fn replace_block(
    doc: &Document,
    expected: &DocumentBlock,
    replacement: DocumentBlock,
) -> Result<Document, &'static str> {
    validate_document(doc)?;
    if expected.id != replacement.id {
        return Err("block identity cannot change");
    }
    let index = doc
        .blocks
        .iter()
        .position(|b| b.id == expected.id)
        .ok_or("block not found")?;
    if doc.blocks[index] != *expected {
        return Err("block changed since review");
    }
    let mut edited = doc.clone();
    edited.blocks[index] = replacement;
    validate_document(&edited)?;
    Ok(edited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_block_model::BlockKind;
    fn doc() -> Document {
        Document {
            title: "Draft".into(),
            blocks: vec![
                DocumentBlock {
                    id: 1,
                    kind: BlockKind::Paragraph,
                    text: "Current".into(),
                },
                DocumentBlock {
                    id: 2,
                    kind: BlockKind::Bullet,
                    text: "Other".into(),
                },
            ],
        }
    }
    #[test]
    fn exact_edit_preserves_identity_order_and_unrelated_content() {
        let doc = doc();
        let old = &doc.blocks[0];
        let edited = replace_block(
            &doc,
            old,
            DocumentBlock {
                text: "Revised".into(),
                ..old.clone()
            },
        )
        .unwrap();
        assert_eq!(
            (edited.blocks[0].id, &*edited.blocks[0].text),
            (1, "Revised")
        );
        assert_eq!(edited.blocks[1], doc.blocks[1]);
        assert_eq!(old.text, "Current");
    }
    #[test]
    fn rejects_stale_wrong_id_and_invalid_result() {
        let doc = doc();
        let old = &doc.blocks[0];
        let stale = DocumentBlock {
            text: "Stale".into(),
            ..old.clone()
        };
        assert!(replace_block(&doc, &stale, old.clone()).is_err());
        assert!(replace_block(&doc, old, doc.blocks[1].clone()).is_err());
        assert!(
            replace_block(
                &doc,
                old,
                DocumentBlock {
                    text: "x".repeat(65536),
                    ..old.clone()
                }
            )
            .is_err()
        );
    }
}
