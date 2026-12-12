//! Compares two exact, equal-shaped text snapshots. No evaluation or write-back.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellChange<'a> {
    pub row: usize,
    pub column: usize,
    pub old: &'a str,
    pub new: &'a str,
}

pub fn recalc_diff<'a>(
    old: &'a [Vec<String>],
    new: &'a [Vec<String>],
) -> Result<Vec<CellChange<'a>>, &'static str> {
    if old.len() != new.len() || old.len() > 200 {
        return Err("grid row count changed or exceeds bounds");
    }
    let width = old.first().map_or(0, Vec::len);
    if width > 16 || (!old.is_empty() && width == 0) {
        return Err("invalid grid width");
    }
    let mut sums = [0; 2];
    let mut changes = Vec::new();
    for (row, (a, b)) in old.iter().zip(new).enumerate() {
        if a.len() != width || b.len() != width {
            return Err("ragged or changed grid shape");
        }
        for (column, (a, b)) in a.iter().zip(b).enumerate() {
            for (i, cell) in [a, b].into_iter().enumerate() {
                if cell.len() > 1024
                    || cell
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
                {
                    return Err("invalid grid cell");
                }
                sums[i] += cell.len();
                if sums[i] > 64 * 1024 {
                    return Err("grid exceeds 64 KiB");
                }
            }
            if a != b {
                changes.push(CellChange {
                    row,
                    column,
                    old: a,
                    new: b,
                });
            }
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).into()).collect()
    }
    #[test]
    fn preserves_exact_values_and_row_major_order() {
        let old = [row(&["é", ""]), row(&["0", "same"])];
        let new = [row(&["é", "0"]), row(&["", "same"])];
        assert_eq!(
            recalc_diff(&old, &new),
            Ok(vec![
                CellChange {
                    row: 0,
                    column: 0,
                    old: "é",
                    new: "é"
                },
                CellChange {
                    row: 0,
                    column: 1,
                    old: "",
                    new: "0"
                },
                CellChange {
                    row: 1,
                    column: 0,
                    old: "0",
                    new: ""
                }
            ])
        );
        assert_eq!(recalc_diff(&new, &new), Ok(vec![]));
    }
    #[test]
    fn rejects_bad_shape_and_limits_even_for_equal_snapshots() {
        let bad = [row(&["x"]), vec![]];
        assert!(recalc_diff(&bad, &bad).is_err());
        assert!(recalc_diff(&[], &[row(&["x"])]).is_err());
        let large = vec![row(&[&"x".repeat(1024)]); 65];
        assert!(recalc_diff(&large, &large).is_err());
        let bad = [row(&["\0"])];
        assert!(recalc_diff(&bad, &bad).is_err());
    }
}
