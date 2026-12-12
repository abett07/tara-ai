//! Classify selected-workspace activation evidence, not process management.
use crate::workspace_upgrade_evidence::{Evidence, Target, Upgrade, verify_workspace_upgrade};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: i64,
    pub revision: i64,
    pub version: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MigrationProof<'a> {
    pub workspace: Workspace,
    pub evidence: Evidence<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Service {
    pub workspace: Workspace,
    pub main_pid: u32,
    pub started_at: i64,
    pub observed_at: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beat {
    pub workspace: Workspace,
    pub pid: u32,
    pub observed_at: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Active {
    Unknown,
    Observed { pid: u32 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub enabled: Option<bool>,
    pub active: Active,
}

pub fn worker_activation(
    selected: Workspace,
    reviewed: Workspace,
    upgrade: Upgrade<'_>,
    migration: Option<MigrationProof<'_>>,
    now: i64,
    enabled: Option<bool>,
    service: Option<Service>,
    beat: Option<Beat>,
) -> Result<Status, &'static str> {
    if selected.id <= 0
        || selected.revision <= 0
        || selected.version == 0
        || reviewed != selected
        || now < 0
        || upgrade.selected_id != selected.id
        || upgrade.to_version != selected.version
    {
        return Err("invalid or stale selected workspace");
    }
    let mut out = Status {
        enabled,
        active: Active::Unknown,
    };
    let Some(m) = migration else { return Ok(out) };
    if m.workspace != selected {
        return Err("stale migration workspace revision");
    }
    if verify_workspace_upgrade(upgrade, m.evidence)? != Target::AppliedToSelected {
        return Ok(out);
    }
    let (Some(s), Some(h)) = (service, beat) else {
        return Ok(out);
    };
    if s.workspace != selected
        || h.workspace != selected
        || s.main_pid == 0
        || h.pid == 0
        || !(1..=s.observed_at).contains(&s.started_at)
        || s.observed_at > now
        || !(1..=now).contains(&h.observed_at)
    {
        return Err("foreign or malformed worker observations");
    }
    if h.pid == s.main_pid
        && h.observed_at >= s.started_at
        && now - s.observed_at <= 20
        && now - h.observed_at <= 20
    {
        out.active = Active::Observed { pid: s.main_pid };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_upgrade_evidence::{Counts, Inspection};
    const W: Workspace = Workspace {
        id: 1,
        revision: 2,
        version: 11,
    };
    const U: Upgrade<'_> = Upgrade {
        selected_id: 1,
        from_version: 10,
        to_version: 11,
        backup_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    const BEFORE: Inspection = Inspection {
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
    const M: Evidence<'_> = Evidence {
        upgrade: U,
        target: Target::AppliedToSelected,
        backup_evidence_id: 2,
        before: BEFORE,
        after: Inspection {
            id: 2,
            version: 11,
            ..BEFORE
        },
    };
    const S: Service = Service {
        workspace: W,
        main_pid: 8,
        started_at: 21,
        observed_at: 26,
    };
    const H: Beat = Beat {
        workspace: W,
        pid: 8,
        observed_at: 25,
    };
    fn run(m: Option<Evidence<'_>>, now: i64, h: Beat) -> Active {
        worker_activation(
            W,
            W,
            U,
            m.map(|evidence| MigrationProof {
                workspace: W,
                evidence,
            }),
            now,
            Some(true),
            Some(S),
            Some(h),
        )
        .unwrap()
        .active
    }
    #[test]
    fn matches_applied_workspace_and_recent_main_pid_not_old_process() {
        assert_eq!(run(Some(M), 27, H), Active::Observed { pid: 8 });
        assert_eq!(
            run(
                Some(M),
                27,
                Beat {
                    observed_at: 20,
                    ..H
                }
            ),
            Active::Unknown
        );
        assert_eq!(run(Some(M), 27, Beat { pid: 9, ..H }), Active::Unknown);
    }
    #[test]
    fn backup_rehearsal_and_stale_heartbeat_cannot_establish_activation() {
        let copy = Evidence {
            target: Target::RehearsalCopy(9),
            after: Inspection {
                workspace_id: 9,
                ..M.after
            },
            ..M
        };
        assert_eq!(run(Some(copy), 27, H), Active::Unknown);
        assert_eq!(run(None, 27, H), Active::Unknown);
        assert_eq!(run(Some(M), 46, H), Active::Unknown);
        let stale = MigrationProof {
            workspace: Workspace { revision: 1, ..W },
            evidence: M,
        };
        assert!(worker_activation(W, W, U, Some(stale), 27, Some(true), Some(S), Some(H)).is_err());
    }
}
