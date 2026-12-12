//! Edits only the stable ID sequence. Map the resulting order back to the
//! authoritative blocks and recheck the document revision at save.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceEdit {
    Insert {
        index: usize,
        id: i64,
    },
    Delete {
        index: usize,
        id: i64,
    },
    /// Destination is the final position in the new sequence.
    Move {
        index: usize,
        id: i64,
        to: usize,
    },
}

pub fn edit_sequence(
    current: &[i64],
    expected: &[i64],
    action: SequenceEdit,
) -> Result<Vec<i64>, &'static str> {
    if current.len() > 100 || current != expected {
        return Err("stale or oversized block sequence");
    }
    let mut ids = BTreeSet::new();
    if current.iter().any(|&id| id <= 0 || !ids.insert(id)) {
        return Err("block IDs must be positive and unique");
    }
    let mut next = current.to_vec();
    match action {
        SequenceEdit::Insert { index, id }
            if index <= next.len() && next.len() < 100 && id > 0 && !ids.contains(&id) =>
        {
            next.insert(index, id)
        }
        SequenceEdit::Delete { index, id } if next.get(index) == Some(&id) => {
            next.remove(index);
        }
        SequenceEdit::Move { index, id, to } if next.get(index) == Some(&id) && to < next.len() => {
            next.remove(index);
            next.insert(to, id);
        }
        _ => return Err("invalid block edit"),
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::{SequenceEdit::*, *};
    #[test]
    fn edits_exact_order_without_replacing_identities() {
        let before = [7, 1, 3];
        let added = edit_sequence(&before, &before, Insert { index: 1, id: 9 }).unwrap();
        assert_eq!(added, [7, 9, 1, 3]);
        let moved = edit_sequence(
            &added,
            &added,
            Move {
                index: 0,
                id: 7,
                to: 2,
            },
        )
        .unwrap();
        assert_eq!(moved, [9, 1, 7, 3]);
        assert_eq!(
            edit_sequence(&moved, &moved, Delete { index: 0, id: 9 }),
            Ok(vec![1, 7, 3])
        );
        assert_eq!(before, [7, 1, 3]);
    }
    #[test]
    fn rejects_stale_snapshot_indices_ids_and_capacity() {
        let seq = [1, 2];
        let action = Delete { index: 0, id: 1 };
        assert!(edit_sequence(&seq, &[2, 1], action).is_err());
        assert!(edit_sequence(&[1, 1], &[1, 1], action).is_err());
        assert!(edit_sequence(&seq, &seq, Delete { index: 1, id: 1 }).is_err());
        assert!(edit_sequence(&seq, &seq, Insert { index: 2, id: 2 }).is_err());
        let max: Vec<_> = (1..=100).collect();
        assert!(edit_sequence(&max, &max, Insert { index: 0, id: 101 }).is_err());
    }
}
