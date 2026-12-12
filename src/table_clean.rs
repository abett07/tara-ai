//! Conservative table cleaning (SR-139): trim cells and drop empty rows.
//! Nothing is guessed, filled, or inferred.

pub const MAX_ROWS: usize = 200;
pub const MAX_COLUMNS: usize = 16;
pub const MAX_CELL_BYTES: usize = 1024;
pub const MAX_TOTAL_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanResult {
    pub rows: Vec<Vec<String>>,
    pub changed_cells: usize,
    pub removed_rows: usize,
}

/// Trims every cell and removes rows that are completely empty afterwards.
/// Input is bounded to 200x16, 1024 bytes per cell, 64 KiB total, and all
/// rows must have the same width.
pub fn clean_table(rows: Vec<Vec<String>>) -> Result<CleanResult, String> {
    if rows.len() > MAX_ROWS {
        return Err(format!("{} rows, maximum is {MAX_ROWS}", rows.len()));
    }
    let width = rows.first().map_or(0, Vec::len);
    if width > MAX_COLUMNS {
        return Err(format!("{width} columns, maximum is {MAX_COLUMNS}"));
    }
    let mut total_bytes = 0usize;
    let mut changed_cells = 0usize;
    let mut removed_rows = 0usize;
    let mut cleaned = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        if row.len() != width {
            return Err(format!(
                "row {} has {} cells, expected {width}",
                index + 1,
                row.len()
            ));
        }
        let mut out = Vec::with_capacity(width);
        for cell in row {
            if cell.len() > MAX_CELL_BYTES {
                return Err(format!(
                    "cell is {} bytes, maximum is {MAX_CELL_BYTES}",
                    cell.len()
                ));
            }
            total_bytes += cell.len();
            let trimmed = cell.trim();
            if trimmed != cell {
                changed_cells += 1;
            }
            out.push(trimmed.to_string());
        }
        if out.iter().all(String::is_empty) {
            removed_rows += 1;
        } else {
            cleaned.push(out);
        }
    }
    if total_bytes > MAX_TOTAL_BYTES {
        return Err(format!(
            "table text is {total_bytes} bytes, maximum is {MAX_TOTAL_BYTES}"
        ));
    }
    Ok(CleanResult {
        rows: cleaned,
        changed_cells,
        removed_rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(input: &[&[&str]]) -> Vec<Vec<String>> {
        input
            .iter()
            .map(|r| r.iter().map(|s| s.to_string()).collect())
            .collect()
    }

    #[test]
    fn trims_cells_and_removes_empty_rows_with_counts() {
        let result = clean_table(rows(&[&["  a ", "b"], &["", "   "], &["c", " d"]])).unwrap();
        assert_eq!(result.rows, rows(&[&["a", "b"], &["c", "d"]]));
        assert_eq!((result.changed_cells, result.removed_rows), (3, 1));
    }

    #[test]
    fn empty_input_is_empty_output() {
        let result = clean_table(Vec::new()).unwrap();
        assert!(result.rows.is_empty());
        assert_eq!((result.changed_cells, result.removed_rows), (0, 0));
    }

    #[test]
    fn rejects_ragged_and_oversized_input() {
        assert!(clean_table(rows(&[&["a", "b"], &["only"]])).is_err());
        assert!(clean_table(vec![vec!["x".to_string(); MAX_COLUMNS + 1]]).is_err());
        assert!(clean_table(vec![vec!["x".to_string()]; MAX_ROWS + 1]).is_err());
        assert!(clean_table(vec![vec!["x".repeat(MAX_CELL_BYTES + 1)]]).is_err());
        let big = vec![vec!["x".repeat(MAX_CELL_BYTES); MAX_COLUMNS]; 5];
        assert!(clean_table(big).is_err());
    }
}
