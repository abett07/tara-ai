//! Explainable local title/description skill overlap. Not hiring odds.
fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && !matches!(c, '+' | '#'))
        .filter(|v| !v.is_empty())
        .map(str::to_lowercase)
        .collect()
}
#[derive(Debug, PartialEq, Eq)]
pub struct Match {
    pub matched: Vec<String>,
    pub total: usize,
}
pub fn title_overlap(title: &str, skills: &str) -> Option<Match> {
    overlap(title, None, skills)
}
pub fn overlap(title: &str, description: Option<&str>, skills: &str) -> Option<Match> {
    let title = tokens(title);
    let desc = description.map(tokens).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut matched = Vec::new();
    let mut total = 0;
    for term in skills
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(40)
    {
        let needle = tokens(term);
        if needle.is_empty() || !seen.insert(needle.clone()) {
            continue;
        }
        total += 1;
        if title.windows(needle.len()).any(|w| w == needle)
            || desc.windows(needle.len()).any(|w| w == needle)
        {
            matched.push(term.to_owned());
        }
    }
    (total > 0).then_some(Match { matched, total })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn description_terms_do_not_cross_field_boundary_or_duplicate() {
        let m = overlap(
            "Software",
            Some("Engineer Rust and SQL"),
            "Rust,SQL,Software Engineer, rust",
        )
        .unwrap();
        assert_eq!(m.matched, ["Rust", "SQL"]);
        assert_eq!(m.total, 3);
    }
    #[test]
    fn explicit_skill_terms_only_no_substring_or_duplicate_inflation() {
        let m = title_overlap(
            "Senior Rust and C++ Software Engineer",
            "Rust, C++, rust, SQL, Software Engineer",
        )
        .unwrap();
        assert_eq!(m.matched, ["Rust", "C++", "Software Engineer"]);
        assert_eq!(m.total, 4);
        assert!(
            title_overlap("Trust and SQLite", "Rust, SQL")
                .unwrap()
                .matched
                .is_empty()
        );
        assert!(title_overlap("Engineer", " , ; ").is_none());
    }
}
