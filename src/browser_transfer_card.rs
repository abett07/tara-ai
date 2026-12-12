//! Display reviewed transfer metadata. Nothing is opened, hashed, or sent.

use crate::browser_transfer_meta::{TransferDirection, TransferMetadata, validate_transfer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    AwaitingReview,
    Reviewed,
    InProgress,
    ObservedComplete,
    Failed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferCard<'a> {
    pub basename: &'a str,
    pub byte_size: u64,
    pub sha256: &'a str,
    pub direction: TransferDirection,
    pub status: TransferStatus,
}

pub fn transfer_card<'a>(
    reviewed: &TransferMetadata<'a>,
    observed: &TransferMetadata<'_>,
    status: TransferStatus,
) -> Result<TransferCard<'a>, &'static str> {
    validate_transfer(reviewed)?;
    if reviewed != observed {
        return Err("metadata differs from the reviewed transfer");
    }
    if reviewed.basename.contains(|c: char|
        matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return Err("filename contains directional formatting");
    }
    Ok(TransferCard {
        basename: reviewed.basename,
        byte_size: reviewed.byte_size,
        sha256: reviewed.sha256,
        direction: reviewed.direction,
        status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: TransferMetadata<'_> = TransferMetadata {
        source_id: 1,
        direction: TransferDirection::Upload,
        basename: "Résumé.pdf",
        byte_size: 49,
        sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    #[test]
    fn displays_exact_metadata_and_does_not_infer_completion() {
        assert_eq!(
            transfer_card(&M, &M, TransferStatus::Unknown),
            Ok(TransferCard {
                basename: "Résumé.pdf",
                byte_size: 49,
                sha256: M.sha256,
                direction: TransferDirection::Upload,
                status: TransferStatus::Unknown,
            })
        );
    }
    #[test]
    fn rejects_changed_or_misleading_metadata() {
        assert!(
            transfer_card(
                &M,
                &TransferMetadata { byte_size: 50, ..M },
                TransferStatus::Reviewed
            )
            .is_err()
        );
        for basename in ["../other.pdf", "fake\u{202e}cod.pdf"] {
            let bad = TransferMetadata { basename, ..M };
            assert!(transfer_card(&bad, &bad, TransferStatus::Reviewed).is_err());
        }
    }
}
