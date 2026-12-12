//! Checks exact reviewed transfer metadata. IDs are opaque and no paths, byte
//! access, file-type detection, digest computation, or actual transfer is performed.

use crate::browser_transfer_meta::TransferDirection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferReview<'a> {
    pub source_id: i64,
    pub destination_id: i64,
    pub byte_length: u64,
    pub sha256: &'a str,
    pub direction: TransferDirection,
    pub session_id: &'a str,
    pub owner_agent: i64,
}

pub fn validate_transfer_review(
    expected: TransferReview<'_>,
    review: TransferReview<'_>,
) -> Result<(), &'static str> {
    if review != expected
        || review.source_id <= 0
        || review.destination_id <= 0
        || review.owner_agent < 0
        || !(1..=8 * 1024 * 1024).contains(&review.byte_length)
        || review.session_id.is_empty()
        || review.session_id.len() > 96
        || !review
            .session_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return Err("invalid or stale transfer metadata");
    }
    if review.sha256.len() != 64
        || !review
            .sha256
            .bytes()
            .all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
    {
        return Err("expected lowercase SHA-256 digest");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: TransferReview<'_> = TransferReview {
        source_id: 3,
        destination_id: 8,
        byte_length: 8 * 1024 * 1024,
        sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        direction: TransferDirection::Upload,
        session_id: "fixture-1",
        owner_agent: 0,
    };
    #[test]
    fn binds_exact_source_destination_session_owner_and_direction() {
        assert_eq!(validate_transfer_review(R, R), Ok(()));
        for changed in [
            TransferReview { source_id: 2, ..R },
            TransferReview {
                destination_id: 9,
                ..R
            },
            TransferReview {
                session_id: "fixture-2",
                ..R
            },
            TransferReview {
                direction: TransferDirection::Download,
                ..R
            },
            TransferReview {
                owner_agent: 1,
                ..R
            },
        ] {
            assert!(validate_transfer_review(R, changed).is_err());
        }
    }
    #[test]
    fn rejects_malformed_snapshots_even_when_both_inputs_match() {
        for bad in [
            TransferReview {
                byte_length: 0,
                ..R
            },
            TransferReview {
                byte_length: R.byte_length + 1,
                ..R
            },
            TransferReview {
                sha256: &"A".repeat(64),
                ..R
            },
            TransferReview {
                session_id: "a/b",
                ..R
            },
            TransferReview {
                destination_id: 0,
                ..R
            },
        ] {
            assert!(validate_transfer_review(bad, bad).is_err());
        }
    }
}
