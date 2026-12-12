//! Display an exact project share review, not a grant or recipient data fetch.
use crate::project_record::ProjectKey;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    SelectedFactsReadOnly,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fact<'a> {
    pub project: ProjectKey,
    pub id: i64,
    pub revision: i64,
    pub reviewed_text: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share<'a> {
    pub project: ProjectKey,
    pub recipient_agent: i64,
    pub review_id: i64,
    pub facts: &'a [Fact<'a>],
    pub scope: Scope,
    pub expires_at: i64,
    pub revoked: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareCard<'a> {
    pub review: Share<'a>,
    pub expired: bool,
    pub stale_project: bool,
}

/// For the selected source owner's review UI only, after authorized history lookup.
/// Do not reuse content from this historical card as recipient context.
pub fn project_share_card<'a>(
    source_owner: i64,
    current_project: ProjectKey,
    now: i64,
    share: Share<'a>,
) -> Result<ShareCard<'a>, &'static str> {
    let p = share.project;
    if source_owner < 0
        || p.owner_agent != source_owner
        || current_project.owner_agent != source_owner
        || p.id <= 0
        || p.id != current_project.id
        || p.revision <= 0
        || current_project.revision < p.revision
        || share.recipient_agent < 0
        || share.recipient_agent == source_owner
        || share.review_id <= 0
        || !(1..=32).contains(&share.facts.len())
        || !(0..=253_402_300_799).contains(&now)
        || !(1..=253_402_300_799).contains(&share.expires_at)
    {
        return Err("invalid source or reviewed share scope");
    }
    let mut seen = BTreeSet::new();
    if share.facts.iter().any(|f| {
        f.project != p
            || f.id <= 0
            || f.revision <= 0
            || !seen.insert(f.id)
            || f.reviewed_text.len() > 2048
            || f.reviewed_text.trim().is_empty()
            || f.reviewed_text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    }) {
        return Err("invalid, unselected or duplicate fact evidence");
    }
    Ok(ShareCard {
        review: share,
        expired: now >= share.expires_at,
        stale_project: p != current_project,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: ProjectKey = ProjectKey {
        id: 1,
        owner_agent: 0,
        revision: 2,
    };
    const FACT: Fact<'_> = Fact {
        project: P,
        id: 1,
        revision: 3,
        reviewed_text: "Only this fact.",
    };
    const SHARE: Share<'_> = Share {
        project: P,
        recipient_agent: 4,
        review_id: 5,
        facts: &[FACT],
        scope: Scope::SelectedFactsReadOnly,
        expires_at: 30,
        revoked: false,
    };
    #[test]
    fn shows_exact_historical_review_and_independent_status_flags() {
        let review = Share {
            revoked: true,
            ..SHARE
        };
        let c = project_share_card(0, ProjectKey { revision: 3, ..P }, 30, review).unwrap();
        assert_eq!(c.review.facts, &[FACT]);
        assert!(c.expired && c.stale_project && c.review.revoked);
    }
    #[test]
    fn refuses_foreign_view_self_share_and_duplicate_facts() {
        assert!(project_share_card(4, P, 20, SHARE).is_err());
        assert!(
            project_share_card(
                0,
                P,
                20,
                Share {
                    recipient_agent: 0,
                    ..SHARE
                }
            )
            .is_err()
        );
        assert!(
            project_share_card(
                0,
                P,
                20,
                Share {
                    facts: &[FACT, FACT],
                    ..SHARE
                }
            )
            .is_err()
        );
    }
}
