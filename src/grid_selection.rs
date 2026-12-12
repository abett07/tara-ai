//! Pure inclusive rectangular selection in a bounded zero-based grid.

use std::ops::RangeInclusive;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridSelection {
    pub rows: RangeInclusive<usize>,
    pub columns: RangeInclusive<usize>,
    pub cell_count: usize,
}

/// Endpoint tuples are (row, column). The start and end may be supplied in either order.
pub fn select_rectangle(
    row_count: usize,
    column_count: usize,
    first: (usize, usize),
    last: (usize, usize),
) -> Result<GridSelection, &'static str> {
    if !(1..=200).contains(&row_count) || !(1..=16).contains(&column_count) {
        return Err("invalid grid size");
    }
    if [first, last]
        .into_iter()
        .any(|(r, c)| r >= row_count || c >= column_count)
    {
        return Err("selection outside grid");
    }
    let (r0, r1) = (first.0.min(last.0), first.0.max(last.0));
    let (c0, c1) = (first.1.min(last.1), first.1.max(last.1));
    let cell_count = (r1 - r0 + 1)
        .checked_mul(c1 - c0 + 1)
        .ok_or("selection size overflow")?;
    Ok(GridSelection {
        rows: r0..=r1,
        columns: c0..=c1,
        cell_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_each_axis_and_counts_inclusively() {
        let selection = select_rectangle(20, 12, (9, 2), (1, 5)).unwrap();
        assert_eq!(
            selection,
            GridSelection {
                rows: 1..=9,
                columns: 2..=5,
                cell_count: 36
            }
        );
        assert_eq!(
            select_rectangle(1, 1, (0, 0), (0, 0)).unwrap().cell_count,
            1
        );
        assert_eq!(
            select_rectangle(200, 16, (199, 15), (0, 0))
                .unwrap()
                .cell_count,
            3200
        );
    }

    #[test]
    fn rejects_empty_oversized_and_off_grid_selections() {
        for (r, c) in [(0, 4), (4, 0), (201, 1), (2, 17)] {
            assert!(select_rectangle(r, c, (0, 0), (0, 0)).is_err());
        }
        assert!(select_rectangle(2, 2, (0, 0), (2, 1)).is_err());
        assert!(select_rectangle(2, 2, (0, usize::MAX), (1, 1)).is_err());
    }
}
