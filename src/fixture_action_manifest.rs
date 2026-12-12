//! Validate an inert action sequence for an explicitly approved local fixture.

use crate::ats_field_descriptor::{FieldDescriptor, FieldKind, validate_fields};
use crate::browser_observation_revision::is_sha256;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<'a> {
    Enter(&'a str),
    Attach(&'a str),
    SubmitSynthetic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixtureBinding<'a> {
    pub owner_agent: i64,
    pub fixture_id: i64,
    pub approval_revision: i64,
    pub origin: &'a str,
    pub fields_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest<'a> {
    pub binding: FixtureBinding<'a>,
    pub steps: &'a [Step<'a>],
}

pub fn validate_fixture_manifest(
    configured_port: u16,
    fields: &[FieldDescriptor<'_>],
    approved: Manifest<'_>,
    proposed: Manifest<'_>,
) -> Result<(), &'static str> {
    let b = approved.binding;
    if configured_port == 0
        || b.owner_agent < 0
        || b.fixture_id <= 0
        || b.approval_revision <= 0
        || b.origin != format!("http://127.0.0.1:{configured_port}")
        || !is_sha256(b.fields_sha256)
        || !(1..=65).contains(&approved.steps.len())
    {
        return Err("manifest is outside approved synthetic fixture bounds");
    }
    validate_fields(fields)?;
    let mut entered = BTreeSet::new();
    for (i, &step) in approved.steps.iter().enumerate() {
        let id = match step {
            Step::Enter(id) | Step::Attach(id) => id,
            Step::SubmitSynthetic => {
                if i != approved.steps.len() - 1
                    || fields.iter().any(|f| f.required && !entered.contains(f.id))
                {
                    return Err("synthetic submit must follow the required steps");
                }
                continue;
            }
        };
        if id.len() > 64
            || !entered.insert(id)
            || !fields.iter().any(|f| {
                f.id == id && matches!(f.kind, FieldKind::File) == matches!(step, Step::Attach(_))
            })
        {
            return Err("unknown, wrong-kind or duplicate field");
        }
    }
    if approved != proposed {
        return Err("fixture action sequence or approval has changed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const B: FixtureBinding<'_> = FixtureBinding {
        owner_agent: 0,
        fixture_id: 1,
        approval_revision: 2,
        origin: "http://127.0.0.1:8090",
        fields_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    const F: &[FieldDescriptor<'_>] = &[FieldDescriptor {
        id: "resume",
        label: "Résumé",
        required: true,
        kind: FieldKind::File,
    }];
    const M: Manifest<'_> = Manifest {
        binding: B,
        steps: &[Step::Attach("resume"), Step::SubmitSynthetic],
    };
    #[test]
    fn accepts_only_exact_approved_sequence_and_version() {
        assert_eq!(validate_fixture_manifest(8090, F, M, M), Ok(()));
        let binding = FixtureBinding {
            approval_revision: 3,
            ..B
        };
        assert!(validate_fixture_manifest(8090, F, M, Manifest { binding, ..M }).is_err());
        let steps = &[Step::SubmitSynthetic, Step::Attach("resume")];
        assert!(validate_fixture_manifest(8090, F, M, Manifest { steps, ..M }).is_err());
    }
    #[test]
    fn rejects_public_origin_incorrect_field_or_premature_submit() {
        let foreign = FixtureBinding {
            origin: "https://example.test",
            ..B
        };
        let manifest = Manifest {
            binding: foreign,
            ..M
        };
        assert!(validate_fixture_manifest(8090, F, manifest, manifest).is_err());
        for steps in [
            &[Step::Enter("resume")][..],
            &[Step::Attach("other")],
            &[Step::SubmitSynthetic],
        ] {
            let manifest = Manifest { steps, ..M };
            assert!(validate_fixture_manifest(8090, F, manifest, manifest).is_err());
        }
    }
}
