//! Temporary inbox header preview. Never includes snippets, bodies or tokens.

use crate::gmail_message_preview::{MessagePreview, message_preview};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remainder {
    Unknown,
    MoreNotFetched,
    NoneReported,
}

pub struct InboxBatch<'a> {
    pub rows: &'a [MessagePreview<'a>],
    pub remainder: Remainder,
}
impl InboxBatch<'_> {
    pub fn temporary_only(&self) -> bool {
        true
    }
}

pub fn inbox_batch<'a>(
    selected_owner: i64,
    result_owner: i64,
    rows: &'a [MessagePreview<'a>],
    remainder: Remainder,
) -> Result<InboxBatch<'a>, &'static str> {
    if selected_owner < 0 || selected_owner != result_owner || rows.len() > 5 {
        return Err("unexpected owner or too many inbox rows");
    }
    for &row in rows {
        if row.snippet.is_some() {
            return Err("header preview cannot include a snippet");
        }
        message_preview(row)?;
    }
    Ok(InboxBatch { rows, remainder })
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: MessagePreview<'_> = MessagePreview {
        sender: None,
        subject: Some(""),
        received_at: None,
        snippet: None,
        unread: None,
    };
    #[test]
    fn retains_unknown_fields_and_marks_more_not_fetched() {
        let batch = inbox_batch(0, 0, &[R], Remainder::MoreNotFetched).unwrap();
        assert!(batch.temporary_only());
        assert_eq!(batch.remainder, Remainder::MoreNotFetched);
        assert_eq!(
            (batch.rows[0].subject, batch.rows[0].unread),
            (Some(""), None)
        );
    }
    #[test]
    fn rejects_wrong_owner_extra_rows_and_snippets() {
        assert!(inbox_batch(0, 1, &[R], Remainder::Unknown).is_err());
        assert!(inbox_batch(0, 0, &[R; 6], Remainder::Unknown).is_err());
        let s = MessagePreview {
            snippet: Some("not metadata"),
            ..R
        };
        assert!(inbox_batch(0, 0, &[s], Remainder::Unknown).is_err());
    }
}
