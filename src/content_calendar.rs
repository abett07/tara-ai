//! Content draft calendar validation and ordering (SR-167, SR-168).
//! Drafts only: no publishing, scheduling authority, or timezone inference.

use std::collections::HashSet;

pub const MAX_DRAFTS: usize = 200;
pub const MAX_ID_BYTES: usize = 64;
pub const MAX_TITLE_BYTES: usize = 128;
pub const MAX_CHANNEL_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftStatus {
    Draft,
    Reviewed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentDraft {
    pub id: String,
    /// Caller-supplied day index; no calendar/timezone meaning is inferred.
    pub day_index: i64,
    pub title: String,
    pub channel: String,
    pub status: DraftStatus,
}

fn check_label(label: &str, what: &str, max_bytes: usize) -> Result<String, String> {
    let trimmed = label.trim();
    if trimmed.is_empty() || trimmed.len() > max_bytes || trimmed.chars().any(char::is_control) {
        return Err(format!("{what} must be a bounded non-empty label"));
    }
    Ok(trimmed.to_string())
}

/// Validates drafts and returns them sorted by day index, then stable ID.
/// IDs, titles, and channels are stored trimmed in the returned drafts.
pub fn validate_and_sort(drafts: &[ContentDraft]) -> Result<Vec<ContentDraft>, String> {
    if drafts.len() > MAX_DRAFTS {
        return Err(format!("{} drafts, maximum is {MAX_DRAFTS}", drafts.len()));
    }
    let mut ids = HashSet::new();
    let mut sorted = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let id = check_label(&draft.id, "draft id", MAX_ID_BYTES)?;
        if !ids.insert(id.clone()) {
            return Err(format!("duplicate draft id {id:?}"));
        }
        sorted.push(ContentDraft {
            id,
            day_index: draft.day_index,
            title: check_label(&draft.title, "title", MAX_TITLE_BYTES)?,
            channel: check_label(&draft.channel, "channel", MAX_CHANNEL_BYTES)?,
            status: draft.status,
        });
    }
    sorted.sort_by(|a, b| a.day_index.cmp(&b.day_index).then_with(|| a.id.cmp(&b.id)));
    Ok(sorted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(id: &str, day_index: i64) -> ContentDraft {
        ContentDraft {
            id: id.to_string(),
            day_index,
            title: format!("Title {id}"),
            channel: "blog".to_string(),
            status: DraftStatus::Draft,
        }
    }

    #[test]
    fn sorts_by_day_then_id() {
        let sorted = validate_and_sort(&[draft("b", 2), draft("a", 2), draft("c", 1)]).unwrap();
        let ids: Vec<&str> = sorted.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["c", "a", "b"]);
    }

    #[test]
    fn trims_labels_and_keeps_status() {
        let mut d = draft(" x ", 0);
        d.title = "  Hello  ".to_string();
        d.status = DraftStatus::Reviewed;
        let sorted = validate_and_sort(&[d]).unwrap();
        assert_eq!(sorted[0].id, "x");
        assert_eq!(sorted[0].title, "Hello");
        assert_eq!(sorted[0].status, DraftStatus::Reviewed);
    }

    #[test]
    fn rejects_duplicates_and_invalid_labels() {
        assert!(validate_and_sort(&[draft("a", 0), draft(" a ", 1)]).is_err());
        let mut bad_title = draft("a", 0);
        bad_title.title = "   ".to_string();
        assert!(validate_and_sort(&[bad_title]).is_err());
        let mut long_channel = draft("a", 0);
        long_channel.channel = "x".repeat(MAX_CHANNEL_BYTES + 1);
        assert!(validate_and_sort(&[long_channel]).is_err());
        let many: Vec<ContentDraft> = (0..=MAX_DRAFTS)
            .map(|i| draft(&format!("d{i}"), 0))
            .collect();
        assert!(validate_and_sort(&many).is_err());
    }
}
