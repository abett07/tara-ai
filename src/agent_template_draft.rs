//! Validate proposed agent-template data against the review UI's explicit tool
//! catalog. The returned draft may be shown or edited, never used as a grant.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemplateProposal<'a> {
    pub name: &'a str,
    pub objective: &'a str,
    pub instructions: &'a str,
    pub schedule_description: Option<&'a str>,
    pub proposed_tool_ids: &'a [&'a str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemplateReview<'a> {
    proposal: TemplateProposal<'a>,
}

impl<'a> TemplateReview<'a> {
    pub fn proposal(&self) -> &TemplateProposal<'a> {
        &self.proposal
    }
}

pub fn review_template<'a>(
    proposal: TemplateProposal<'a>,
    allowed_tool_ids: &[&str],
) -> Result<TemplateReview<'a>, &'static str> {
    if proposal.proposed_tool_ids.len() > 16 || allowed_tool_ids.len() > 128 {
        return Err("invalid tool count");
    }
    let valid_text = |s: &str, max: usize, multiline: bool| {
        s.len() <= max
            && !s.trim().is_empty()
            && !s
                .chars()
                .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
    };
    if !valid_text(proposal.name, 80, false)
        || !valid_text(proposal.objective, 1024, true)
        || !valid_text(proposal.instructions, 4096, true)
        || proposal
            .schedule_description
            .is_some_and(|s| !valid_text(s, 256, false))
    {
        return Err("invalid template text");
    }
    let mut allowlist = BTreeSet::new();
    for &id in allowed_tool_ids {
        if !valid_tool_id(id) || !allowlist.insert(id) {
            return Err("invalid or duplicate allowed tool ID");
        }
    }
    let mut requested = BTreeSet::new();
    for &id in proposal.proposed_tool_ids {
        if !valid_tool_id(id) || !allowlist.contains(id) || !requested.insert(id) {
            return Err("invalid, duplicate or unknown proposed tool ID");
        }
    }
    Ok(TemplateReview { proposal })
}

fn valid_tool_id(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 80
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b':'))
        && !["all", "default", "auto", "system", "admin"]
            .iter()
            .any(|x| id.eq_ignore_ascii_case(x))
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: TemplateProposal<'_> = TemplateProposal {
        name: "Read-only researcher",
        objective: "Compare supplied records.",
        instructions: "Check scope.\nKeep sources.",
        schedule_description: Some("Reviewed weekly"),
        proposed_tool_ids: &["library.read"],
    };

    #[test]
    fn preserves_only_supplied_review_data() {
        assert_eq!(
            review_template(P, &["library.read", "notes.draft"])
                .unwrap()
                .proposal(),
            &P
        );
        let manual = TemplateProposal {
            proposed_tool_ids: &[],
            schedule_description: None,
            ..P
        };
        assert_eq!(review_template(manual, &[]).unwrap().proposal(), &manual);
    }

    #[test]
    fn rejects_wildcards_reserved_ids_duplicates_and_unknown_capabilities() {
        for ids in [
            &["unknown"][..],
            &["*"],
            &["SYSTEM"],
            &["library.read", "library.read"],
            &["library.read"; 17],
        ] {
            assert!(
                review_template(
                    TemplateProposal {
                        proposed_tool_ids: ids,
                        ..P
                    },
                    &["library.read"]
                )
                .is_err()
            );
        }
        assert!(review_template(P, &["library.read", "admin"]).is_err());
        assert!(review_template(P, &["library.read", "library.read"]).is_err());
    }

    #[test]
    fn rejects_malformed_templates_without_acting_on_them() {
        assert!(
            review_template(
                TemplateProposal {
                    name: "Agent\t",
                    ..P
                },
                &["library.read"]
            )
            .is_err()
        );
        assert!(
            review_template(
                TemplateProposal {
                    instructions: &"é".repeat(2049),
                    ..P
                },
                &["library.read"]
            )
            .is_err()
        );
        assert!(
            review_template(
                TemplateProposal {
                    schedule_description: Some("\nDaily"),
                    ..P
                },
                &["library.read"]
            )
            .is_err()
        );
    }
}
