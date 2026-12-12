//! Match a recorded artifact outcome to the exact approved download policy.

use crate::browser_observation_revision::is_sha256;
use crate::browser_transfer_meta::{TransferDirection, TransferMetadata, validate_transfer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    LibraryAllowed,
    QuarantineOnly,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Approved<'a> {
    pub owner_agent: i64,
    pub review_id: i64,
    pub policy: Policy,
    pub original: TransferMetadata<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Artifact<'a> {
    pub artifact_id: i64,
    pub evidence_id: i64,
    pub bytes: u64,
    pub observed_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation<'a> {
    Unknown,
    Saved(Artifact<'a>),
    Quarantined(Artifact<'a>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Unknown,
    Saved(i64),
    Quarantined {
        artifact_id: i64,
        matches_approval: bool,
    },
}

pub fn classify_download(
    approved: Approved<'_>,
    recorded: Approved<'_>,
    observation: Observation<'_>,
) -> Result<Outcome, &'static str> {
    validate_transfer(&approved.original)?;
    if approved.owner_agent < 0
        || approved.review_id <= 0
        || approved != recorded
        || approved.original.direction != TransferDirection::Download
    {
        return Err("wrong owner, review, policy or direction");
    }
    let a = match observation {
        Observation::Unknown => return Ok(Outcome::Unknown),
        Observation::Saved(a) | Observation::Quarantined(a) => a,
    };
    if a.artifact_id <= 0
        || a.evidence_id <= 0
        || !(1..=8 * 1024 * 1024).contains(&a.bytes)
        || !is_sha256(a.observed_sha256)
    {
        return Err("invalid artifact observation");
    }
    let matches_approval =
        a.bytes == approved.original.byte_size && a.observed_sha256 == approved.original.sha256;
    match observation {
        Observation::Saved(_) if matches_approval && approved.policy == Policy::LibraryAllowed => {
            Ok(Outcome::Saved(a.artifact_id))
        }
        Observation::Quarantined(_) => Ok(Outcome::Quarantined {
            artifact_id: a.artifact_id,
            matches_approval,
        }),
        _ => Err("saved artifact lacks exact approval"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const A: Approved<'_> = Approved {
        owner_agent: 0,
        review_id: 1,
        policy: Policy::LibraryAllowed,
        original: TransferMetadata {
            source_id: 2,
            direction: TransferDirection::Download,
            basename: "Fixture.pdf",
            byte_size: 30,
            sha256: SHA,
        },
    };
    const F: Artifact<'_> = Artifact {
        artifact_id: 1,
        evidence_id: 2,
        bytes: 30,
        observed_sha256: SHA,
    };
    #[test]
    fn known_save_and_unknown_are_distinct() {
        assert_eq!(
            classify_download(A, A, Observation::Saved(F)),
            Ok(Outcome::Saved(1))
        );
        assert_eq!(
            classify_download(A, A, Observation::Unknown),
            Ok(Outcome::Unknown)
        );
    }
    #[test]
    fn mismatch_can_only_be_reported_as_observed_quarantine_not_save() {
        let f = Artifact { bytes: 31, ..F };
        let q = Outcome::Quarantined {
            artifact_id: 1,
            matches_approval: false,
        };
        assert_eq!(classify_download(A, A, Observation::Quarantined(f)), Ok(q));
        assert!(classify_download(A, A, Observation::Saved(f)).is_err());
        let strict = Approved {
            policy: Policy::QuarantineOnly,
            ..A
        };
        assert!(classify_download(strict, strict, Observation::Saved(F)).is_err());
        assert!(classify_download(A, strict, Observation::Unknown).is_err());
    }
}
