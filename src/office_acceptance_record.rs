//! Keep package-structure and observed rendering checks independent.

use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfficeType {
    Docx,
    Xlsx,
    Pptx,
    Odp,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Check {
    pub evidence_id: i64,
    pub outcome: Outcome,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderCheck<'a> {
    pub check: Check,
    pub renderer_version: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcceptanceRecord<'a> {
    pub kind: OfficeType,
    pub file_sha256: &'a str,
    pub structure: Option<Check>,
    pub render: Option<RenderCheck<'a>>,
}

pub fn acceptance_record(
    record: AcceptanceRecord<'_>,
) -> Result<AcceptanceRecord<'_>, &'static str> {
    if !is_sha256(record.file_sha256) || record.structure.is_some_and(|x| x.evidence_id <= 0) {
        return Err("invalid file digest or structure evidence");
    }
    if let Some(r) = record.render {
        let renderer = r.renderer_version;
        if r.check.evidence_id <= 0
            || renderer.len() > 96
            || renderer.trim().is_empty()
            || renderer.chars().any(char::is_control)
            || record
                .structure
                .is_some_and(|s| s.evidence_id == r.check.evidence_id)
        {
            return Err("render requires independent renderer evidence");
        }
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: AcceptanceRecord<'_> = AcceptanceRecord {
        kind: OfficeType::Xlsx,
        file_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        structure: Some(Check {
            evidence_id: 1,
            outcome: Outcome::Passed,
        }),
        render: None,
    };
    #[test]
    fn structural_pass_does_not_imply_render_pass() {
        assert_eq!(acceptance_record(R).unwrap().render, None);
        let r = AcceptanceRecord {
            render: Some(RenderCheck {
                check: Check {
                    evidence_id: 2,
                    outcome: Outcome::Failed,
                },
                renderer_version: "Local renderer fixture 1",
            }),
            ..R
        };
        assert_eq!(acceptance_record(r), Ok(r));
    }
    #[test]
    fn rejects_unsupported_evidence_or_missing_renderer() {
        assert!(
            acceptance_record(AcceptanceRecord {
                file_sha256: "",
                ..R
            })
            .is_err()
        );
        for renderer in ["", "Local renderer fixture 1"] {
            let evidence = RenderCheck {
                check: R.structure.unwrap(),
                renderer_version: renderer,
            };
            assert!(
                acceptance_record(AcceptanceRecord {
                    render: Some(evidence),
                    ..R
                })
                .is_err()
            );
        }
    }
}
