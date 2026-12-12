//! Validate explicit form descriptors only. No DOM access, filling, or submission.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind<'a> {
    Text,
    Select(&'a [&'a str]),
    Checkbox,
    File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDescriptor<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub required: bool,
    pub kind: FieldKind<'a>,
}

pub fn validate_fields(fields: &[FieldDescriptor<'_>]) -> Result<(), &'static str> {
    if fields.len() > 64 {
        return Err("more than 64 fields");
    }
    let mut ids = BTreeSet::new();
    let valid =
        |s: &str, max| s.len() <= max && !s.trim().is_empty() && !s.chars().any(char::is_control);
    for field in fields {
        if field.id.is_empty()
            || field.id.len() > 64
            || !field
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
            || !ids.insert(field.id)
            || !valid(field.label, 160)
        {
            return Err("invalid field identity or label");
        }
        if let FieldKind::Select(options) = field.kind {
            if !(1..=32).contains(&options.len()) {
                return Err("invalid select option count");
            }
            let mut unique = BTreeSet::new();
            for &option in options {
                if !valid(option, 128) || !unique.insert(option) {
                    return Err("invalid or duplicate option");
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIELD: FieldDescriptor<'_> = FieldDescriptor {
        id: "profile.name",
        label: "Name",
        required: true,
        kind: FieldKind::Text,
    };
    #[test]
    fn accepts_explicit_kinds_with_only_select_options() {
        let fields = [
            FIELD,
            FieldDescriptor {
                id: "file",
                label: "File",
                kind: FieldKind::File,
                ..FIELD
            },
            FieldDescriptor {
                id: "ack",
                label: "Acknowledgement",
                kind: FieldKind::Checkbox,
                ..FIELD
            },
            FieldDescriptor {
                id: "choice",
                kind: FieldKind::Select(&["a", "b"]),
                ..FIELD
            },
        ];
        assert_eq!(validate_fields(&fields), Ok(()));
    }
    #[test]
    fn rejects_duplicate_ids_invalid_labels_and_malformed_required_selects() {
        assert!(validate_fields(&[FIELD, FIELD]).is_err());
        assert!(validate_fields(&[FIELD; 65]).is_err());
        assert!(validate_fields(&[FieldDescriptor { id: "a b", ..FIELD }]).is_err());
        assert!(
            validate_fields(&[FieldDescriptor {
                label: "a\nb",
                ..FIELD
            }])
            .is_err()
        );
        for opts in [&[][..], &["a", "a"], &["\t"], &["a"; 33]] {
            assert!(
                validate_fields(&[FieldDescriptor {
                    kind: FieldKind::Select(opts),
                    ..FIELD
                }])
                .is_err()
            );
        }
    }
}
