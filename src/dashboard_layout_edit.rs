//! Preview one move/resize against the current widget rectangle. Persist only
//! after the app revalidates the reviewed layout in its authoritative transaction.

use crate::dashboard_grid_layout::{WidgetRect, validate_layout};

/// Review a complete arrangement at once, including swaps that cannot be made
/// through an overlapping intermediate single-card edit. Inventory is exact:
/// omission is never interpreted as hiding or deleting a widget.
pub fn replace_layout(
    row_count: usize,
    layout: &[WidgetRect],
    replacement: &[WidgetRect],
) -> Result<Vec<WidgetRect>, &'static str> {
    let current = validate_layout(row_count, layout)?;
    let next = validate_layout(row_count, replacement)?;
    let ids = |rects: &[WidgetRect]| {
        let mut ids = rects.iter().map(|r| r.id).collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    };
    if ids(&current) != ids(&next) {
        return Err("arrangement must include every current widget exactly once");
    }
    Ok(next)
}

pub fn edit_layout(
    row_count: usize,
    layout: &[WidgetRect],
    expected: WidgetRect,
    replacement: WidgetRect,
) -> Result<Vec<WidgetRect>, &'static str> {
    if expected.id != replacement.id {
        return Err("layout edit cannot change widget identity");
    }
    let mut next = validate_layout(row_count, layout)?;
    let current = next
        .iter_mut()
        .find(|rect| rect.id == expected.id)
        .ok_or("widget not present")?;
    if *current != expected {
        return Err("widget rectangle changed since review");
    }
    *current = replacement;
    validate_layout(row_count, &next)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: WidgetRect = WidgetRect {
        id: 1,
        row: 0,
        column: 0,
        width: 2,
        height: 2,
    };
    const B: WidgetRect = WidgetRect {
        id: 2,
        column: 2,
        ..A
    };

    #[test]
    fn complete_arrangement_swaps_without_intermediate_overlap() {
        let swapped = [WidgetRect { id: B.id, ..A }, WidgetRect { id: A.id, ..B }];
        assert!(edit_layout(5, &[A, B], A, swapped[1]).is_err());
        assert_eq!(replace_layout(5, &[A, B], &swapped), Ok(swapped.to_vec()));
        for bad in [vec![A], vec![A, A], vec![A, WidgetRect { id: 3, ..B }]] {
            assert!(replace_layout(5, &[A, B], &bad).is_err());
        }
    }

    #[test]
    fn moves_resizes_and_returns_sorted_copy() {
        let before = [B, A];
        let moved = WidgetRect {
            row: 2,
            width: 4,
            ..A
        };
        assert_eq!(edit_layout(5, &before, A, moved), Ok(vec![B, moved]));
        assert_eq!(before, [B, A]);
    }

    #[test]
    fn rejects_stale_identity_overlap_and_out_of_bounds() {
        let before = [A, B];
        assert!(edit_layout(5, &before, WidgetRect { row: 1, ..A }, A).is_err());
        assert!(edit_layout(5, &before, A, WidgetRect { id: 3, ..A }).is_err());
        assert!(edit_layout(5, &before, A, WidgetRect { column: 1, ..A }).is_err());
        assert!(
            edit_layout(
                5,
                &before,
                A,
                WidgetRect {
                    row: usize::MAX,
                    ..A
                }
            )
            .is_err()
        );
        assert!(edit_layout(5, &[A, A], A, A).is_err());
    }
}
