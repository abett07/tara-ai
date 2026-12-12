//! Match a synthetic fixture byte observation to an exact approved attachment.

use crate::browser_observation_revision::{ObservationRef, is_sha256, validate_observation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentBinding<'a> {
    pub page: ObservationRef<'a>,
    pub fixture_id: i64,
    pub action_id: i64,
    pub original_source_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteMetadata<'a> {
    pub size: u64,
    pub sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<'a> {
    pub binding: AttachmentBinding<'a>,
    pub bytes: ByteMetadata<'a>,
    pub evidence_id: i64,
}

/// Supply independently measured bytes from an authorized synthetic fixture.
/// This only compares records, never reads or attaches a file.
pub fn check_attachment_observation(
    owner: i64,
    expected: AttachmentBinding<'_>,
    approved_bytes: ByteMetadata<'_>,
    observed: Observation<'_>,
) -> Result<(), &'static str> {
    validate_observation(owner, expected.page, observed.binding.page)?;
    if expected.fixture_id <= 0
        || expected.action_id <= 0
        || expected.original_source_id <= 0
        || !(1..=8 * 1024 * 1024).contains(&approved_bytes.size)
        || !is_sha256(approved_bytes.sha256)
        || observed.evidence_id <= 0
        || observed.binding != expected
        || observed.bytes != approved_bytes
    {
        return Err("attachment observation does not match approved fixture bytes");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const A: AttachmentBinding<'_> = AttachmentBinding {
        page: ObservationRef {
            owner_agent: 0,
            session_id: 1,
            page_id: 2,
            navigation_sequence: 4,
            observation_sha256: SHA,
        },
        fixture_id: 4,
        action_id: 6,
        original_source_id: 8,
    };
    const BYTES: ByteMetadata<'_> = ByteMetadata {
        size: 200,
        sha256: SHA,
    };
    const O: Observation<'_> = Observation {
        binding: A,
        bytes: BYTES,
        evidence_id: 1,
    };
    #[test]
    fn requires_exact_size_and_digest_independently() {
        assert_eq!(check_attachment_observation(0, A, BYTES, O), Ok(()));
        let wrong = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        for bytes in [
            ByteMetadata { size: 201, ..BYTES },
            ByteMetadata {
                sha256: wrong,
                ..BYTES
            },
        ] {
            assert!(check_attachment_observation(0, A, BYTES, Observation { bytes, ..O }).is_err());
        }
    }
    #[test]
    fn rejects_unscoped_or_missing_observations() {
        let binding = AttachmentBinding { fixture_id: 1, ..A };
        assert!(check_attachment_observation(0, A, BYTES, Observation { binding, ..O }).is_err());
        assert!(check_attachment_observation(1, A, BYTES, O).is_err());
        assert!(
            check_attachment_observation(
                0,
                A,
                BYTES,
                Observation {
                    evidence_id: 0,
                    ..O
                }
            )
            .is_err()
        );
    }
}
