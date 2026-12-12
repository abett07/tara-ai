//! Deduplicates only exact, namespaced identities; does not fetch or normalize sources.

use std::collections::BTreeSet;

const MAX_IDENTITIES: usize = 200;
const MAX_NAMESPACE_BYTES: usize = 80;
const MAX_EXTERNAL_ID_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SourceIdentity<'a> {
    pub namespace: &'a str,
    pub external_id: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityError {
    TooManyIdentities,
    InvalidNamespace { index: usize },
    InvalidExternalId { index: usize },
}

/// Returns the zero-based index of each first occurrence, in input order.
/// Exact equality includes case and whitespace; these are never normalized.
pub fn first_unique_indices(
    identities: &[SourceIdentity<'_>],
) -> Result<Vec<usize>, IdentityError> {
    if identities.len() > MAX_IDENTITIES {
        return Err(IdentityError::TooManyIdentities);
    }
    let valid = |value: &str, max_bytes| {
        value.len() <= max_bytes && !value.trim().is_empty() && !value.chars().any(char::is_control)
    };
    let mut seen = BTreeSet::new();
    let mut first = Vec::new();
    for (index, &id) in identities.iter().enumerate() {
        if !valid(id.namespace, MAX_NAMESPACE_BYTES) {
            return Err(IdentityError::InvalidNamespace { index });
        }
        if !valid(id.external_id, MAX_EXTERNAL_ID_BYTES) {
            return Err(IdentityError::InvalidExternalId { index });
        }
        if seen.insert(id) {
            first.push(index);
        }
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity<'a>(namespace: &'a str, external_id: &'a str) -> SourceIdentity<'a> {
        SourceIdentity {
            namespace,
            external_id,
        }
    }

    #[test]
    fn preserves_first_and_distinct_namespaces_and_ids() {
        let items = [
            identity("source-b", "α"),
            identity("source-a", "α"),
            identity("source-b", "α"),
            identity("source-b", "Α"),
            identity("source-b", " α "),
            identity("source-a", "α"),
        ];
        assert_eq!(first_unique_indices(&items), Ok(vec![0, 1, 3, 4]));
    }

    #[test]
    fn validates_both_fields_and_reports_bad_index() {
        let normal = identity("board", "job-1");
        for namespace in ["", "  ", "x\n", &"a".repeat(81)] {
            assert_eq!(
                first_unique_indices(&[normal, identity(namespace, "job-2")]),
                Err(IdentityError::InvalidNamespace { index: 1 })
            );
        }
        for external_id in ["", "\u{a0}", "broken\0", &"α".repeat(257)] {
            assert_eq!(
                first_unique_indices(&[identity("board", external_id)]),
                Err(IdentityError::InvalidExternalId { index: 0 })
            );
        }
    }

    #[test]
    fn bounds_batch_size() {
        let item = identity("board", "job-1");
        assert_eq!(first_unique_indices(&[]), Ok(vec![]));
        assert_eq!(first_unique_indices(&[item; 200]), Ok(vec![0]));
        assert_eq!(
            first_unique_indices(&[item; 201]),
            Err(IdentityError::TooManyIdentities)
        );
    }
}
