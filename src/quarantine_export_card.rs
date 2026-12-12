//! Inert quarantine metadata and explicit new-file export result, no paths.
use crate::browser_transfer_meta::{TransferDirection, TransferMetadata, validate_transfer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retention {
    Retained,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    NotRequested,
    Pending,
    Unknown,
    CreatedNew { evidence_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card<'a> {
    pub owner: i64,
    pub artifact_id: i64,
    pub original: TransferMetadata<'a>,
    pub retention: Retention,
    pub export: Export,
}

pub fn export_card(owner: i64, card: Card<'_>) -> Result<Card<'_>, &'static str> {
    validate_transfer(&card.original)?;
    if owner < 0 || card.owner != owner || card.artifact_id <= 0
        || card.original.direction != TransferDirection::Download
        || matches!(card.export, Export::CreatedNew { evidence_id } if evidence_id <= 0)
        || card.original.basename.contains(|c: char| matches!(c,
            '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return Err("invalid quarantine or export evidence");
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    const C: Card<'_> = Card {
        owner: 0,
        artifact_id: 2,
        original: TransferMetadata {
            source_id: 1,
            direction: TransferDirection::Download,
            basename: "Report.pdf",
            byte_size: 20,
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        },
        retention: Retention::Retained,
        export: Export::Unknown,
    };
    #[test]
    fn export_status_does_not_change_quarantine_retention() {
        assert_eq!(export_card(0, C), Ok(C));
        let x = Card {
            export: Export::CreatedNew { evidence_id: 3 },
            ..C
        };
        assert_eq!(export_card(0, x), Ok(x));
    }
    #[test]
    fn rejects_unbacked_success_and_foreign_artifact() {
        assert!(export_card(1, C).is_err());
        assert!(
            export_card(
                0,
                Card {
                    export: Export::CreatedNew { evidence_id: 0 },
                    ..C
                }
            )
            .is_err()
        );
    }
}
