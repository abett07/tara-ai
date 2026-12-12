//! Display an exact scope delta from current grants and a trusted scope catalog.
//! The app must separately revalidate and authorize any change before applying it.

use crate::connector_capability_meta::CapabilityAccess;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope<'a> {
    pub id: &'a str,
    pub access: CapabilityAccess,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ScopeReview<'a> {
    pub added: Vec<Scope<'a>>,
    pub removed: Vec<Scope<'a>>,
    pub unchanged: Vec<Scope<'a>>,
}

/// Inputs are exact, case-sensitive scope tokens. A retired scope can be
/// removed, but it cannot be requested unless it is still in the catalog.
pub fn review_scopes<'a>(
    old: &[Scope<'a>],
    requested: &[Scope<'a>],
    catalog: &[Scope<'a>],
) -> Result<ScopeReview<'a>, &'static str> {
    let old = index(old)?;
    let requested = index(requested)?;
    let catalog = index(catalog)?;
    let mut review = ScopeReview::default();
    for (&id, &access) in &requested {
        if catalog.get(id) != Some(&access) {
            return Err("unknown requested scope or catalog classification mismatch");
        }
        let scope = Scope { id, access };
        match old.get(id) {
            None => review.added.push(scope),
            Some(old_access) if *old_access == access => review.unchanged.push(scope),
            Some(_) => return Err("classification changed under the same scope ID"),
        }
    }
    for (&id, &access) in &old {
        if !requested.contains_key(id) {
            review.removed.push(Scope { id, access });
        }
    }
    Ok(review)
}

fn index<'a>(scopes: &[Scope<'a>]) -> Result<BTreeMap<&'a str, CapabilityAccess>, &'static str> {
    if scopes.len() > 16 {
        return Err("more than 16 scopes");
    }
    let mut index = BTreeMap::new();
    for scope in scopes {
        let id = scope.id;
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'/'))
            || index.insert(id, scope.access).is_some()
        {
            return Err("invalid or duplicate scope ID");
        }
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use CapabilityAccess::{Read, Write};
    const VIEW: Scope<'_> = Scope {
        id: "calendar.read",
        access: Read,
    };
    const SEND: Scope<'_> = Scope {
        id: "calendar.write",
        access: Write,
    };
    const RETIRED: Scope<'_> = Scope {
        id: "old.scope",
        access: Read,
    };

    #[test]
    fn distinguishes_additions_retirements_and_unchanged_scopes() {
        let result = review_scopes(&[RETIRED, VIEW], &[SEND, VIEW], &[VIEW, SEND]).unwrap();
        assert_eq!(
            result,
            ScopeReview {
                added: vec![SEND],
                removed: vec![RETIRED],
                unchanged: vec![VIEW]
            }
        );
    }

    #[test]
    fn rejects_unknown_duplicate_or_reclassified_requests() {
        let reclassified = Scope {
            access: Write,
            ..VIEW
        };
        assert!(review_scopes(&[VIEW], &[reclassified], &[reclassified]).is_err());
        assert!(review_scopes(&[], &[reclassified], &[VIEW]).is_err());
        assert!(review_scopes(&[], &[RETIRED], &[VIEW]).is_err());
        assert!(review_scopes(&[VIEW, VIEW], &[], &[]).is_err());
        assert!(review_scopes(&[], &[VIEW, VIEW], &[VIEW]).is_err());
        assert!(review_scopes(&[], &[VIEW], &[VIEW, VIEW]).is_err());
        assert!(review_scopes(&[VIEW; 17], &[], &[]).is_err());
    }
}
