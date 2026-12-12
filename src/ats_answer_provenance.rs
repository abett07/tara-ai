//! Check an authoritative ATS answer against a discrete user confirmation.

use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerSource {
    CandidateFact {
        candidate_revision: i64,
        fact_id: i64,
    },
    UserAnswer {
        answer_revision: i64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnswerBinding<'a> {
    pub owner_agent: i64,
    pub draft_id: i64,
    pub form_revision: i64,
    pub field_id: &'a str,
    pub sensitive: bool,
    pub value_sha256: &'a str,
    pub source: AnswerSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Confirmation<'a> {
    pub confirmation_id: i64,
    pub confirmed: bool,
    pub answer: AnswerBinding<'a>,
}

pub(crate) fn valid_field_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}

pub fn validate_answer_provenance(
    expected: AnswerBinding<'_>,
    confirmation: Confirmation<'_>,
) -> Result<(), &'static str> {
    if expected.owner_agent < 0
        || expected.draft_id <= 0
        || expected.form_revision <= 0
        || !valid_field_id(expected.field_id)
        || !is_sha256(expected.value_sha256)
        || !confirmation.confirmed
        || confirmation.confirmation_id <= 0
        || confirmation.answer != expected
    {
        return Err("invalid, unconfirmed, or stale answer binding");
    }
    match expected.source {
        AnswerSource::CandidateFact {
            candidate_revision,
            fact_id,
        } if !expected.sensitive && candidate_revision > 0 && fact_id > 0 => Ok(()),
        AnswerSource::UserAnswer { answer_revision } if answer_revision > 0 => Ok(()),
        _ => Err("unsupported provenance for this field"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: AnswerBinding<'_> = AnswerBinding {
        owner_agent: 0,
        draft_id: 1,
        form_revision: 2,
        field_id: "first_name",
        sensitive: false,
        value_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        source: AnswerSource::CandidateFact {
            candidate_revision: 1,
            fact_id: 7,
        },
    };
    const C: Confirmation<'_> = Confirmation {
        confirmation_id: 3,
        confirmed: true,
        answer: A,
    };
    #[test]
    fn requires_exact_field_digest_source_and_confirmation() {
        assert_eq!(validate_answer_provenance(A, C), Ok(()));
        for answer in [
            AnswerBinding {
                field_id: "second_name",
                ..A
            },
            AnswerBinding {
                value_sha256: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                ..A
            },
            AnswerBinding {
                source: AnswerSource::CandidateFact {
                    candidate_revision: 2,
                    fact_id: 7,
                },
                ..A
            },
        ] {
            assert!(validate_answer_provenance(A, Confirmation { answer, ..C }).is_err());
        }
        assert!(
            validate_answer_provenance(
                A,
                Confirmation {
                    confirmed: false,
                    ..C
                }
            )
            .is_err()
        );
    }
    #[test]
    fn sensitive_requires_explicit_versioned_user_answer() {
        let sensitive = AnswerBinding {
            sensitive: true,
            ..A
        };
        assert!(
            validate_answer_provenance(
                sensitive,
                Confirmation {
                    answer: sensitive,
                    ..C
                }
            )
            .is_err()
        );
        let user = AnswerBinding {
            source: AnswerSource::UserAnswer { answer_revision: 2 },
            ..sensitive
        };
        assert_eq!(
            validate_answer_provenance(user, Confirmation { answer: user, ..C }),
            Ok(())
        );
    }
}
