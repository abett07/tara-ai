//! Preview one move/resize against the current widget rectangle. Persist only
//! after the app revalidates the reviewed layout in its authoritative transaction.

use crate::dashboard_grid_layout::{WidgetRect, validate_layout};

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
