//! Bounded copy-on-write editing of a cell in an inert text table.

pub fn edit_cell(
    rows: &[Vec<String>],
    row: usize,
    column: usize,
    expected: &str,
    replacement: &str,
) -> Result<Vec<Vec<String>>, &'static str> {
    let width = rows.first().map_or(0, Vec::len);
    if rows.len() > 200 || width > 16 || row >= rows.len() || column >= width {
        return Err("invalid table size or cell index");
    }
    if replacement.len() > 1024
        || replacement
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
        || is_formula_like(replacement)
    {
        return Err("invalid replacement text");
    }

    let mut total = 0usize;
    for cells in rows {
        if cells.len() != width {
            return Err("ragged table");
        }
        for cell in cells {
            if cell.len() > 1024 {
                return Err("cell exceeds 1024 bytes");
            }
            total += cell.len();
            if total > 64 * 1024 {
                return Err("source table exceeds 64 KiB");
            }
        }
    }
    let old = &rows[row][column];
    if old != expected {
        return Err("stale cell value");
    }
    if total - old.len() + replacement.len() > 64 * 1024 {
        return Err("edited table exceeds 64 KiB");
    }
    let mut edited = rows.to_vec();
    replacement.clone_into(&mut edited[row][column]);
    Ok(edited)
}

fn is_formula_like(text: &str) -> bool {
    let text =
        text.trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}');
    text.starts_with(['=', '@', '＝', '＋', '－', '＠'])
        || (text.starts_with(['+', '-'])
            && !text.trim_end().parse::<f64>().is_ok_and(f64::is_finite))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_exact_cell_changes_and_source_is_unchanged() {
        let rows = [vec!["é".into(), "".into()], vec!["x".into(), "y".into()]];
        let edited = edit_cell(&rows, 0, 0, "é", "éé").unwrap();
        assert_eq!(edited, [vec!["éé", ""], vec!["x", "y"]]);
        assert_eq!(rows[0][0], "é");
        assert!(edit_cell(&rows, 0, 0, "é", "").unwrap()[0][0].is_empty());
    }

    #[test]
    fn rejects_stale_ragged_out_of_bounds_and_formula_inputs() {
        let rows = [vec!["a".into()]];
        assert!(edit_cell(&rows, 0, 0, "A", "b").is_err());
        assert!(edit_cell(&rows, 1, 0, "a", "b").is_err());
        assert!(edit_cell(&[rows[0].clone(), vec![]], 0, 0, "a", "b").is_err());
        for text in [" =1+2", "\t＠x", "bad\0", &"é".repeat(513)] {
            assert!(edit_cell(&rows, 0, 0, "a", text).is_err());
        }
        assert_eq!(edit_cell(&rows, 0, 0, "a", "-5").unwrap()[0][0], "-5");
    }

    #[test]
    fn enforces_result_budget() {
        let mut rows = vec![vec!["a".repeat(1024)]; 64];
        rows[0][0].clear();
        rows.push(vec!["b".repeat(1024)]);
        assert!(edit_cell(&rows, 0, 0, "", "1").is_err());
    }
}
