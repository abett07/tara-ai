//! Render a plain-text daily briefing draft from authorized, prefiltered records.
//! Display only; the caller remains responsible for retrieval and sending.

use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BriefingItem<'a> {
    pub source_id: i64,
    pub text: &'a str,
    /// Supplied sortable time in seconds; no local dates or times are inferred.
    pub recorded_seconds: Option<i64>,
}

/// Three each at most 12 supplied items. Exact repeated items collapse within
/// kind; conflicting statements or timestamps for the same source are rejected.
pub fn draft_briefing(
    upcoming: &[BriefingItem<'_>],
    overdue: &[BriefingItem<'_>],
    completed: &[BriefingItem<'_>],
) -> Result<String, &'static str> {
    let mut draft = String::new();
    for (title, kind, items, newest_first) in [
        ("Upcoming tasks", "task", upcoming, false),
        ("Overdue commitments", "commitment", overdue, false),
        ("Completed runs", "run", completed, true),
    ] {
        if items.len() > 12 {
            return Err("more than 12 items in one briefing section");
        }
        let mut unique = BTreeMap::new();
        for item in items {
            if item.source_id <= 0
                || item.text.len() > 160
                || item.text.trim().is_empty()
                || item.text.chars().any(char::is_control)
            {
                return Err("invalid briefing item");
            }
            if unique
                .insert(item.source_id, item)
                .is_some_and(|old| old != item)
            {
                return Err("conflicting briefing items for one source");
            }
        }
        writeln!(draft, "{title}").map_err(|_| "briefing format error")?;
        if unique.is_empty() {
            draft.push_str("No records supplied.\n\n");
            continue;
        }
        let mut ordered: Vec<_> = unique.into_values().collect();
        ordered.sort_unstable_by(|a, b| {
            match (a.recorded_seconds, b.recorded_seconds) {
                (Some(x), Some(y)) if newest_first => y.cmp(&x),
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then(a.source_id.cmp(&b.source_id))
        });
        for item in ordered {
            write!(draft, "- [{kind} #{}] {}", item.source_id, item.text)
                .map_err(|_| "briefing format error")?;
            if let Some(seconds) = item.recorded_seconds {
                write!(draft, " (recorded seconds: {seconds})")
                    .map_err(|_| "briefing format error")?;
            }
            draft.push('\n');
            if draft.len() > 8191 {
                return Err("briefing exceeds 8 KiB");
            }
        }
        draft.push('\n');
    }
    if draft.len() > 8192 {
        return Err("briefing exceeds 8 KiB");
    }
    Ok(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(source_id: i64, text: &str, recorded_seconds: Option<i64>) -> BriefingItem<'_> {
        BriefingItem {
            source_id,
            text,
            recorded_seconds,
        }
    }

    #[test]
    fn preserves_kind_missing_sections_provenance_and_order() {
        let a = item(1, "Later", Some(8));
        let b = item(2, "Earlier", Some(3));
        let text = draft_briefing(&[a, b, a], &[], &[b, a]).unwrap();
        assert_eq!(text.matches("[task #1]").count(), 1);
        assert!(text.find("[task #2]") < text.find("[task #1]"));
        assert!(text.find("[run #1]") < text.find("[run #2]"));
        assert!(text.contains("Overdue commitments\nNo records supplied."));
        assert!(text.contains("[run #1] Later (recorded seconds: 8)"));
    }

    #[test]
    fn rejects_invalid_conflicting_and_oversized_input() {
        let a = item(1, "Agenda", None);
        assert!(draft_briefing(&[a, item(1, "Conflicts", None)], &[], &[]).is_err());
        assert!(draft_briefing(&[a; 13], &[], &[]).is_err());
        assert!(draft_briefing(&[item(0, "Bad ID", None)], &[], &[]).is_err());
        assert!(draft_briefing(&[item(1, "bad\nline", None)], &[], &[]).is_err());
        let text = "é".repeat(80);
        let full: Vec<_> = (i64::MAX - 12..i64::MAX)
            .map(|id| item(id, &text, Some(i64::MIN)))
            .collect();
        assert!(draft_briefing(&full, &full, &full).is_err());
    }
}
