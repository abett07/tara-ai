//! Plain-text ATS field rows. This model never accepts or displays answers.

use crate::ats_field_descriptor::{FieldDescriptor, FieldKind, validate_fields};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldState<'a> {
    pub field_id: &'a str,
    pub sensitive: bool,
    pub has_value: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Unknown,
    MissingRequired,
    EmptyOptional,
    Provided,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormRow<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub kind: FieldKind<'a>,
    pub required: bool,
    pub sensitive: Option<bool>,
    pub presence: Presence,
}

pub fn form_rows<'a>(
    fields: &[FieldDescriptor<'a>],
    states: &[FieldState<'_>],
) -> Result<Vec<FormRow<'a>>, &'static str> {
    validate_fields(fields)?;
    if states.len() > fields.len() {
        return Err("too many states");
    }
    let mut by_id = std::collections::BTreeMap::new();
    for s in states {
        if s.field_id.len() > 64
            || !fields.iter().any(|f| f.id == s.field_id)
            || by_id.insert(s.field_id, s).is_some()
        {
            return Err("unknown or duplicate field state");
        }
    }
    Ok(fields
        .iter()
        .map(|f| {
            let state = by_id.get(f.id);
            let presence = match state.map(|s| s.has_value) {
                Some(true) => Presence::Provided,
                Some(false) if f.required => Presence::MissingRequired,
                Some(false) => Presence::EmptyOptional,
                None => Presence::Unknown,
            };
            FormRow {
                id: f.id,
                label: f.label,
                kind: f.kind,
                required: f.required,
                sensitive: state.map(|s| s.sensitive),
                presence,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIELDS: [FieldDescriptor<'_>; 3] = [
        FieldDescriptor {
            id: "a",
            label: "<literal>",
            required: true,
            kind: FieldKind::Text,
        },
        FieldDescriptor {
            id: "b",
            label: "Extra",
            required: false,
            kind: FieldKind::Checkbox,
        },
        FieldDescriptor {
            id: "c",
            label: "File",
            required: true,
            kind: FieldKind::File,
        },
    ];
    #[test]
    fn keeps_unknown_distinct_and_returns_no_answers() {
        let rows = form_rows(
            &FIELDS,
            &[
                FieldState {
                    field_id: "a",
                    sensitive: true,
                    has_value: false,
                },
                FieldState {
                    field_id: "b",
                    sensitive: false,
                    has_value: false,
                },
            ],
        )
        .unwrap();
        assert_eq!(
            (rows[0].label, rows[0].sensitive, rows[0].presence),
            ("<literal>", Some(true), Presence::MissingRequired)
        );
        assert_eq!(rows[1].presence, Presence::EmptyOptional);
        assert_eq!(
            (rows[2].sensitive, rows[2].presence),
            (None, Presence::Unknown)
        );
    }
    #[test]
    fn rejects_duplicates_and_unrecognized_ids() {
        let a = FieldState {
            field_id: "a",
            sensitive: false,
            has_value: true,
        };
        assert!(form_rows(&FIELDS, &[a, a]).is_err());
        assert!(
            form_rows(
                &FIELDS,
                &[FieldState {
                    field_id: "other",
                    ..a
                }]
            )
            .is_err()
        );
        assert!(form_rows(&[FIELDS[0]; 2], &[]).is_err());
    }
}
