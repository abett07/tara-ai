//! Checks provenance of reviewed paired runs, not their score or skill eligibility.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CasePin<'a> {
    pub case_id: i64,
    pub digest: &'a str,
    pub skill_revision: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunReview<'a> {
    pub case_id: i64,
    pub case_digest: &'a str,
    pub run_id: i64,
    pub skill_revision: Option<i64>,
    pub scoring_evidence_id: i64,
    pub reviewed: bool,
}

pub fn validate_pair(
    pin: CasePin<'_>,
    baseline: RunReview<'_>,
    skill: RunReview<'_>,
) -> Result<(), &'static str> {
    if pin.case_id <= 0
        || pin.skill_revision <= 0
        || pin.digest.len() != 64
        || !pin
            .digest
            .bytes()
            .all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
    {
        return Err("invalid pinned evaluation case");
    }
    if baseline.run_id == skill.run_id
        || baseline.skill_revision.is_some()
        || skill.skill_revision != Some(pin.skill_revision)
    {
        return Err("invalid baseline/skill run pairing");
    }
    for r in [baseline, skill] {
        if !r.reviewed
            || r.run_id <= 0
            || r.scoring_evidence_id <= 0
            || r.case_id != pin.case_id
            || r.case_digest != pin.digest
        {
            return Err("missing review evidence or mismatched case");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const PIN: CasePin<'_> = CasePin {
        case_id: 3,
        digest: DIGEST,
        skill_revision: 6,
    };
    const BASE: RunReview<'_> = RunReview {
        case_id: 3,
        case_digest: DIGEST,
        run_id: 2,
        skill_revision: None,
        scoring_evidence_id: 7,
        reviewed: true,
    };
    const SKILL: RunReview<'_> = RunReview {
        run_id: 9,
        skill_revision: Some(6),
        scoring_evidence_id: 8,
        ..BASE
    };
    #[test]
    fn binds_reviewed_pair_to_exact_case_and_skill_revision() {
        assert_eq!(validate_pair(PIN, BASE, SKILL), Ok(()));
        for skill in [
            RunReview { run_id: 2, ..SKILL },
            RunReview {
                case_id: 4,
                ..SKILL
            },
            RunReview {
                skill_revision: Some(5),
                ..SKILL
            },
            RunReview {
                case_digest: "different",
                ..SKILL
            },
        ] {
            assert!(validate_pair(PIN, BASE, skill).is_err());
        }
    }
    #[test]
    fn demands_review_and_valid_evidence_without_fabricating_score() {
        assert!(
            validate_pair(
                PIN,
                RunReview {
                    reviewed: false,
                    ..BASE
                },
                SKILL
            )
            .is_err()
        );
        assert!(
            validate_pair(
                PIN,
                BASE,
                RunReview {
                    scoring_evidence_id: 0,
                    ..SKILL
                }
            )
            .is_err()
        );
        assert!(
            validate_pair(
                CasePin {
                    digest: &"A".repeat(64),
                    ..PIN
                },
                BASE,
                SKILL
            )
            .is_err()
        );
    }
}
