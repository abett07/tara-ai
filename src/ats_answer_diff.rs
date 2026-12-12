//! Compare exact reviewed answer snapshots, with sensitive values redacted.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer<'a> {
    pub field_id: &'a str,
    pub value: Option<&'a str>,
    pub sensitive: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Snapshot<'a> {
    pub owner_agent: i64,
    pub draft_id: i64,
    pub revision: i64,
    pub answers: &'a [Answer<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    NoField,
    Unanswered,
    Text(&'a str),
    Redacted,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnswerChange<'a> {
    pub field_id: &'a str,
    pub before: Value<'a>,
    pub after: Value<'a>,
}

fn index(s: Snapshot<'_>) -> Result<BTreeMap<&str, Answer<'_>>, &'static str> {
    if s.owner_agent < 0 || s.draft_id <= 0 || s.revision <= 0 || s.answers.len() > 64 {
        return Err("invalid or excessive snapshot");
    }
    let mut result = BTreeMap::new();
    for &a in s.answers {
        if a.field_id.is_empty()
            || a.field_id.len() > 64
            || !a
                .field_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
            || a.value.is_some_and(|v| {
                v.len() > 2048
                    || v.chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
            })
            || result.insert(a.field_id, a).is_some()
        {
            return Err("invalid or duplicate answer");
        }
    }
    Ok(result)
}

pub fn diff_answers<'a>(
    owner_agent: i64,
    before: Snapshot<'a>,
    after: Snapshot<'a>,
) -> Result<Vec<AnswerChange<'a>>, &'static str> {
    if owner_agent != before.owner_agent
        || owner_agent != after.owner_agent
        || before.draft_id != after.draft_id
        || before.revision > after.revision
    {
        return Err("wrong owner, draft, or revision order");
    }
    let old = index(before)?;
    let new = index(after)?;
    if before.revision == after.revision && old != new {
        return Err("one revision describes two different snapshots");
    }
    Ok(old
        .keys()
        .chain(new.keys())
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| {
            let (old, new) = (old.get(id), new.get(id));
            if old == new {
                return None;
            }
            let sensitive = old.is_some_and(|a| a.sensitive) || new.is_some_and(|a| a.sensitive);
            let show = |a: Option<&Answer<'a>>| match a {
                None => Value::NoField,
                Some(Answer { value: None, .. }) => Value::Unanswered,
                Some(_) if sensitive => Value::Redacted,
                Some(Answer { value: Some(v), .. }) => Value::Text(v),
            };
            Some(AnswerChange {
                field_id: id,
                before: show(old),
                after: show(new),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s<'a>(revision: i64, answers: &'a [Answer<'a>]) -> Snapshot<'a> {
        Snapshot {
            owner_agent: 0,
            draft_id: 1,
            revision,
            answers,
        }
    }
    const A: Answer<'_> = Answer {
        field_id: "a",
        value: None,
        sensitive: false,
    };
    #[test]
    fn compares_exact_rows_and_hides_sensitive_values() {
        let z = Answer {
            field_id: "z",
            value: Some("old"),
            ..A
        };
        let secret = Answer {
            value: Some("private"),
            sensitive: true,
            ..z
        };
        let old = [z, A];
        let new = [
            secret,
            Answer {
                value: Some(""),
                ..A
            },
        ];
        let rows = diff_answers(0, s(1, &old), s(2, &new)).unwrap();
        let listed: Vec<_> = rows
            .iter()
            .map(|r| (r.field_id, r.before, r.after))
            .collect();
        assert_eq!(
            listed,
            [
                ("a", Value::Unanswered, Value::Text("")),
                ("z", Value::Redacted, Value::Redacted),
            ]
        );
        let added = diff_answers(0, s(1, &[]), s(2, &[A])).unwrap()[0];
        assert_eq!(added.before, Value::NoField);
    }
    #[test]
    fn rejects_cross_owner_duplicate_and_rewritten_revisions() {
        assert!(diff_answers(1, s(1, &[]), s(2, &[A])).is_err());
        assert!(diff_answers(0, s(1, &[]), s(2, &[A, A])).is_err());
        assert!(diff_answers(0, s(1, &[]), s(1, &[A])).is_err());
    }
}
