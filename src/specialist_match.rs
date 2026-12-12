//! Explains exact-token overlap between supplied text. It does not route work.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Specialist<'a> {
    pub id: i64,
    pub profile: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SpecialistMatch {
    pub id: i64,
    pub matched_terms: Vec<String>,
    pub score: usize,
}

/// Match distinct Unicode alphanumeric terms after lowercasing.
/// Highest overlap first, then ascending ID; no result is emitted for zero overlap.
pub fn match_specialists(
    task: &str,
    specialists: &[Specialist<'_>],
) -> Result<Vec<SpecialistMatch>, &'static str> {
    if specialists.len() > 50 {
        return Err("more than 50 specialists");
    }
    let wanted = terms(task, 4096)?;
    let mut ids = BTreeSet::new();
    let mut matches = Vec::new();
    for specialist in specialists {
        if specialist.id < 0 || !ids.insert(specialist.id) {
            return Err("specialist IDs must be nonnegative and unique");
        }
        let profile = terms(specialist.profile, 2048)?;
        let matched_terms: Vec<_> = wanted.intersection(&profile).cloned().collect();
        if !matched_terms.is_empty() {
            matches.push(SpecialistMatch {
                id: specialist.id,
                score: matched_terms.len(),
                matched_terms,
            });
        }
    }
    matches.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    Ok(matches)
}

fn terms(text: &str, max_bytes: usize) -> Result<BTreeSet<String>, &'static str> {
    if text.len() > max_bytes {
        return Err("text exceeds byte limit");
    }
    let mut terms = BTreeSet::new();
    for (index, term) in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        if index >= 128 {
            return Err("text exceeds 128 tokens");
        }
        terms.insert(term.to_lowercase());
    }
    Ok(terms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_matches_have_deterministic_terms_scores_and_id_ties() {
        let profiles = [
            Specialist {
                id: 7,
                profile: "Rust",
            },
            Specialist {
                id: 0,
                profile: "RUST",
            },
            Specialist {
                id: 5,
                profile: "Rust café café",
            },
            Specialist {
                id: 2,
                profile: "Trust, cafés",
            },
        ];
        let matches = match_specialists("Rust, CAFÉ! Rust.", &profiles).unwrap();
        assert_eq!(
            matches.iter().map(|m| (m.id, m.score)).collect::<Vec<_>>(),
            [(5, 2), (0, 1), (7, 1)]
        );
        assert_eq!(matches[0].matched_terms, ["café", "rust"]);
        assert!(match_specialists(" ", &profiles).unwrap().is_empty());
    }

    #[test]
    fn rejects_duplicate_ids_and_bounded_inputs_even_without_matches() {
        let p = Specialist {
            id: 1,
            profile: "Rust",
        };
        assert!(match_specialists("other", &[p, p]).is_err());
        assert!(match_specialists("other", &[p; 51]).is_err());
        assert!(match_specialists(&"a".repeat(4097), &[]).is_err());
        assert!(match_specialists(&"a ".repeat(129), &[]).is_err());
        assert!(
            match_specialists(
                "other",
                &[Specialist {
                    profile: &"a".repeat(2049),
                    ..p
                }]
            )
            .is_err()
        );
    }
}
