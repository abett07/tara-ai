//! Show exact, explicitly supplied candidate choices without extracting facts.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    FirstToken,
    LastToken,
    ExactEmail,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Choice<'a> {
    pub candidate_version: i64,
    pub field: Field,
    pub exact_value: &'a str,
    pub user_selected: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SourceRow<'a> {
    pub choice: Choice<'a>,
    pub editable: bool,
}

pub fn candidate_source_rows<'a>(
    expected_version: i64,
    transfer_under_review: bool,
    choices: &[Choice<'a>],
) -> Result<Vec<SourceRow<'a>>, &'static str> {
    if expected_version <= 0 || choices.len() > 3 {
        return Err("invalid candidate or choice count");
    }
    let mut rows = BTreeMap::new();
    for &c in choices {
        let value = c.exact_value;
        if c.candidate_version != expected_version
            || !(1..=254).contains(&value.len())
            || value
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
            || (c.field == Field::ExactEmail
                && !value
                    .split_once('@')
                    .is_some_and(|(l, r)| !l.is_empty() && !r.is_empty() && !r.contains('@')))
            || rows
                .insert(
                    c.field,
                    SourceRow {
                        choice: c,
                        editable: !transfer_under_review,
                    },
                )
                .is_some()
        {
            return Err("invalid, duplicate or stale candidate choice");
        }
    }
    Ok(rows.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Choice<'_> = Choice {
        candidate_version: 2,
        field: Field::FirstToken,
        exact_value: "García",
        user_selected: false,
    };
    #[test]
    fn displays_exact_choices_without_selecting_them_and_locks_on_review() {
        let entries = [A];
        let draft = candidate_source_rows(2, false, &entries).unwrap();
        assert!(draft[0].choice == A && draft[0].editable && !draft[0].choice.user_selected);
        let reviewed = candidate_source_rows(2, true, &entries).unwrap();
        assert!(!reviewed[0].editable);
    }
    #[test]
    fn rejects_ambiguous_tokens_and_stale_duplicates() {
        let bad = Choice {
            exact_value: "A B",
            ..A
        };
        assert!(candidate_source_rows(2, false, &[bad]).is_err());
        assert!(candidate_source_rows(3, false, &[A]).is_err());
        assert!(candidate_source_rows(2, false, &[A, A]).is_err());
    }
}
