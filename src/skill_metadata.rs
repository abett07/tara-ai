//! Validates inert skill metadata only; not execution, evaluation, or promotion.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub struct SkillMetadata<'a> {
    pub name: &'a str,
    pub revision: i64,
    pub instructions: &'a [&'a str],
    pub constraints: &'a [&'a str],
    pub source_ids: &'a [i64],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillError {
    InvalidName,
    InvalidRevision,
    InstructionCount,
    ConstraintCount,
    SourceCount,
    InvalidInstruction { index: usize },
    InvalidConstraint { index: usize },
    InvalidSource { index: usize },
    DuplicateSource { index: usize },
    TooLarge,
}

/// Requires 1–12 instructions and 1–8 source IDs; constraints are optional.
/// The 8 KiB budget counts text bytes plus eight bytes per numeric field,
/// not any enclosing serialization or protocol.
pub fn validate_skill(skill: &SkillMetadata<'_>) -> Result<(), SkillError> {
    fn valid(value: &str, limit: usize) -> bool {
        value.len() <= limit && !value.trim().is_empty() && !value.chars().any(char::is_control)
    }

    if !valid(skill.name, 80) {
        return Err(SkillError::InvalidName);
    }
    if skill.revision <= 0 {
        return Err(SkillError::InvalidRevision);
    }
    if !(1..=12).contains(&skill.instructions.len()) {
        return Err(SkillError::InstructionCount);
    }
    if skill.constraints.len() > 8 {
        return Err(SkillError::ConstraintCount);
    }
    if !(1..=8).contains(&skill.source_ids.len()) {
        return Err(SkillError::SourceCount);
    }

    // Counts and individual field lengths are bounded before arithmetic.
    let mut bytes = skill.name.len() + (1 + skill.source_ids.len()) * 8;
    for (index, text) in skill.instructions.iter().enumerate() {
        if !valid(text, 512) {
            return Err(SkillError::InvalidInstruction { index });
        }
        bytes += text.len();
    }
    for (index, text) in skill.constraints.iter().enumerate() {
        if !valid(text, 256) {
            return Err(SkillError::InvalidConstraint { index });
        }
        bytes += text.len();
    }
    if bytes > 8 * 1024 {
        return Err(SkillError::TooLarge);
    }

    let mut seen = BTreeSet::new();
    for (index, &id) in skill.source_ids.iter().enumerate() {
        if id <= 0 {
            return Err(SkillError::InvalidSource { index });
        }
        if !seen.insert(id) {
            return Err(SkillError::DuplicateSource { index });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: SkillMetadata<'_> = SkillMetadata {
        name: "Résumé review",
        revision: 1,
        instructions: &["Check the supplied text."],
        constraints: &["Do not send it."],
        source_ids: &[3, 7],
    };

    #[test]
    fn validates_sources_without_claiming_they_have_been_fetched() {
        assert_eq!(validate_skill(&BASE), Ok(()));
        let check = |source_ids| validate_skill(&SkillMetadata { source_ids, ..BASE });
        assert_eq!(check(&[]), Err(SkillError::SourceCount));
        assert_eq!(check(&[1; 9]), Err(SkillError::SourceCount));
        assert_eq!(check(&[3, 0]), Err(SkillError::InvalidSource { index: 1 }));
        assert_eq!(
            check(&[7, 3, 7]),
            Err(SkillError::DuplicateSource { index: 2 })
        );
    }

    #[test]
    fn rejects_missing_or_invalid_metadata_and_excess_items() {
        assert_eq!(
            validate_skill(&SkillMetadata {
                revision: 0,
                ..BASE
            }),
            Err(SkillError::InvalidRevision)
        );
        assert_eq!(
            validate_skill(&SkillMetadata {
                name: "\tName",
                ..BASE
            }),
            Err(SkillError::InvalidName)
        );
        let instructions = |items| {
            validate_skill(&SkillMetadata {
                instructions: items,
                ..BASE
            })
        };
        assert_eq!(instructions(&[]), Err(SkillError::InstructionCount));
        assert_eq!(
            instructions(&["step"; 13]),
            Err(SkillError::InstructionCount)
        );
        assert_eq!(
            instructions(&["line\nbreak"]),
            Err(SkillError::InvalidInstruction { index: 0 })
        );
        let constraints = |items| {
            validate_skill(&SkillMetadata {
                constraints: items,
                ..BASE
            })
        };
        assert_eq!(constraints(&["limit"; 9]), Err(SkillError::ConstraintCount));
        assert_eq!(
            constraints(&[" "]),
            Err(SkillError::InvalidConstraint { index: 0 })
        );
    }

    #[test]
    fn enforces_total_utf8_budget_even_when_each_field_is_within_limits() {
        let instruction = "é".repeat(256);
        let constraint = "c".repeat(256);
        let instructions = [instruction.as_str(); 12];
        let mut constraints = [constraint.as_str(); 8];
        // 12×512 + 7×256 + 231 + one name byte + three i64s = 8192.
        constraints[7] = &constraint[..231];
        let at_limit = SkillMetadata {
            name: "x",
            instructions: &instructions,
            constraints: &constraints,
            ..BASE
        };
        assert_eq!(validate_skill(&at_limit), Ok(()));
        assert_eq!(
            validate_skill(&SkillMetadata {
                name: "xy",
                ..at_limit
            }),
            Err(SkillError::TooLarge)
        );
    }
}
