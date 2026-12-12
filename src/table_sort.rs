//! Stable row ordering. Source values are neither rewritten nor guessed.

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    Lexicographic,
    Numeric,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Ascending,
    Descending,
}

/// Returns zero-based source indices, leaving the source untouched.
/// Whitespace-only numeric cells sort last in both directions.
pub fn sorted_row_indices(
    rows: &[Vec<String>],
    column: usize,
    mode: SortMode,
    direction: Direction,
) -> Result<Vec<usize>, &'static str> {
    let width = rows.first().map_or(16, Vec::len);
    if rows.len() > 200 || width > 16 || column >= width {
        return Err("invalid table size or column");
    }
    let mut keys = Vec::with_capacity(rows.len());
    let mut total: usize = 0;
    for row in rows {
        if row.len() != width {
            return Err("ragged table");
        }
        for cell in row {
            total += cell.len().min(1025);
            if cell.len() > 1024 || total > 64 * 1024 {
                return Err("table text exceeds bounds");
            }
        }
        let numeric = row[column].trim();
        keys.push(if mode == SortMode::Numeric && !numeric.is_empty() {
            Some(
                numeric
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or("not a finite number")?,
            )
        } else {
            None
        });
    }

    let orient = |order: Ordering| {
        if direction == Direction::Ascending {
            order
        } else {
            order.reverse()
        }
    };
    let mut order: Vec<_> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| match mode {
        SortMode::Lexicographic => orient(rows[a][column].cmp(&rows[b][column])),
        SortMode::Numeric => match (keys[a], keys[b]) {
            (Some(x), Some(y)) => orient(x.partial_cmp(&y).expect("finite keys")),
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (None, None) => Ordering::Equal,
        },
    });
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::{Direction::*, SortMode::*, *};
    fn data(values: &[&str]) -> Vec<Vec<String>> {
        values.iter().map(|s| vec![s.to_string()]).collect()
    }

    #[test]
    fn stable_numeric_order_keeps_missing_last() {
        let rows = data(&["", "10", " 2", "2.0", " ", "-5"]);
        assert_eq!(
            sorted_row_indices(&rows, 0, Numeric, Ascending),
            Ok(vec![5, 2, 3, 1, 0, 4])
        );
        assert_eq!(
            sorted_row_indices(&rows, 0, Numeric, Descending),
            Ok(vec![1, 2, 3, 5, 0, 4])
        );
        assert_eq!(rows[2][0], " 2");
    }

    #[test]
    fn lexicographic_order_does_not_infer_numbers() {
        let rows = data(&["2", "10", ""]);
        assert_eq!(
            sorted_row_indices(&rows, 0, Lexicographic, Ascending),
            Ok(vec![2, 1, 0])
        );
    }

    #[test]
    fn rejects_bad_shape_column_values_and_limits() {
        for v in ["NaN", "1e999", "two"] {
            assert!(sorted_row_indices(&data(&[v]), 0, Numeric, Ascending).is_err());
        }
        assert!(sorted_row_indices(&[vec!["a".into()], vec![]], 0, Numeric, Ascending).is_err());
        assert!(sorted_row_indices(&data(&["1"]), 1, Numeric, Ascending).is_err());
        assert!(sorted_row_indices(&data(&["1"; 201]), 0, Numeric, Ascending).is_err());
        assert!(
            sorted_row_indices(&data(&[&"x".repeat(1025)]), 0, Lexicographic, Ascending).is_err()
        );
    }
}
