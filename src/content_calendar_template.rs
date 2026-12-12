//! Converts supplied content drafts into an editable native artifact table.
//! Date labels and draft references are display text, not schedules or publish requests.

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use crate::content_calendar::{DraftStatus, MAX_CHANNEL_BYTES, MAX_DRAFTS, MAX_TITLE_BYTES};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentSlot<'a> {
    pub title: &'a str,
    pub channel: &'a str,
    pub date: &'a str,
    pub status: DraftStatus,
    pub draft_reference: Option<&'a str>,
}

pub fn build_content_table(slots: &[ContentSlot<'_>]) -> Result<ArtifactTable, String> {
    if slots.len() > MAX_ROWS.min(MAX_DRAFTS) {
        return Err("too many content entries".into());
    }
    let valid =
        |s: &str, n| s.len() <= n && !s.trim().is_empty() && !s.chars().any(char::is_control);
    let mut rows = Vec::with_capacity(slots.len());
    for slot in slots {
        if !valid(slot.title, MAX_TITLE_BYTES)
            || !valid(slot.channel, MAX_CHANNEL_BYTES)
            || !valid(slot.date, 32)
            || slot.draft_reference.is_some_and(|s| !valid(s, 128))
        {
            return Err("invalid content label or draft reference".into());
        }
        let status = match slot.status {
            DraftStatus::Draft => "Draft",
            DraftStatus::Reviewed => "Reviewed",
        };
        rows.push(vec![
            slot.title.into(),
            slot.channel.into(),
            slot.date.into(),
            status.into(),
            slot.draft_reference.unwrap_or("").into(),
        ]);
    }
    ArtifactTable::new(
        ["Title", "Channel", "Date", "Status", "Draft reference"]
            .map(String::from)
            .to_vec(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const SLOT: ContentSlot<'_> = ContentSlot {
        title: "Update",
        channel: "Team notes",
        date: "2027-01-08",
        status: DraftStatus::Draft,
        draft_reference: None,
    };

    #[test]
    fn preserves_explicit_status_and_missing_references() {
        let reviewed = ContentSlot {
            status: DraftStatus::Reviewed,
            draft_reference: Some("  draft #1 "),
            ..SLOT
        };
        let table = build_content_table(&[SLOT, reviewed]).unwrap();
        assert_eq!(
            table.rows[0],
            ["Update", "Team notes", "2027-01-08", "Draft", ""]
        );
        assert_eq!(&table.rows[1][3..], ["Reviewed", "  draft #1 "]);
        assert!(table.validate().is_ok());
    }

    #[test]
    fn rejects_invalid_cells_and_batches() {
        for slot in [
            ContentSlot { date: " ", ..SLOT },
            ContentSlot {
                channel: "\nNotes",
                ..SLOT
            },
            ContentSlot {
                title: &"é".repeat(65),
                ..SLOT
            },
            ContentSlot {
                draft_reference: Some("\t1"),
                ..SLOT
            },
        ] {
            assert!(build_content_table(&[slot]).is_err());
        }
        assert!(build_content_table(&[SLOT; 201]).is_err());
    }
}
