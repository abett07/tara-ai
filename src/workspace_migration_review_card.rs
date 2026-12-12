//! Display non-content workspace migration and activation evidence.

use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Migration {
    Pending,
    Rehearsal { evidence_id: i64 },
    Applied { evidence_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integrity {
    Unknown,
    Passed(i64),
    Failed(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerGate {
    Blocked,
    AwaitingOwnerActivation,
    ActivationObserved(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card<'a> {
    pub workspace_id: i64,
    pub selected_version: u32,
    pub target_version: u32,
    pub backup_sha256: Option<&'a str>,
    pub integrity: Integrity,
    pub migration: Migration,
    pub worker: WorkerGate,
}

pub fn migration_card(selected: i64, card: Card<'_>) -> Result<Card<'_>, &'static str> {
    if selected <= 0
        || selected != card.workspace_id
        || card.selected_version == 0
        || card.target_version == 0
        || card.selected_version > card.target_version
        || card.backup_sha256.is_some_and(|d| !is_sha256(d))
        || matches!(card.integrity, Integrity::Passed(id) | Integrity::Failed(id) if id <= 0)
        || matches!(card.migration, Migration::Applied { evidence_id } | Migration::Rehearsal { evidence_id } if evidence_id <= 0)
        || matches!(card.worker, WorkerGate::ActivationObserved(id) if id <= 0)
    {
        return Err("invalid workspace evidence");
    }
    let applied = matches!(card.migration, Migration::Applied { .. });
    if applied && card.selected_version != card.target_version {
        return Err("applied version is not the selected current version");
    }
    if card.worker != WorkerGate::Blocked
        && !(applied
            && matches!(card.integrity, Integrity::Passed(_))
            && card.backup_sha256.is_some())
    {
        return Err("only verified applied migration can display a worker activation review");
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: Card<'_> = Card {
        workspace_id: 1,
        selected_version: 10,
        target_version: 11,
        backup_sha256: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
        integrity: Integrity::Passed(2),
        migration: Migration::Rehearsal { evidence_id: 3 },
        worker: WorkerGate::Blocked,
    };
    #[test]
    fn rehearsal_does_not_open_activation_review() {
        assert_eq!(migration_card(1, R), Ok(R));
        let bad = Card {
            worker: WorkerGate::AwaitingOwnerActivation,
            ..R
        };
        assert!(migration_card(1, bad).is_err());
    }
    #[test]
    fn applied_version_and_backup_must_match_the_selected_workspace() {
        let a = Card {
            selected_version: 11,
            migration: Migration::Applied { evidence_id: 4 },
            worker: WorkerGate::AwaitingOwnerActivation,
            ..R
        };
        assert_eq!(migration_card(1, a), Ok(a));
        assert!(migration_card(2, a).is_err());
        assert!(
            migration_card(
                1,
                Card {
                    backup_sha256: None,
                    ..a
                }
            )
            .is_err()
        );
    }
}
