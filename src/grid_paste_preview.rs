//! Parses plain TSV for a destination rectangle without writing any cells.

/// Destination dimensions are the available rows and columns from the paste
/// anchor. Empty input previews a single blank cell. A final LF is not a new row.
pub fn preview_paste(
    input: &str,
    destination_rows: usize,
    destination_columns: usize,
) -> Result<Vec<Vec<String>>, &'static str> {
    if input.len() > 64 * 1024
        || !(1..=200).contains(&destination_rows)
        || !(1..=16).contains(&destination_columns)
    {
        return Err("paste or destination outside bounds");
    }
    if input.is_empty() {
        return Ok(vec![vec![String::new()]]);
    }

    let mut rows = Vec::new();
    let mut width = None;
    for raw in input.split_inclusive('\n') {
        if rows.len() == destination_rows {
            return Err("paste is too tall");
        }
        let line = match raw.strip_suffix('\n') {
            Some(line) => line.strip_suffix('\r').unwrap_or(line),
            None => raw,
        };
        let mut row = Vec::new();
        for field in line.split('\t') {
            if row.len() == destination_columns {
                return Err("paste is too wide");
            }
            if field.len() > 1024 || field.chars().any(char::is_control) || formula_like(field) {
                return Err("invalid, oversized or formula-like paste field");
            }
            row.push(field.to_owned());
        }
        if width.is_some_and(|expected| row.len() != expected) {
            return Err("ragged paste");
        }
        width = Some(row.len());
        rows.push(row);
    }
    Ok(rows)
}

fn formula_like(field: &str) -> bool {
    let text = field.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    text.starts_with(['=', '@', '＝', '＋', '－', '＠'])
        || (text.starts_with(['+', '-'])
            && !text.trim_end().parse::<f64>().is_ok_and(f64::is_finite))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_empty_cells_and_both_newline_formats() {
        let rows = preview_paste("a\t\r\n\t-5\ncafé\t  \n", 3, 2).unwrap();
        assert_eq!(rows, [vec!["a", ""], vec!["", "-5"], vec!["café", "  "]]);
        assert_eq!(preview_paste("", 1, 1).unwrap(), [vec![""]]);
        assert_eq!(preview_paste("a\n\n", 2, 1).unwrap(), [vec!["a"], vec![""]]);
    }

    #[test]
    fn rejects_invalid_shapes_and_destinations() {
        for (input, rows, cols) in [
            ("a\tb\nc", 2, 2),
            ("a\tb", 1, 1),
            ("a\nb", 1, 1),
            ("x", 0, 1),
            ("x", 201, 16),
            ("x", 1, 17),
            ("a\rb", 2, 1),
            ("x\r", 1, 1),
        ] {
            assert!(preview_paste(input, rows, cols).is_err(), "{input:?}");
        }
    }

    #[test]
    fn rejects_controls_formulas_and_limits_before_copying() {
        for cell in ["a\0b", " =2+2", "\u{feff}＠x", " +1-1", &"é".repeat(513)] {
            assert!(preview_paste(cell, 1, 1).is_err());
        }
        assert!(preview_paste(&"a".repeat(64 * 1024 + 1), 200, 16).is_err());
    }
}
