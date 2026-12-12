//! Explicit column projection without mutating or inferring source data.

#[derive(Debug, PartialEq, Eq)]
pub struct TableProjection {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn project_columns(
    headers: &[String],
    rows: &[Vec<String>],
    columns: &[usize],
) -> Result<TableProjection, &'static str> {
    if rows.len() > 200
        || !(1..=16).contains(&headers.len())
        || columns.is_empty()
        || columns.len() > headers.len()
    {
        return Err("invalid table or selection size");
    }
    let mut chosen = [false; 16];
    for &column in columns {
        if column >= headers.len() || chosen[column] {
            return Err("invalid or duplicate projected column");
        }
        chosen[column] = true;
    }

    let mut total = 0usize;
    for row in rows {
        if row.len() != headers.len() {
            return Err("ragged table");
        }
    }
    for cell in headers.iter().chain(rows.iter().flatten()) {
        if cell.len() > 1024 {
            return Err("cell exceeds 1024 bytes");
        }
        total += cell.len();
        if total > 64 * 1024 {
            return Err("table exceeds 64 KiB");
        }
    }

    let project = |row: &[String]| columns.iter().map(|&c| row[c].clone()).collect();
    Ok(TableProjection {
        headers: project(headers),
        rows: rows.iter().map(|row| project(row)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_requested_order_and_empty_values() {
        let headers = ["a".into(), "b".into(), "c".into()];
        let rows = [vec!["α".into(), "x".into(), "".into()]];
        let p = project_columns(&headers, &rows, &[2, 0]).unwrap();
        assert_eq!(p.headers, ["c", "a"]);
        assert_eq!(p.rows, [vec!["", "α"]]);
        assert_eq!(rows[0][1], "x");
    }

    #[test]
    fn checks_selections_and_even_unselected_data() {
        let headers = ["a".into(), "b".into()];
        for columns in [&[][..], &[0, 0][..], &[2][..]] {
            assert!(project_columns(&headers, &[], columns).is_err());
        }
        assert!(project_columns(&headers, &[vec!["a".into()]], &[0]).is_err());
        assert!(project_columns(&headers, &[vec!["a".into(), "x".repeat(1025)]], &[0]).is_err());
        assert!(project_columns(&headers, &vec![vec!["x".repeat(512); 2]; 65], &[0]).is_err());
    }
}
