//! Exact digest reference for a reviewed tool learned from a trusted server.

use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerKey {
    pub owner_agent: i64,
    pub server_id: i64,
    pub config_revision: i64,
}
impl ServerKey {
    pub fn is_valid(self) -> bool {
        self.owner_agent >= 0 && self.server_id > 0 && self.config_revision > 0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolRevision<'a> {
    pub server: ServerKey,
    pub exact_name: &'a str,
    pub input_schema_sha256: &'a str,
}

/// Compute digests from the same authoritative schema encoding on both sides.
/// This binding complements (does not replace) the raw definition recheck.
pub fn validate_schema_revision(
    discovered: ToolRevision<'_>,
    reviewed: ToolRevision<'_>,
) -> Result<(), &'static str> {
    if !discovered.server.is_valid()
        || !(1..=128).contains(&discovered.exact_name.len())
        || !discovered
            .exact_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-/".contains(&b))
        || !is_sha256(discovered.input_schema_sha256)
        || discovered != reviewed
    {
        return Err("malformed or stale MCP tool revision");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: ToolRevision<'_> = ToolRevision {
        server: ServerKey {
            owner_agent: 0,
            server_id: 1,
            config_revision: 2,
        },
        exact_name: "local/read",
        input_schema_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    #[test]
    fn pins_tool_name_server_revision_and_digest() {
        assert_eq!(validate_schema_revision(T, T), Ok(()));
        let newer = ServerKey {
            config_revision: 3,
            ..T.server
        };
        for change in [
            ToolRevision { server: newer, ..T },
            ToolRevision {
                exact_name: "local/Read",
                ..T
            },
            ToolRevision {
                input_schema_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                ..T
            },
        ] {
            assert!(validate_schema_revision(T, change).is_err());
        }
    }
    #[test]
    fn invalid_metadata_never_matches_itself() {
        for invalid in [
            ToolRevision {
                exact_name: "x\n",
                ..T
            },
            ToolRevision {
                input_schema_sha256: "no",
                ..T
            },
        ] {
            assert!(validate_schema_revision(invalid, invalid).is_err());
        }
    }
}
