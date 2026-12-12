//! A plain text preview of supplied message metadata. No mail or HTML parsing.

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MessagePreview<'a> {
    pub sender: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub received_at: Option<i64>,
    pub snippet: Option<&'a str>,
    pub unread: Option<bool>,
}

pub fn message_preview(row: MessagePreview<'_>) -> Result<MessagePreview<'_>, &'static str> {
    let text =
        |v: Option<&str>, max| v.is_none_or(|s| s.len() <= max && !s.chars().any(char::is_control));
    if !text(row.sender, 320)
        || row.sender.is_some_and(|s| s.trim().is_empty())
        || !text(row.subject, 512)
        || !text(row.snippet, 1024)
        || row
            .received_at
            .is_some_and(|t| !(0..=253_402_300_799).contains(&t))
    {
        return Err("invalid Gmail preview metadata");
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    const EMPTY: MessagePreview<'_> = MessagePreview {
        sender: None,
        subject: None,
        received_at: None,
        snippet: None,
        unread: None,
    };
    #[test]
    fn preserves_unknown_unread_state_and_literal_text() {
        assert!(message_preview(EMPTY).ok() == Some(EMPTY));
        let row = MessagePreview {
            sender: Some("Example <reader@example.test>"),
            subject: Some(""),
            received_at: Some(1),
            snippet: Some("<b>Literal text</b>"),
            unread: Some(false),
        };
        assert!(message_preview(row).ok() == Some(row));
    }
    #[test]
    fn rejects_missing_sender_disguised_as_text_controls_and_overlong_values() {
        let long = "é".repeat(513);
        for row in [
            MessagePreview {
                sender: Some(" "),
                ..EMPTY
            },
            MessagePreview {
                subject: Some("Hi\nNext"),
                ..EMPTY
            },
            MessagePreview {
                snippet: Some(&long),
                ..EMPTY
            },
            MessagePreview {
                received_at: Some(-1),
                ..EMPTY
            },
        ] {
            assert!(message_preview(row).is_err());
        }
    }
}
