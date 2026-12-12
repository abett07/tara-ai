//! Analyze exact scope set transitions without storing or granting tokens.

use crate::connector_scope_review::{Scope, ScopeReview, review_scopes};

#[derive(Debug, PartialEq, Eq)]
pub struct Transition<'a> {
    pub requested_change: ScopeReview<'a>,
    pub missing: Vec<Scope<'a>>,
    pub excess: Vec<Scope<'a>>,
}

impl Transition<'_> {
    pub fn requires_fresh_review(&self) -> bool {
        !self.requested_change.added.is_empty()
            || !self.requested_change.removed.is_empty()
            || !self.missing.is_empty()
            || !self.excess.is_empty()
    }
}

pub fn scope_transition<'a>(
    old: &[Scope<'a>],
    requested: &[Scope<'a>],
    granted: &[Scope<'a>],
    catalog: &[Scope<'a>],
) -> Result<Transition<'a>, &'static str> {
    let requested_change = review_scopes(old, requested, catalog)?;
    // Validate provider-reported tokens as metadata, even if outside the catalog.
    let sorted_grants = review_scopes(&[], granted, granted)?.added;
    let listed = review_scopes(&[], requested, catalog)?.added;
    let missing = listed
        .iter()
        .copied()
        .filter(|s| !sorted_grants.contains(s))
        .collect();
    let excess = sorted_grants
        .into_iter()
        .filter(|s| !listed.contains(s))
        .collect();
    Ok(Transition {
        requested_change,
        missing,
        excess,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connector_capability_meta::CapabilityAccess;
    const READ: Scope<'_> = Scope {
        id: "https://www.googleapis.com/auth/gmail.readonly",
        access: CapabilityAccess::Read,
    };
    const OTHER: Scope<'_> = Scope {
        id: "other",
        access: CapabilityAccess::Write,
    };
    #[test]
    fn flags_missing_and_excess_including_unlisted_provider_grants() {
        let report = scope_transition(&[READ], &[READ], &[OTHER], &[READ]).unwrap();
        assert_eq!(report.missing, [READ]);
        assert_eq!(report.excess, [OTHER]);
        assert!(report.requires_fresh_review());
    }
    #[test]
    fn exact_unchanged_set_needs_no_new_review_but_changed_permissions_do() {
        assert!(
            !scope_transition(&[READ], &[READ], &[READ], &[READ])
                .unwrap()
                .requires_fresh_review()
        );
        assert!(
            scope_transition(&[], &[READ], &[READ], &[READ])
                .unwrap()
                .requires_fresh_review()
        );
        assert!(scope_transition(&[READ], &[READ], &[READ, READ], &[READ]).is_err());
    }
}
