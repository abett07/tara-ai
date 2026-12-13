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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Title,
    Description,
    Both,
    NotFound,
    Incomplete,
}
impl Coverage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title match",
            Self::Description => "Description match",
            Self::Both => "Title and description match",
            Self::NotFound => "Not found in checked sources",
            Self::Incomplete => "Not found in available evidence; description incomplete",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub skill: String,
    pub evidence: Coverage,
}
fn assess(title: &str, description: Option<&str>, excerpt: bool, skills: &str) -> Vec<Row> {
    let title = tokens(title);
    let desc = description.map(tokens).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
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
        let title = title.windows(needle.len()).any(|w| w == needle);
        let desc = desc.windows(needle.len()).any(|w| w == needle);
        let evidence = match (title, desc) {
            (true, true) => Coverage::Both,
            (true, false) => Coverage::Title,
            (false, true) => Coverage::Description,
            (false, false) if description.is_some() && !excerpt => Coverage::NotFound,
            _ => Coverage::Incomplete,
        };
        rows.push(Row {
            skill: term.into(),
            evidence,
        });
    }
    rows
}
pub fn overlap(title: &str, description: Option<&str>, skills: &str) -> Option<Match> {
    let rows = assess(title, description, false, skills);
    let total = rows.len();
    (total > 0).then(|| Match {
        matched: rows
            .into_iter()
            .filter(|r| {
                matches!(
                    r.evidence,
                    Coverage::Title | Coverage::Description | Coverage::Both
                )
            })
            .map(|r| r.skill)
            .collect(),
        total,
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub bot: i64,
    pub chat: i64,
    pub record: i64,
    pub observation: i64,
    pub run: i64,
    pub candidate: i64,
    pub visibility_revision: i64,
    pub rows: Vec<Row>,
    pub description_present: bool,
    pub description_excerpt: bool,
}
pub fn inspect(
    c: &rusqlite::Connection,
    bot: i64,
    chat: i64,
    r: &crate::records::Record,
    candidate: i64,
) -> rusqlite::Result<Evidence> {
    let invalid = || rusqlite::Error::InvalidQuery;
    if !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let v = crate::job_saved::list(c, bot)?
        .get(&r.id)
        .copied()
        .unwrap_or_default();
    if v.hidden {
        return Err(invalid());
    }
    let observation = crate::records::verified_observation(c, bot, r)?;
    let current = crate::job_store::candidate(c)?.ok_or_else(invalid)?;
    if current.id <= 0 || current.id != candidate {
        return Err(invalid());
    }
    let rows = assess(
        &r.title,
        r.description.as_deref(),
        r.description_excerpt,
        &current.facts[2],
    );
    Ok(Evidence {
        bot,
        chat,
        record: r.id,
        observation,
        run: r.run,
        candidate,
        visibility_revision: v.revision,
        rows,
        description_present: r.description.is_some(),
        description_excerpt: r.description_excerpt,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_or_excerpt_description_does_not_imply_missing_skill() {
        assert_eq!(
            assess("Rust", None, false, "SQL")[0].evidence,
            Coverage::Incomplete
        );
        assert_eq!(
            assess("Rust", Some("Rust"), true, "SQL")[0].evidence,
            Coverage::Incomplete
        );
        assert_eq!(
            assess("Rust", Some("Rust"), false, "SQL")[0].evidence,
            Coverage::NotFound
        );
    }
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
