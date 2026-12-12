//! Review metadata for the approved original PDF/DOCX, never extracted text.

use crate::ats_answer_provenance::valid_field_id;
use crate::browser_observation_revision::is_sha256;
use crate::browser_profile_identity::validate_origin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OriginalAttachment<'a> {
    pub owner_agent: i64,
    pub application_id: i64,
    pub resume_version: i64,
    pub library_id: i64,
    pub original_sha256: &'a str,
    pub byte_size: u64,
    pub basename: &'a str,
    pub field_id: &'a str,
    pub origin: &'a str,
    pub session_id: i64,
    pub form_revision: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentStatus {
    Selected,
    ObservedAttached { evidence_id: i64 },
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentReceipt<'a> {
    pub attachment: OriginalAttachment<'a>,
    pub status: AttachmentStatus,
}

pub fn review_attachment(
    approved: OriginalAttachment<'_>,
    receipt: AttachmentReceipt<'_>,
) -> Result<AttachmentStatus, &'static str> {
    let a = approved;
    if a.owner_agent < 0
        || [
            a.application_id,
            a.resume_version,
            a.library_id,
            a.session_id,
            a.form_revision,
        ]
        .iter()
        .any(|&x| x <= 0)
        || !(1..=8 * 1024 * 1024).contains(&a.byte_size)
        || !is_sha256(a.original_sha256)
        || !valid_field_id(a.field_id)
    {
        return Err("invalid or stale attachment binding");
    }
    validate_origin(a.origin)?;
    let name = a.basename;
    if name.len() > 120 || name.trim() != name || name.starts_with('.') || name.contains("..")
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(|c| c.is_control() || matches!(c,
            '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        || !name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.trim().is_empty()
            && (ext.eq_ignore_ascii_case("pdf") || ext.eq_ignore_ascii_case("docx"))) {
        return Err("invalid original document basename");
    }
    if a != receipt.attachment {
        return Err("attachment differs from reviewed original");
    }
    if matches!(receipt.status, AttachmentStatus::ObservedAttached { evidence_id } if evidence_id <= 0)
    {
        return Err("attachment observation lacks evidence");
    }
    Ok(receipt.status)
}

#[cfg(test)]
mod tests {
    use super::*;
    const O: OriginalAttachment<'_> = OriginalAttachment {
        owner_agent: 0,
        application_id: 1,
        resume_version: 2,
        library_id: 3,
        original_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        byte_size: 1100,
        basename: "Résumé.docx",
        field_id: "resume",
        origin: "https://example.test",
        session_id: 4,
        form_revision: 5,
    };
    fn check(
        approved: OriginalAttachment<'_>,
        attachment: OriginalAttachment<'_>,
        status: AttachmentStatus,
    ) -> Result<AttachmentStatus, &'static str> {
        review_attachment(approved, AttachmentReceipt { attachment, status })
    }
    #[test]
    fn selection_and_unknown_are_not_observed_attachment() {
        use AttachmentStatus::*;
        for status in [Selected, Unknown, ObservedAttached { evidence_id: 7 }] {
            assert_eq!(check(O, O, status), Ok(status));
        }
        assert!(check(O, O, ObservedAttached { evidence_id: 0 }).is_err());
    }
    #[test]
    fn rejects_replaced_bytes_metadata_or_scope_and_bad_names() {
        for attachment in [
            OriginalAttachment {
                byte_size: 1101,
                ..O
            },
            OriginalAttachment {
                original_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                ..O
            },
            OriginalAttachment { session_id: 7, ..O },
            OriginalAttachment {
                field_id: "other",
                ..O
            },
        ] {
            assert!(check(O, attachment, AttachmentStatus::Selected).is_err());
        }
        let bad = OriginalAttachment {
            basename: "../cv.pdf",
            ..O
        };
        assert!(check(bad, bad, AttachmentStatus::Selected).is_err());
    }
}
