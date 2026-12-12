//! Bounded copy-on-write row edits for an inert text table.

pub fn append_row(
    rows: &[Vec<String>],
    width: usize,
    new_row: &[String],
) -> Result<Vec<Vec<String>>, &'static str> {
    if rows.len() >= 200 || new_row.len() != width {
        return Err("invalid row count or width");
    }
    let total = validate_rows(rows, width)?;
    let mut bytes = total;
    for cell in new_row {
        if cell.len() > 1024
            || cell
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
            || is_formula_like(cell)
        {
            return Err("invalid appended cell");
        }
        bytes += cell.len();
        if bytes > 64 * 1024 {
            return Err("appended table exceeds 64 KiB");
        }
    }
    let mut edited = rows.to_vec();
    edited.push(new_row.to_vec());
    Ok(edited)
}

pub fn remove_row(
    rows: &[Vec<String>],
    width: usize,
    index: usize,
    expected: &[String],
) -> Result<Vec<Vec<String>>, &'static str> {
    validate_rows(rows, width)?;
    if rows.get(index).map(Vec::as_slice) != Some(expected) {
        return Err("stale row or invalid index");
    }
    let mut edited = rows.to_vec();
    edited.remove(index);
    Ok(edited)
}

fn validate_rows(rows: &[Vec<String>], width: usize) -> Result<usize, &'static str> {
    if rows.len() > 200 || !(1..=16).contains(&width) {
        return Err("table exceeds row or column limit");
    }
    let mut total = 0;
    for row in rows {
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
    }
    Ok(total)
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
    fn appends_and_removes_without_touching_source_or_filling_gaps() {
        let row = vec!["a".to_string(), String::new()];
        let one = append_row(&[], 2, &row).unwrap();
        assert_eq!(one, [row.clone()]);
        let two = append_row(&one, 2, &["b".into(), "-5".into()]).unwrap();
        assert_eq!(
            remove_row(&two, 2, 1, &["b".into(), "-5".into()]).unwrap(),
            one
        );
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn rejects_invalid_shape_stale_rows_and_unsafe_new_values() {
        let rows = [vec!["a".into()]];
        assert!(remove_row(&rows, 1, 0, &["b".into()]).is_err());
        assert!(remove_row(&rows, 1, 1, &rows[0]).is_err());
        assert!(append_row(&rows, 1, &[]).is_err());
        assert!(append_row(&[rows[0].clone(), vec![]], 1, &rows[0]).is_err());
        for cell in [" \t@x", "foo\0", &"é".repeat(513)] {
            assert!(append_row(&rows, 1, &[cell.into()]).is_err());
        }
    }

    #[test]
    fn enforces_raw_and_result_bounds() {
        assert!(append_row(&[], 17, &vec!["".into(); 17]).is_err());
        let full = vec![vec!["a".into()]; 200];
        assert!(append_row(&full, 1, &["a".into()]).is_err());
        let bytes = vec![vec!["x".repeat(1024)]; 64];
        assert!(append_row(&bytes, 1, &["a".into()]).is_err());
    }
}
