//! Descriptive arithmetic over a selected rectangle of text cells.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RangeSummary {
    pub count: usize,
    pub missing: usize,
    pub numeric: usize,
    pub text: usize,
    pub sum: Option<f64>,
    pub mean: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Blank cells are missing. Ordinary nonnumeric text is counted separately.
/// NaN/infinity (including parsed overflow) and a nonfinite running sum are errors.
pub fn summarize_range(rows: &[Vec<String>]) -> Result<RangeSummary, &'static str> {
    let width = rows.first().map_or(0, Vec::len);
    if rows.len() > 200 || width > 16 || (!rows.is_empty() && width == 0) {
        return Err("invalid range size");
    }
    let mut summary = RangeSummary::default();
    let mut bytes = 0usize;
    for row in rows {
        if row.len() != width {
            return Err("ragged range");
        }
        for cell in row {
            if cell.len() > 1024
                || cell
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
            {
                return Err("invalid or oversized cell");
            }
            bytes += cell.len();
            if bytes > 64 * 1024 {
                return Err("range exceeds 64 KiB");
            }
            summary.count += 1;
            let value = cell.trim();
            if value.is_empty() {
                summary.missing += 1;
                continue;
            }
            let Ok(value) = value.parse::<f64>() else {
                summary.text += 1;
                continue;
            };
            let sum = summary.sum.unwrap_or(0.0) + value;
            if !value.is_finite() || !sum.is_finite() {
                return Err("nonfinite number or sum overflow");
            }
            summary.numeric += 1;
            summary.sum = Some(sum);
            summary.min = Some(summary.min.map_or(value, |old| old.min(value)));
            summary.max = Some(summary.max.map_or(value, |old| old.max(value)));
        }
    }
    summary.mean = summary.sum.map(|sum| sum / summary.numeric as f64);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|s| (*s).into()).collect()
    }

    #[test]
    fn separates_missing_text_zero_and_numbers() {
        let s = summarize_range(&[row(&[" ", " 3", "é", "-1", "0", "=2+2"])]).unwrap();
        assert_eq!((s.count, s.missing, s.numeric, s.text), (6, 1, 3, 2));
        assert_eq!(
            (s.sum, s.mean, s.min, s.max),
            (Some(2.0), Some(2.0 / 3.0), Some(-1.0), Some(3.0))
        );
        assert_eq!(summarize_range(&[row(&["", "text"])]).unwrap().sum, None);
        assert_eq!(summarize_range(&[]), Ok(RangeSummary::default()));
    }

    #[test]
    fn rejects_nonfinite_sum_overflow_and_invalid_ranges() {
        for v in ["NaN", "inf", "1e999", "\0"] {
            assert!(summarize_range(&[row(&[v])]).is_err());
        }
        assert!(summarize_range(&[row(&["1e308", "1e308"])]).is_err());
        assert!(summarize_range(&[row(&["1"]), vec![]]).is_err());
        assert!(summarize_range(&[row(&["x"; 17])]).is_err());
        assert!(summarize_range(&vec![row(&[&"é".repeat(512)]); 65]).is_err());
    }
}
