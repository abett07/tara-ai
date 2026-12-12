//! Inspect exact quarantine and create-new export evidence; no file operations.
use crate::browser_transfer_meta::{TransferDirection, TransferMetadata, validate_transfer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quarantine<'a> {
    pub owner: i64,
    pub artifact_id: i64,
    pub evidence_id: i64,
    pub metadata: TransferMetadata<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review<'a> {
    pub artifact: Quarantine<'a>,
    pub approval_id: i64,
    pub destination_basename: &'a str,
    pub create_new: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportReceipt<'a> {
    pub review: Review<'a>,
    pub evidence_id: i64,
    pub observed_bytes: u64,
    pub observed_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NoObservedExport,
    CreatedNew { evidence_id: i64 },
}

pub fn review_export(
    owner: i64,
    current: Quarantine<'_>,
    review: Review<'_>,
    observed: Option<ExportReceipt<'_>>,
) -> Result<Status, &'static str> {
    let m = current.metadata;
    validate_transfer(&m)?;
    validate_transfer(&TransferMetadata {
        basename: review.destination_basename,
        ..m
    })?;
    let ext = |name: &str| {
        name.rsplit_once('.')
            .map_or("", |(_, ext)| ext)
            .to_ascii_lowercase()
    };
    if owner < 0 || current.owner != owner || current.artifact_id <= 0 || current.evidence_id <= 0
        || m.direction != TransferDirection::Download || current != review.artifact || !review.create_new
        || review.approval_id <= 0 || ext(m.basename) != ext(review.destination_basename)
        || review.destination_basename.contains(|c:char| matches!(c,
            '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return Err("invalid or stale create-new export review");
    }
    let Some(e) = observed else {
        return Ok(Status::NoObservedExport);
    };
    if e.review != review
        || e.evidence_id <= 0
        || e.evidence_id == current.evidence_id
        || e.observed_bytes != m.byte_size
        || e.observed_sha256 != m.sha256
    {
        return Err("export receipt does not independently match the approved file");
    }
    Ok(Status::CreatedNew {
        evidence_id: e.evidence_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const Q: Quarantine<'_> = Quarantine {
        owner: 0,
        artifact_id: 1,
        evidence_id: 2,
        metadata: TransferMetadata {
            source_id: 1,
            direction: TransferDirection::Download,
            basename: "report.pdf",
            byte_size: 23,
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        },
    };
    const R: Review<'_> = Review {
        artifact: Q,
        approval_id: 3,
        destination_basename: "copy.pdf",
        create_new: true,
    };
    const E: ExportReceipt<'_> = ExportReceipt {
        review: R,
        evidence_id: 4,
        observed_bytes: 23,
        observed_sha256: Q.metadata.sha256,
    };
    #[test]
    fn quarantine_proof_is_not_export_proof() {
        assert_eq!(review_export(0, Q, R, None), Ok(Status::NoObservedExport));
        assert_eq!(
            review_export(0, Q, R, Some(E)),
            Ok(Status::CreatedNew { evidence_id: 4 })
        );
        assert!(
            review_export(
                0,
                Q,
                R,
                Some(ExportReceipt {
                    evidence_id: 2,
                    ..E
                })
            )
            .is_err()
        );
    }
    #[test]
    fn rejects_replacement_or_mismatched_bytes_and_owner() {
        assert!(
            review_export(
                0,
                Q,
                Review {
                    create_new: false,
                    ..R
                },
                None
            )
            .is_err()
        );
        assert!(review_export(1, Q, R, None).is_err());
        assert!(
            review_export(
                0,
                Q,
                R,
                Some(ExportReceipt {
                    observed_bytes: 24,
                    ..E
                })
            )
            .is_err()
        );
        assert!(
            review_export(
                0,
                Q,
                Review {
                    destination_basename: "../copy.pdf",
                    ..R
                },
                None
            )
            .is_err()
        );
    }
}
