//! Validates an editable native text document. Block content is inert text.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading,
    Paragraph,
    Bullet,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DocumentBlock {
    pub id: i64,
    pub kind: BlockKind,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub title: String,
    pub blocks: Vec<DocumentBlock>,
}

pub fn validate_document(doc: &Document) -> Result<(), &'static str> {
    if doc.title.len() > 160
        || doc.title.trim().is_empty()
        || doc.title.chars().any(char::is_control)
        || doc.blocks.len() > 100
    {
        return Err("invalid title or more than 100 blocks");
    }
    let mut ids = BTreeSet::new();
    let mut total = doc.title.len();
    for block in &doc.blocks {
        if block.id <= 0 || !ids.insert(block.id) {
            return Err("block IDs must be positive and unique");
        }
        total = total
            .checked_add(block.text.len())
            .filter(|&n| n <= 64 * 1024)
            .ok_or("document exceeds 64 KiB")?;
        if block.text.trim().is_empty()
            || block.text.chars().any(|c| {
                c.is_control() && !(block.kind == BlockKind::Paragraph && matches!(c, '\n' | '\t'))
            })
        {
            return Err("invalid block text");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block(id: i64, kind: BlockKind, text: &str) -> DocumentBlock {
        DocumentBlock {
            id,
            kind,
            text: text.into(),
        }
    }
    #[test]
    fn accepts_ordered_typed_unicode_and_an_empty_draft() {
        let mut doc = Document {
            title: "Résumé".into(),
            blocks: vec![],
        };
        assert_eq!(validate_document(&doc), Ok(()));
        doc.blocks = vec![
            block(3, BlockKind::Heading, "Été"),
            block(1, BlockKind::Paragraph, "One\nTwo"),
            block(8, BlockKind::Bullet, "<literal>"),
        ];
        assert_eq!(validate_document(&doc), Ok(()));
        assert_eq!(doc.blocks[0].id, 3);
    }
    #[test]
    fn rejects_malformed_or_oversized_documents() {
        let mut doc = Document {
            title: "X".into(),
            blocks: vec![],
        };
        for blocks in [
            vec![block(0, BlockKind::Bullet, "x")],
            vec![block(1, BlockKind::Bullet, "x"); 2],
            vec![block(1, BlockKind::Heading, "two\nlines")],
            vec![block(1, BlockKind::Paragraph, &"x".repeat(65536))],
            (1..=101)
                .map(|id| block(id, BlockKind::Bullet, "x"))
                .collect(),
        ] {
            doc.blocks = blocks;
            assert!(validate_document(&doc).is_err());
        }
    }
}
