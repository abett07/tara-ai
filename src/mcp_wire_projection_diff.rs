//! Compare pinned raw and typed MCP evidence without deciding wire equivalence.

use crate::browser_observation_revision::is_sha256;
use crate::mcp_schema_revision::{ToolRevision, validate_schema_revision};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectionKey<'a> {
    pub tool: ToolRevision<'a>,
    pub sdk_revision_id: i64,
    pub raw_definition_sha256: &'a str,
    pub typed_projection_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldEvidence<'a> {
    Unchecked,
    Compared {
        evidence_id: i64,
        lost_fields: &'a [&'a str],
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diff<'a> {
    Unchecked,
    NoLossReported,
    LostFields(&'a [&'a str]),
}

pub fn projection_diff<'a>(
    reviewed: ProjectionKey<'_>,
    observed: ProjectionKey<'_>,
    evidence: FieldEvidence<'a>,
) -> Result<Diff<'a>, &'static str> {
    validate_schema_revision(reviewed.tool, observed.tool)?;
    if reviewed.sdk_revision_id <= 0
        || !is_sha256(reviewed.raw_definition_sha256)
        || !is_sha256(reviewed.typed_projection_sha256)
        || reviewed != observed
    {
        return Err("stale, ambiguous, or incomplete projection identity");
    }
    let FieldEvidence::Compared {
        evidence_id,
        lost_fields,
    } = evidence
    else {
        return Ok(Diff::Unchecked);
    };
    if evidence_id <= 0 || lost_fields.len() > 64 {
        return Err("missing or excessive field evidence");
    }
    let mut unique = BTreeSet::new();
    for &path in lost_fields {
        if !(2..=256).contains(&path.len())
            || !path.starts_with('/')
            || path.chars().any(char::is_control)
            || !unique.insert(path)
        {
            return Err("invalid or duplicate lost-field pointer");
        }
    }
    Ok(if lost_fields.is_empty() {
        Diff::NoLossReported
    } else {
        Diff::LostFields(lost_fields)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_schema_revision::ServerKey;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const K: ProjectionKey<'_> = ProjectionKey {
        tool: ToolRevision {
            server: ServerKey {
                owner_agent: 0,
                server_id: 1,
                config_revision: 2,
            },
            exact_name: "test",
            input_schema_sha256: SHA,
        },
        sdk_revision_id: 1,
        raw_definition_sha256: SHA,
        typed_projection_sha256: SHA,
    };
    #[test]
    fn identical_digest_strings_never_substitute_for_field_evidence() {
        assert_eq!(
            projection_diff(K, K, FieldEvidence::Unchecked),
            Ok(Diff::Unchecked)
        );
        let fields = &["/extension"][..];
        let raw = FieldEvidence::Compared {
            evidence_id: 1,
            lost_fields: fields,
        };
        assert_eq!(projection_diff(K, K, raw), Ok(Diff::LostFields(fields)));
    }
    #[test]
    fn refuses_stale_server_and_unbacked_comparison() {
        let server = ServerKey {
            config_revision: 3,
            ..K.tool.server
        };
        let other = ProjectionKey {
            tool: ToolRevision { server, ..K.tool },
            ..K
        };
        assert!(projection_diff(K, other, FieldEvidence::Unchecked).is_err());
        let missing = FieldEvidence::Compared {
            evidence_id: 0,
            lost_fields: &[],
        };
        assert!(projection_diff(K, K, missing).is_err());
    }
}
