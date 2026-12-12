//! Render cited exact matches supplied by an upstream matcher; no fit scoring.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvidenceScope {
    pub candidate_revision: i64,
    pub listing_observation: i64,
    /// Which source sections were actually assessed.
    pub title_checked: bool,
    pub description_checked: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchEvidence {
    Title,
    Description,
    TitleAndDescription,
    NoneSupplied,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillClaim<'a> {
    pub skill: &'a str,
    pub evidence: MatchEvidence,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayEvidence {
    ExactMatch { title: bool, description: bool },
    NotFoundInCheckedSources,
    EvidenceIncomplete,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvidenceRow<'a> {
    pub skill: &'a str,
    pub scope: EvidenceScope,
    pub result: DisplayEvidence,
}

pub fn evidence_rows<'a>(
    scope: EvidenceScope,
    claims: &[SkillClaim<'a>],
) -> Result<Vec<EvidenceRow<'a>>, &'static str> {
    if scope.candidate_revision <= 0 || scope.listing_observation <= 0 || claims.len() > 40 {
        return Err("invalid evidence scope or count");
    }
    let mut ordered = BTreeMap::new();
    for claim in claims {
        if claim.skill.len() > 120
            || claim.skill.trim().is_empty()
            || claim.skill.chars().any(char::is_control)
        {
            return Err("invalid skill label");
        }
        let title = matches!(
            claim.evidence,
            MatchEvidence::Title | MatchEvidence::TitleAndDescription
        );
        let description = matches!(
            claim.evidence,
            MatchEvidence::Description | MatchEvidence::TitleAndDescription
        );
        if (title && !scope.title_checked) || (description && !scope.description_checked) {
            return Err("match cites an unassessed source");
        }
        let result = if title || description {
            DisplayEvidence::ExactMatch { title, description }
        } else if scope.title_checked && scope.description_checked {
            DisplayEvidence::NotFoundInCheckedSources
        } else {
            DisplayEvidence::EvidenceIncomplete
        };
        if ordered
            .insert(
                claim.skill,
                EvidenceRow {
                    skill: claim.skill,
                    scope,
                    result,
                },
            )
            .is_some()
        {
            return Err("duplicate exact skill label");
        }
    }
    Ok(ordered.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: EvidenceScope = EvidenceScope {
        candidate_revision: 1,
        listing_observation: 7,
        title_checked: true,
        description_checked: false,
    };
    #[test]
    fn keeps_exact_match_separate_from_missing_evidence() {
        let claims = [
            SkillClaim {
                skill: "Rust",
                evidence: MatchEvidence::Title,
            },
            SkillClaim {
                skill: "C++",
                evidence: MatchEvidence::NoneSupplied,
            },
        ];
        let rows = evidence_rows(S, &claims).unwrap();
        assert_eq!(rows[0].result, DisplayEvidence::EvidenceIncomplete);
        assert_eq!(
            rows[1].result,
            DisplayEvidence::ExactMatch {
                title: true,
                description: false
            }
        );
        assert_eq!(rows[1].scope.listing_observation, 7);
        let all = EvidenceScope {
            description_checked: true,
            ..S
        };
        assert_eq!(
            evidence_rows(all, &claims).unwrap()[0].result,
            DisplayEvidence::NotFoundInCheckedSources
        );
    }
    #[test]
    fn rejects_missing_sources_and_duplicates() {
        let claim = SkillClaim {
            skill: "Rust",
            evidence: MatchEvidence::Description,
        };
        assert!(evidence_rows(S, &[claim]).is_err());
        let observed = SkillClaim {
            evidence: MatchEvidence::Title,
            ..claim
        };
        assert!(evidence_rows(S, &[observed, observed]).is_err());
    }
}
