//! Validates a fixed dashboard layout without rendering or moving widgets.

use std::collections::BTreeSet;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WidgetRect {
    pub id: i64,
    pub row: usize,
    pub column: usize,
    pub width: usize,
    pub height: usize,
}

/// Coordinates are zero-based. Rectangles may touch but cannot share a cell.
pub fn validate_layout(
    row_count: usize,
    widgets: &[WidgetRect],
) -> Result<Vec<WidgetRect>, &'static str> {
    if !(1..=60).contains(&row_count) || widgets.len() > 24 {
        return Err("invalid grid size or widget count");
    }
    let mut ids = BTreeSet::new();
    let mut occupied = [[false; 12]; 60];
    for rect in widgets {
        if rect.id <= 0 || !ids.insert(rect.id) || rect.width == 0 || rect.height == 0 {
            return Err("invalid widget ID or extent");
        }
        let right = rect
            .column
            .checked_add(rect.width)
            .filter(|&end| end <= 12)
            .ok_or("widget exceeds width")?;
        let bottom = rect
            .row
            .checked_add(rect.height)
            .filter(|&end| end <= row_count)
            .ok_or("widget exceeds height")?;
        for row in &mut occupied[rect.row..bottom] {
            for cell in &mut row[rect.column..right] {
                if std::mem::replace(cell, true) {
                    return Err("widgets overlap");
                }
            }
        }
    }
    let mut ordered = widgets.to_vec();
    ordered.sort_unstable_by_key(|rect| (rect.row, rect.column, rect.id));
    Ok(ordered)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: WidgetRect = WidgetRect {
        id: 1,
        row: 0,
        column: 0,
        width: 6,
        height: 2,
    };

    #[test]
    fn allows_touching_edges_and_sorts_visually() {
        let b = WidgetRect {
            id: 2,
            column: 6,
            ..A
        };
        let c = WidgetRect { id: 3, row: 2, ..A };
        assert_eq!(validate_layout(4, &[c, b, A]), Ok(vec![A, b, c]));
        assert_eq!(validate_layout(60, &[]), Ok(vec![]));
    }

    #[test]
    fn rejects_overlap_duplicates_and_bounds_before_indexing() {
        assert!(
            validate_layout(
                60,
                &[
                    A,
                    WidgetRect {
                        id: 2,
                        column: 5,
                        ..A
                    }
                ]
            )
            .is_err()
        );
        assert!(validate_layout(60, &[A, WidgetRect { column: 6, ..A }]).is_err());
        for rect in [
            WidgetRect { id: 0, ..A },
            WidgetRect { width: 0, ..A },
            WidgetRect {
                column: usize::MAX,
                ..A
            },
            WidgetRect { row: 59, ..A },
            WidgetRect { width: 13, ..A },
        ] {
            assert!(validate_layout(60, &[rect]).is_err(), "{rect:?}");
        }
        assert!(validate_layout(61, &[]).is_err());
        assert!(validate_layout(60, &[A; 25]).is_err());
    }
}
