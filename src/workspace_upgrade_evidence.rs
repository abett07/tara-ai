//! Compare scoped migration evidence without opening a database or backup.

use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Upgrade<'a> {
    pub selected_id: i64,
    pub from_version: u32,
    pub to_version: u32,
    pub backup_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    RehearsalCopy(i64),
    AppliedToSelected,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub agents: u64,
    pub chats: u64,
    pub messages: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub id: i64,
    pub workspace_id: i64,
    pub version: u32,
    pub counts: Counts,
    pub integrity_ok: bool,
    pub foreign_keys_ok: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence<'a> {
    pub upgrade: Upgrade<'a>,
    pub target: Target,
    pub backup_evidence_id: i64,
    pub before: Inspection,
    pub after: Inspection,
}

pub fn verify_workspace_upgrade(
    expected: Upgrade<'_>,
    observed: Evidence<'_>,
) -> Result<Target, &'static str> {
    if expected.selected_id <= 0
        || expected.from_version == 0
        || expected.to_version <= expected.from_version
        || !is_sha256(expected.backup_sha256)
        || observed.upgrade != expected
        || observed.backup_evidence_id <= 0
    {
        return Err("invalid or stale workspace or backup evidence");
    }
    let target = match observed.target {
        Target::RehearsalCopy(id) if id > 0 && id != expected.selected_id => id,
        Target::AppliedToSelected => expected.selected_id,
        _ => return Err("rehearsal must use a separate copy"),
    };
    let (b, a) = (observed.before, observed.after);
    if b.workspace_id != expected.selected_id
        || a.workspace_id != target
        || b.version != expected.from_version
        || a.version != expected.to_version
        || b.counts != a.counts
        || b.id == a.id
        || [a, b]
            .iter()
            .any(|i| i.id <= 0 || !i.integrity_ok || !i.foreign_keys_ok)
    {
        return Err("post-check lacks matching counts, version or integrity evidence");
    }
    Ok(observed.target)
}

#[cfg(test)]
mod tests {
    use super::*;
    const U: Upgrade<'_> = Upgrade {
        selected_id: 1,
        from_version: 10,
        to_version: 11,
        backup_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    const B: Inspection = Inspection {
        id: 1,
        workspace_id: 1,
        version: 10,
        counts: Counts {
            agents: 1,
            chats: 2,
            messages: 3,
        },
        integrity_ok: true,
        foreign_keys_ok: true,
    };
    const E: Evidence<'_> = Evidence {
        upgrade: U,
        target: Target::RehearsalCopy(2),
        backup_evidence_id: 3,
        before: B,
        after: Inspection {
            id: 2,
            workspace_id: 2,
            version: 11,
            ..B
        },
    };
    #[test]
    fn verified_copy_is_not_applied_to_selected_workspace() {
        assert_eq!(verify_workspace_upgrade(U, E), Ok(Target::RehearsalCopy(2)));
        let target = Target::AppliedToSelected;
        assert!(verify_workspace_upgrade(U, Evidence { target, ..E }).is_err());
        let after = Inspection {
            workspace_id: 1,
            ..E.after
        };
        assert_eq!(
            verify_workspace_upgrade(U, Evidence { after, target, ..E }),
            Ok(target)
        );
    }
    #[test]
    fn rejects_dropped_rows_or_failed_integrity() {
        let counts = Counts {
            messages: 2,
            ..B.counts
        };
        for after in [
            Inspection { counts, ..E.after },
            Inspection {
                foreign_keys_ok: false,
                ..E.after
            },
        ] {
            assert!(verify_workspace_upgrade(U, Evidence { after, ..E }).is_err());
        }
    }
}
