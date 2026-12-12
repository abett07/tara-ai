//! Download metadata only; no paths, bytes, or file operations.

use crate::browser_transfer_meta::{TransferDirection, TransferMetadata, validate_transfer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    LocalLibrary,
    QuarantineOnly,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NotObserved,
    Unknown,
    Quarantined,
    Saved,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadCard<'a> {
    pub approved: TransferMetadata<'a>,
    pub destination: Destination,
    pub status: Status,
}

pub fn download_card(card: DownloadCard<'_>) -> Result<DownloadCard<'_>, &'static str> {
    validate_transfer(&card.approved)?;
    if card.approved.direction != TransferDirection::Download
        || (card.destination == Destination::QuarantineOnly && card.status == Status::Saved)
        || card.approved.basename.contains(|c: char|
            matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return Err("incorrect download direction, outcome, or display name");
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    const C: DownloadCard<'_> = DownloadCard {
        approved: TransferMetadata {
            source_id: 1,
            direction: TransferDirection::Download,
            basename: "Summary.pdf",
            byte_size: 22,
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        },
        destination: Destination::QuarantineOnly,
        status: Status::Unknown,
    };
    #[test]
    fn preserves_exact_review_and_separate_unknown_or_quarantine() {
        assert_eq!(download_card(C), Ok(C));
        let q = DownloadCard {
            status: Status::Quarantined,
            ..C
        };
        assert_eq!(download_card(q), Ok(q));
    }
    #[test]
    fn rejects_saved_result_against_quarantine_policy_and_path_like_names() {
        assert!(
            download_card(DownloadCard {
                status: Status::Saved,
                ..C
            })
            .is_err()
        );
        let approved = TransferMetadata {
            basename: "../Summary.pdf",
            ..C.approved
        };
        assert!(download_card(DownloadCard { approved, ..C }).is_err());
    }
}
