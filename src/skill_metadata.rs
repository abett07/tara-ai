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

/// Explicit local inventory registration. Version/source attribution is supplied by the
/// reviewed inventory, never inferred from instructions or a directory name.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstalledRegistration {
    pub id: String,
    pub version: String,
    pub directory: String,
    pub source: String,
    pub owner: i64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstalledIdentity {
    pub id: String,
    pub version: String,
    /// Exact absolute SKILL.md location, separate from asserted source attribution.
    pub path: String,
    pub source: String,
    pub owner: i64,
    pub sha256: String,
}

/// A bounded, hash-verified snapshot; discovery grants no execution authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledSkill {
    identity: InstalledIdentity,
    instructions: String,
}
impl InstalledSkill {
    pub fn identity(&self) -> &InstalledIdentity {
        &self.identity
    }
    pub fn instructions(&self) -> &str {
        &self.instructions
    }
}

pub const MAX_INSTALLED_SKILLS: usize = 128;
pub const MAX_INSTALLED_SKILL_BYTES: usize = 64 * 1024;
pub const MAX_INSTALLED_INVENTORY_BYTES: usize = 1024 * 1024;

fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= max && !s.chars().any(char::is_control)
}

/// Read only the explicitly registered immediate children of one authorized local
/// root. No recursive scan, install, frontmatter evaluation, activation or calls.
/// Reject the whole inventory on stale hashes, duplicates or excess bounds; never
/// silently truncate. Caller must refresh before approval, claim and completion.
#[cfg(unix)]
pub fn discover_installed(
    root: &std::path::Path,
    registrations: &[InstalledRegistration],
) -> Result<Vec<InstalledSkill>, &'static str> {
    use rustix::fs::{self, Mode, OFlags};
    use std::io::Read;
    let raw = root.to_str().ok_or("non-UTF8 skill root")?;
    if !raw.starts_with('/') || !label(raw, 4096) || registrations.len() > MAX_INSTALLED_SKILLS {
        return Err("invalid skill inventory bounds");
    }
    let parts: Vec<_> = raw[1..].split('/').collect();
    if parts.len() > 64
        || parts
            .iter()
            .any(|p| !label(p, 255) || matches!(*p, "." | ".."))
    {
        return Err("invalid skill root components");
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut fd = fs::open("/", flags, Mode::empty()).map_err(|_| "skill root unavailable")?;
    for part in parts {
        fd = fs::openat(&fd, part, flags, Mode::empty()).map_err(|_| "unsafe skill root")?;
    }
    let mut ids = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut total = 0;
    let mut out = Vec::new();
    for r in registrations {
        if !label(&r.id, 128)
            || !label(&r.version, 128)
            || !label(&r.source, 512)
            || r.owner < 0
            || !label(&r.directory, 128)
            || r.directory.contains('/')
            || matches!(r.directory.as_str(), "." | "..")
            || r.sha256.len() != 64
            || !r
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !ids.insert(&r.id)
            || !paths.insert(&r.directory)
        {
            return Err("invalid or duplicate installed registration");
        }
        let dir = fs::openat(&fd, r.directory.as_str(), flags, Mode::empty())
            .map_err(|_| "installed skill directory unavailable")?;
        let file = fs::openat(
            &dir,
            "SKILL.md",
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| "installed skill file unavailable")?;
        let file = std::fs::File::from(file);
        let meta = file
            .metadata()
            .map_err(|_| "installed skill metadata unavailable")?;
        if !meta.is_file() || meta.len() > MAX_INSTALLED_SKILL_BYTES as u64 {
            return Err("installed skill file bounds");
        }
        let mut bytes = Vec::new();
        file.take((MAX_INSTALLED_SKILL_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| "installed skill read failed")?;
        total += bytes.len();
        if bytes.is_empty()
            || bytes.len() > MAX_INSTALLED_SKILL_BYTES
            || total > MAX_INSTALLED_INVENTORY_BYTES
            || crate::benchmark_store::sha(&bytes) != r.sha256
        {
            return Err("installed skill changed or exceeded budget");
        }
        let instructions = String::from_utf8(bytes).map_err(|_| "installed skill must be UTF8")?;
        if instructions.trim().is_empty()
            || instructions
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
        {
            return Err("invalid installed skill text");
        }
        out.push(InstalledSkill {
            identity: InstalledIdentity {
                id: r.id.clone(),
                version: r.version.clone(),
                source: r.source.clone(),
                owner: r.owner,
                sha256: r.sha256.clone(),
                path: format!("{raw}/{}/SKILL.md", r.directory),
            },
            instructions,
        });
    }
    out.sort_by(|a, b| a.identity.id.cmp(&b.identity.id));
    Ok(out)
}

#[cfg(not(unix))]
pub fn discover_installed(
    _: &std::path::Path,
    _: &[InstalledRegistration],
) -> Result<Vec<InstalledSkill>, &'static str> {
    Err("safe installed skill discovery unavailable on this platform")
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
