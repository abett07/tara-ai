//! Check structural bindings before showing an application review manifest.
//! Caller must supply authoritative fields, bind reviewed values separately,
//! and recheck ownership/revisions at the transaction boundary. No submission.

use crate::ats_field_descriptor::{FieldDescriptor, validate_fields};
use crate::browser_destination::{Destination, display_destination};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplicationBinding<'a> {
    pub owner_agent: i64,
    pub draft_id: i64,
    pub draft_revision: i64,
    pub candidate_version: i64,
    pub resume_version: i64,
    pub source_observation: i64,
    pub destination: Destination<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewedField<'a> {
    pub id: &'a str,
    pub confirmed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewSnapshot<'a> {
    pub binding: ApplicationBinding<'a>,
    pub reviewed_fields: &'a [ReviewedField<'a>],
}

pub fn validate_application_review(
    expected: ApplicationBinding<'_>,
    fields: &[FieldDescriptor<'_>],
    snapshot: ReviewSnapshot<'_>,
) -> Result<(), &'static str> {
    let b = snapshot.binding;
    if b != expected
        || b.owner_agent < 0
        || [
            b.draft_id,
            b.draft_revision,
            b.candidate_version,
            b.resume_version,
            b.source_observation,
        ]
        .iter()
        .any(|&id| id <= 0)
    {
        return Err("missing or stale application binding");
    }
    display_destination(b.destination)?;
    validate_fields(fields)?;
    if fields.is_empty() || snapshot.reviewed_fields.len() > fields.len() {
        return Err("missing field descriptors or too many reviewed fields");
    }
    let mut reviewed = BTreeMap::new();
    for field in snapshot.reviewed_fields {
        if field.id.len() > 64
            || !fields.iter().any(|f| f.id == field.id)
            || reviewed.insert(field.id, field.confirmed).is_some()
        {
            return Err("unknown or duplicate reviewed field");
        }
    }
    if fields
        .iter()
        .any(|f| f.required && reviewed.get(f.id) != Some(&true))
    {
        return Err("required field lacks explicit confirmation");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ats_field_descriptor::FieldKind;
    const B: ApplicationBinding<'_> = ApplicationBinding {
        owner_agent: 0,
        draft_id: 1,
        draft_revision: 2,
        candidate_version: 3,
        resume_version: 4,
        source_observation: 5,
        destination: Destination {
            hostname: "fixture.example.org",
            port: 443,
            path: "/form",
        },
    };
    const REQUIRED: FieldDescriptor<'_> = FieldDescriptor {
        id: "name",
        label: "Name",
        required: true,
        kind: FieldKind::Text,
    };
    const SNAPSHOT: ReviewSnapshot<'_> = ReviewSnapshot {
        binding: B,
        reviewed_fields: &[ReviewedField {
            id: "name",
            confirmed: true,
        }],
    };

    #[test]
    fn binds_exact_identity_destination_and_reviewed_fields() {
        assert_eq!(
            validate_application_review(B, &[REQUIRED], SNAPSHOT),
            Ok(())
        );
        let changed = ApplicationBinding {
            destination: Destination {
                path: "/other",
                ..B.destination
            },
            ..B
        };
        for expected in [
            changed,
            ApplicationBinding {
                draft_revision: 3,
                ..B
            },
            ApplicationBinding {
                resume_version: 9,
                ..B
            },
            ApplicationBinding {
                owner_agent: 9,
                ..B
            },
        ] {
            assert!(validate_application_review(expected, &[REQUIRED], SNAPSHOT).is_err());
        }
    }
    #[test]
    fn rejects_missing_duplicates_and_unconfirmed_required_fields() {
        assert!(
            validate_application_review(
                B,
                &[],
                ReviewSnapshot {
                    reviewed_fields: &[],
                    ..SNAPSHOT
                }
            )
            .is_err()
        );
        let field = SNAPSHOT.reviewed_fields[0];
        let optional = FieldDescriptor {
            id: "optional",
            required: false,
            ..REQUIRED
        };
        for reviewed_fields in [
            &[][..],
            &[ReviewedField {
                confirmed: false,
                ..field
            }],
            &[field, field],
            &[ReviewedField {
                id: "unknown",
                ..field
            }],
        ] {
            assert!(
                validate_application_review(
                    B,
                    &[REQUIRED, optional],
                    ReviewSnapshot {
                        reviewed_fields,
                        ..SNAPSHOT
                    }
                )
                .is_err()
            );
        }
        let invalid = ApplicationBinding {
            source_observation: 0,
            ..B
        };
        assert!(
            validate_application_review(
                invalid,
                &[REQUIRED],
                ReviewSnapshot {
                    binding: invalid,
                    ..SNAPSHOT
                }
            )
            .is_err()
        );
    }
}
