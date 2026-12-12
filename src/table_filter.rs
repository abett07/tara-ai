//! Case-insensitive filtering by one explicitly selected text column.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMode {
    Exact,
    Contains,
}

/// Returns zero-based indices in source order. An empty query matches all rows.
/// Comparison uses Unicode lowercase without trimming or normalization.
pub fn matching_row_indices(
    rows: &[Vec<String>],
    column: usize,
    query: &str,
    mode: FilterMode,
) -> Result<Vec<usize>, &'static str> {
    let width = rows.first().map_or(16, Vec::len);
    if rows.len() > 200 || width > 16 || column >= width || query.len() > 1024 {
        return Err("table, column or query outside bounds");
    }
    let mut total = 0;
    let query = query.to_lowercase();
    let mut matched = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.len() != width {
            return Err("ragged table");
        }
        for cell in row {
            if cell.len() > 1024 {
                return Err("cell exceeds 1024 bytes");
            }
            total += cell.len();
            if total > 64 * 1024 {
                return Err("table exceeds 64 KiB");
            }
        }
        let cell = row[column].to_lowercase();
        if query.is_empty()
            || match mode {
                FilterMode::Exact => cell == query,
                FilterMode::Contains => cell.contains(&query),
            }
        {
            matched.push(index);
        }
    }
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use super::{FilterMode::*, *};
    fn data(values: &[&str]) -> Vec<Vec<String>> {
        values
            .iter()
            .map(|s| vec![String::new(), s.to_string()])
            .collect()
    }

    #[test]
    fn exact_and_contains_are_case_insensitive_and_column_specific() {
        let rows = data(&["ÉTÉ", "Bel été", "ÉTÉ ", ""]);
        assert_eq!(matching_row_indices(&rows, 1, "été", Exact), Ok(vec![0]));
        assert_eq!(
            matching_row_indices(&rows, 1, "Été", Contains),
            Ok(vec![0, 1, 2])
        );
        assert_eq!(matching_row_indices(&rows, 0, "été", Contains), Ok(vec![]));
        assert_eq!(
            matching_row_indices(&rows, 1, "", Exact),
            Ok(vec![0, 1, 2, 3])
        );
    }

    #[test]
    fn empty_query_still_validates_shape_and_bounds() {
        assert!(matching_row_indices(&data(&["x"; 201]), 0, "", Exact).is_err());
        assert!(matching_row_indices(&data(&["x"]), 2, "", Exact).is_err());
        assert!(matching_row_indices(&data(&[&"é".repeat(513)]), 0, "", Exact).is_err());
        let mut rows = data(&["x", "y"]);
        rows[1].pop();
        assert!(matching_row_indices(&rows, 0, "", Exact).is_err());
    }
}
