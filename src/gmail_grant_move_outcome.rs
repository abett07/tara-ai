//! Reconcile supplied one-time local move evidence. No grant or replay operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveKey {
    pub owner: i64,
    pub review_id: i64,
    pub source_revision_id: i64,
    pub intended_grant_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Unknown,
    ExactStillPresent(i64),
    Removed(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owned {
    Unknown,
    Absent(i64),
    Matching {
        owner: i64,
        grant_id: i64,
        evidence_id: i64,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub key: MoveKey,
    pub source: Source,
    pub destination: Owned,
    pub database: Owned,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Unknown,
    NoMoveObserved,
    Moved { owned_grant_id: i64 },
}

pub fn classify_grant_move(
    expected: MoveKey,
    evidence: Option<Evidence>,
) -> Result<Outcome, &'static str> {
    if expected.owner < 0
        || expected.review_id <= 0
        || expected.source_revision_id <= 0
        || expected.intended_grant_id <= 0
    {
        return Err("invalid reviewed grant move identity");
    }
    let Some(e) = evidence.filter(|e| e.key == expected) else {
        return Ok(Outcome::Unknown);
    };
    let exact = |obs| {
        matches!(obs, Owned::Matching { owner,grant_id,evidence_id }
        if owner == expected.owner && grant_id == expected.intended_grant_id && evidence_id > 0)
    };
    Ok(match e.source {
        Source::Removed(id) if id > 0 && exact(e.destination) && exact(e.database) => {
            Outcome::Moved {
                owned_grant_id: expected.intended_grant_id,
            }
        }
        Source::ExactStillPresent(id)
            if id > 0
                && matches!(e.destination, Owned::Absent(x) if x>0)
                && matches!(e.database, Owned::Absent(x) if x>0) =>
        {
            Outcome::NoMoveObserved
        }
        _ => Outcome::Unknown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: MoveKey = MoveKey {
        owner: 0,
        review_id: 1,
        source_revision_id: 2,
        intended_grant_id: 3,
    };
    const O: Owned = Owned::Matching {
        owner: 0,
        grant_id: 3,
        evidence_id: 5,
    };
    const E: Evidence = Evidence {
        key: K,
        source: Source::Removed(4),
        destination: O,
        database: O,
    };
    #[test]
    fn crash_gap_remains_unknown_until_all_three_observations_match() {
        assert_eq!(
            classify_grant_move(K, Some(E)),
            Ok(Outcome::Moved { owned_grant_id: 3 })
        );
        for database in [
            Owned::Unknown,
            Owned::Absent(6),
            Owned::Matching {
                owner: 1,
                grant_id: 3,
                evidence_id: 6,
            },
        ] {
            assert_eq!(
                classify_grant_move(K, Some(Evidence { database, ..E })),
                Ok(Outcome::Unknown)
            );
        }
    }
    #[test]
    fn source_still_present_is_not_a_move_or_retry_authority() {
        let e = Evidence {
            source: Source::ExactStillPresent(1),
            destination: Owned::Absent(2),
            database: Owned::Absent(3),
            ..E
        };
        assert_eq!(classify_grant_move(K, Some(e)), Ok(Outcome::NoMoveObserved));
        assert_eq!(classify_grant_move(K, None), Ok(Outcome::Unknown));
    }
}
