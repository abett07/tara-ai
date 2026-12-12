//! Plain-text preview only. This module does not send notifications.

const MAX_NAME_BYTES: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationStatus {
    Pending,
    DueNow,
    Overdue,
    Completed,
    Blocked,
    Failed,
    Cancelled,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NotificationPreview {
    pub title: &'static str,
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewError {
    EmptyName,
    ControlCharacter,
    NameTooLong,
}

/// Accepts up to 160 UTF-8 bytes before trimming; never truncates a name.
pub fn notification_preview(
    task_name: &str,
    status: NotificationStatus,
) -> Result<NotificationPreview, PreviewError> {
    if task_name.len() > MAX_NAME_BYTES {
        return Err(PreviewError::NameTooLong);
    }
    if task_name.chars().any(char::is_control) {
        return Err(PreviewError::ControlCharacter);
    }
    let name = task_name.trim();
    if name.is_empty() {
        return Err(PreviewError::EmptyName);
    }
    let (title, detail) = match status {
        NotificationStatus::Pending => ("Task pending", "is pending"),
        NotificationStatus::DueNow => ("Task due now", "is due now"),
        NotificationStatus::Overdue => ("Task overdue", "is overdue"),
        NotificationStatus::Completed => ("Task completed", "is complete"),
        NotificationStatus::Blocked => ("Task blocked", "is blocked"),
        NotificationStatus::Failed => ("Task failed", "failed"),
        NotificationStatus::Cancelled => ("Task cancelled", "was cancelled"),
    };
    Ok(NotificationPreview {
        title,
        body: format!("“{name}” {detail}."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_literal_unicode_text_and_status() {
        let preview =
            notification_preview("  Réviser 📎 <b>  ", NotificationStatus::DueNow).unwrap();
        assert_eq!(preview.title, "Task due now");
        assert_eq!(preview.body, "“Réviser 📎 <b>” is due now.");
        let preview = notification_preview("Invoice", NotificationStatus::Cancelled).unwrap();
        assert_eq!(preview.body, "“Invoice” was cancelled.");
    }

    #[test]
    fn rejects_invalid_and_oversized_names_without_splitting_unicode() {
        use NotificationStatus::Pending;
        assert_eq!(
            notification_preview(" ", Pending),
            Err(PreviewError::EmptyName)
        );
        assert_eq!(
            notification_preview("\tAlert", Pending),
            Err(PreviewError::ControlCharacter)
        );
        let maximum = "🗂".repeat(40);
        assert!(
            notification_preview(&maximum, Pending)
                .unwrap()
                .body
                .contains(&maximum)
        );
        assert_eq!(
            notification_preview(&"🗂".repeat(41), Pending),
            Err(PreviewError::NameTooLong)
        );
    }
}
