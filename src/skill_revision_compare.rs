//! Compares explicit instruction lines. No promotion, inference, or edit effects.

use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub struct RevisionComparison<'a> {
    pub unchanged: Vec<&'a str>,
    pub added: Vec<&'a str>,
    pub removed: Vec<&'a str>,
}

/// Exact membership, not an edit script: unchanged and removed use old order;
/// added uses new order. At most 12 nonblank, unique lines per revision.
pub fn compare_revisions<'a>(
    old: &[&'a str],
    new: &[&'a str],
) -> Result<RevisionComparison<'a>, &'static str> {
    let old_set = checked_lines(old)?;
    let new_set = checked_lines(new)?;
    Ok(RevisionComparison {
        unchanged: old
            .iter()
            .copied()
            .filter(|line| new_set.contains(line))
            .collect(),
        added: new
            .iter()
            .copied()
            .filter(|line| !old_set.contains(line))
            .collect(),
        removed: old
            .iter()
            .copied()
            .filter(|line| !new_set.contains(line))
            .collect(),
    })
}

fn checked_lines<'a>(lines: &[&'a str]) -> Result<BTreeSet<&'a str>, &'static str> {
    if lines.len() > 12 {
        return Err("more than 12 instruction lines");
    }
    let mut seen = BTreeSet::new();
    for &line in lines {
        if line.len() > 512
            || line.trim().is_empty()
            || line.chars().any(char::is_control)
            || !seen.insert(line)
        {
            return Err("instructions must be bounded, printable and unique per revision");
        }
    }
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_exact_text_in_documented_order() {
        let result =
            compare_revisions(&["Z", "é", "keep", " alpha"], &["keep", "alpha", "é", "A"]).unwrap();
        assert_eq!(
            result,
            RevisionComparison {
                unchanged: vec!["é", "keep"],
                added: vec!["alpha", "A"],
                removed: vec!["Z", " alpha"],
            }
        );
        assert!(compare_revisions(&[], &[]).unwrap().unchanged.is_empty());
    }

    #[test]
    fn rejects_invalid_lines_and_duplicates_on_either_side() {
        assert!(compare_revisions(&["x", "x"], &[]).is_err());
        assert!(compare_revisions(&[], &["x", "x"]).is_err());
        assert!(compare_revisions(&[], &["x"; 13]).is_err());
        for bad in ["\tCheck", "", " ", &"é".repeat(257)] {
            assert!(compare_revisions(&[], &[bad]).is_err());
        }
    }
}
