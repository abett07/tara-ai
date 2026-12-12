//! Project approved original metadata and optional ATS observation separately.

use crate::resume_attachment_receipt::{
    AttachmentReceipt, AttachmentStatus, OriginalAttachment, review_attachment,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentPreview<'a> {
    pub basename: &'a str,
    pub byte_size: u64,
    pub sha256: &'a str,
    pub field_id: &'a str,
    pub receipt_status: Option<AttachmentStatus>,
}

pub fn attachment_preview<'a>(
    owner: i64,
    approved: OriginalAttachment<'a>,
    observation: Option<AttachmentReceipt<'_>>,
) -> Result<AttachmentPreview<'a>, &'static str> {
    if owner != approved.owner_agent {
        return Err("attachment belongs to a different owner");
    }
    let receipt_status = match observation {
        Some(receipt) => Some(review_attachment(approved, receipt)?),
        None => {
            // Run the existing shape check, without emitting any observed status.
            review_attachment(
                approved,
                AttachmentReceipt {
                    attachment: approved,
                    status: AttachmentStatus::Unknown,
                },
            )?;
            None
        }
    };
    Ok(AttachmentPreview {
        basename: approved.basename,
        byte_size: approved.byte_size,
        sha256: approved.original_sha256,
        field_id: approved.field_id,
        receipt_status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: OriginalAttachment<'_> = OriginalAttachment {
        owner_agent: 0,
        application_id: 1,
        resume_version: 1,
        library_id: 2,
        original_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        byte_size: 100,
        basename: "Résumé.docx",
        field_id: "resume",
        origin: "https://example.test",
        session_id: 3,
        form_revision: 4,
    };
    #[test]
    fn approved_metadata_does_not_create_a_receipt() {
        let preview = attachment_preview(0, A, None).unwrap();
        assert_eq!(
            (preview.basename, preview.byte_size, preview.receipt_status),
            ("Résumé.docx", 100, None)
        );
        let receipt = AttachmentReceipt {
            attachment: A,
            status: AttachmentStatus::Unknown,
        };
        assert_eq!(
            attachment_preview(0, A, Some(receipt))
                .unwrap()
                .receipt_status,
            Some(AttachmentStatus::Unknown)
        );
    }
    #[test]
    fn validates_no_receipt_case_and_rejects_stale_observation() {
        assert!(attachment_preview(1, A, None).is_err());
        assert!(
            attachment_preview(
                0,
                OriginalAttachment {
                    basename: "../résumé.docx",
                    ..A
                },
                None
            )
            .is_err()
        );
        let r = AttachmentReceipt {
            attachment: OriginalAttachment {
                form_revision: 5,
                ..A
            },
            status: AttachmentStatus::ObservedAttached { evidence_id: 7 },
        };
        assert!(attachment_preview(0, A, Some(r)).is_err());
    }
}
