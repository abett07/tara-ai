//! Compare authoritative form snapshots, not answer text or DOM state.

use crate::ats_field_descriptor::{FieldDescriptor, validate_fields};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
pub struct Form<'a> {
    pub owner_agent: i64,
    pub draft_id: i64,
    pub session_id: i64,
    pub form_id: i64,
    pub form_revision: i64,
    pub fields: &'a [FieldDescriptor<'a>],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldChange<'a> {
    pub field_id: &'a str,
    pub before: Option<FieldDescriptor<'a>>,
    pub after: Option<FieldDescriptor<'a>>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct FormChanges<'a> {
    pub identity_changed: bool,
    pub requires_fresh_review: bool,
    pub fields: Vec<FieldChange<'a>>,
}

pub fn compare_forms<'a>(
    reviewed: Form<'a>,
    current: Form<'a>,
) -> Result<FormChanges<'a>, &'static str> {
    for f in [reviewed, current] {
        if f.owner_agent < 0
            || [f.draft_id, f.session_id, f.form_id, f.form_revision]
                .iter()
                .any(|&id| id <= 0)
        {
            return Err("invalid form identity");
        }
        validate_fields(f.fields)?;
    }
    if (reviewed.owner_agent, reviewed.draft_id) != (current.owner_agent, current.draft_id) {
        return Err("form is outside the reviewed application scope");
    }
    let identity_changed =
        (reviewed.form_id, reviewed.session_id) != (current.form_id, current.session_id);
    if !identity_changed && current.form_revision < reviewed.form_revision {
        return Err("current form revision moved backwards");
    }
    let by_id = |s: Form<'a>| {
        s.fields
            .iter()
            .map(|&f| (f.id, f))
            .collect::<BTreeMap<_, _>>()
    };
    let (old, new) = (by_id(reviewed), by_id(current));
    let fields: Vec<_> = old
        .keys()
        .chain(new.keys())
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|field_id| {
            let (before, after) = (old.get(field_id).copied(), new.get(field_id).copied());
            (before != after).then_some(FieldChange {
                field_id,
                before,
                after,
            })
        })
        .collect();
    Ok(FormChanges {
        identity_changed,
        requires_fresh_review: identity_changed
            || reviewed.form_revision != current.form_revision
            || !fields.is_empty(),
        fields,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ats_field_descriptor::FieldKind;
    const F: FieldDescriptor<'_> = FieldDescriptor {
        id: "shift",
        label: "Shift",
        required: false,
        kind: FieldKind::Select(&["day", "night"]),
    };
    const OLD: Form<'_> = Form {
        owner_agent: 0,
        draft_id: 1,
        session_id: 2,
        form_id: 3,
        form_revision: 4,
        fields: &[F],
    };
    #[test]
    fn reports_required_option_and_field_identity_changes() {
        let changed = FieldDescriptor {
            required: true,
            kind: FieldKind::Select(&["night"]),
            ..F
        };
        let current = Form {
            fields: &[changed],
            ..OLD
        };
        let diff = compare_forms(OLD, current).unwrap();
        assert!(diff.requires_fresh_review);
        assert_eq!(diff.fields[0].before, Some(F));
        assert_eq!(diff.fields[0].after, Some(changed));
        let other = Form {
            fields: &[FieldDescriptor { id: "hours", ..F }],
            ..OLD
        };
        let fields = compare_forms(OLD, other).unwrap().fields;
        assert_eq!((fields[0].before, fields[1].after), (None, None));
    }
    #[test]
    fn stale_session_or_revision_requires_review_and_cross_owner_is_invalid() {
        let changed = |f| compare_forms(OLD, f).unwrap();
        assert!(!changed(OLD).requires_fresh_review);
        assert!(
            changed(Form {
                session_id: 9,
                ..OLD
            })
            .identity_changed
        );
        assert!(
            changed(Form {
                form_revision: 5,
                ..OLD
            })
            .requires_fresh_review
        );
        let other = Form {
            owner_agent: 1,
            ..OLD
        };
        assert!(compare_forms(OLD, other).is_err());
    }
}
