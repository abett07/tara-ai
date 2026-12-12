//! Display bounded redirect observations, preserving blocked and unknown outcomes.
use crate::browser_destination::{Destination, display_destination};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed<'a> {
    Followed { evidence_id: i64 },
    Blocked(&'a str),
    Unknown(&'a str),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hop<'a> {
    pub owner: i64,
    pub navigation_revision: i64,
    pub sequence: u8,
    pub destination: Destination<'a>,
    pub observed: Observed<'a>,
}

pub fn redirect_timeline<'a>(
    owner: i64,
    revision: i64,
    hops: &[Hop<'a>],
) -> Result<Vec<Hop<'a>>, &'static str> {
    if owner < 0 || revision <= 0 || hops.len() > 12 {
        return Err("invalid redirect scope or count");
    }
    let mut rows = BTreeMap::new();
    for &h in hops {
        let d = display_destination(h.destination)?;
        if h.owner != owner
            || h.navigation_revision != revision
            || !(1..=12).contains(&h.sequence)
            || d.origin.strip_prefix("https://") != Some(h.destination.hostname)
            || rows.insert(h.sequence, h).is_some()
        {
            return Err("malformed or foreign redirect hop");
        }
        match h.observed {
            Observed::Followed { evidence_id } if evidence_id > 0 => {}
            Observed::Blocked(r) | Observed::Unknown(r)
                if r.len() <= 160 && !r.trim().is_empty() && !r.chars().any(char::is_control) => {}
            _ => return Err("missing redirect evidence or reason"),
        }
    }
    Ok(rows.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const H: Hop<'_> = Hop {
        owner: 0,
        navigation_revision: 1,
        sequence: 2,
        destination: Destination {
            hostname: "example.test",
            port: 443,
            path: "/next",
        },
        observed: Observed::Unknown("No connection evidence"),
    };
    #[test]
    fn sorts_observed_hops_without_filling_missing_entries() {
        let blocked = Hop {
            sequence: 1,
            observed: Observed::Blocked("Policy"),
            ..H
        };
        assert_eq!(redirect_timeline(0, 1, &[H, blocked]), Ok(vec![blocked, H]));
        assert_eq!(redirect_timeline(0, 1, &[H]), Ok(vec![H]));
    }
    #[test]
    fn rejects_duplicates_foreign_revisions_and_invented_receipts() {
        assert!(redirect_timeline(0, 1, &[H, H]).is_err());
        assert!(redirect_timeline(0, 2, &[H]).is_err());
        let invalid = Hop {
            observed: Observed::Followed { evidence_id: 0 },
            ..H
        };
        assert!(redirect_timeline(0, 1, &[invalid]).is_err());
    }
}
