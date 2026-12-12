//! Check an explicit cross-agent share of exact project facts. No read grant is created.
use crate::browser_observation_revision::is_sha256;
use crate::project_record::{ProjectKey, ProjectRecord, validate_project};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fact<'a> {
    pub id: i64,
    pub source_id: i64,
    pub source_revision: i64,
    pub content_sha256: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share<'a> {
    pub grant_id: i64,
    pub project: ProjectKey,
    pub recipient_agent: i64,
    pub facts: &'a [Fact<'a>],
    pub approved_at: i64,
    pub expires_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant<'a> {
    Approved(Share<'a>),
    Absent,
    Revoked,
}

/// Require a current project, a current recipient and authoritative snapshots
/// of just the selected project facts, not caller-authored content or memory.
pub fn validate_project_share(
    now: i64,
    project: &ProjectRecord,
    active_recipient: i64,
    selected_facts: &[Fact<'_>],
    reviewed: Share<'_>,
    current_grant: Grant<'_>,
) -> Result<(), &'static str> {
    validate_project(project)?;
    if project.key != reviewed.project
        || active_recipient < 0
        || active_recipient != reviewed.recipient_agent
        || project.key.owner_agent == active_recipient
        || reviewed.grant_id <= 0
        || reviewed.approved_at < 0
        || now < reviewed.approved_at
        || now >= reviewed.expires_at
        || !(1..=16).contains(&selected_facts.len())
        || selected_facts != reviewed.facts
        || current_grant != Grant::Approved(reviewed)
    {
        return Err("missing, revoked, stale or mismatched project sharing review");
    }
    let mut unique = BTreeSet::new();
    if selected_facts.iter().any(|f| {
        f.id <= 0
            || f.source_id <= 0
            || f.source_revision <= 0
            || !is_sha256(f.content_sha256)
            || !unique.insert(f.id)
    }) {
        return Err("malformed or duplicate reviewed fact");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_record::ProjectState;

    const K: ProjectKey = ProjectKey {
        id: 1,
        owner_agent: 0,
        revision: 2,
    };
    const F: Fact<'_> = Fact {
        id: 1,
        source_id: 3,
        source_revision: 4,
        content_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    };
    const R: Share<'_> = Share {
        grant_id: 8,
        project: K,
        recipient_agent: 2,
        facts: &[F],
        approved_at: 10,
        expires_at: 20,
    };
    fn project() -> ProjectRecord {
        ProjectRecord {
            key: K,
            title: "Synthetic project".into(),
            objective: "Share one fact".into(),
            state: ProjectState::Active,
            due: None,
        }
    }

    #[test]
    fn binds_recipient_and_exact_source_revision() {
        assert_eq!(
            validate_project_share(10, &project(), 2, &[F], R, Grant::Approved(R)),
            Ok(())
        );
        assert!(validate_project_share(10, &project(), 1, &[F], R, Grant::Approved(R)).is_err());
        let changed = Fact {
            source_revision: 5,
            ..F
        };
        assert!(
            validate_project_share(10, &project(), 2, &[changed], R, Grant::Approved(R)).is_err()
        );
    }
    #[test]
    fn stale_revoked_regranted_or_self_share_never_matches() {
        let regrant = Share { grant_id: 9, ..R };
        for grant in [Grant::Absent, Grant::Revoked, Grant::Approved(regrant)] {
            assert!(validate_project_share(15, &project(), 2, &[F], R, grant).is_err());
        }
        assert!(validate_project_share(20, &project(), 2, &[F], R, Grant::Approved(R)).is_err());
        let to_self = Share {
            recipient_agent: 0,
            ..R
        };
        assert!(
            validate_project_share(10, &project(), 0, &[F], to_self, Grant::Approved(to_self))
                .is_err()
        );
        let mut edited = project();
        edited.key.revision += 1;
        assert!(validate_project_share(10, &edited, 2, &[F], R, Grant::Approved(R)).is_err());
    }
}
