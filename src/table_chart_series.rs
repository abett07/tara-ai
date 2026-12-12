//! Converts explicit table columns to inert chart points, preserving numeric gaps.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeriesPoint<'a> {
    pub label: &'a str,
    pub value: Option<f64>,
}

pub fn to_series(
    rows: &[Vec<String>],
    label_column: usize,
    value_column: usize,
) -> Result<Vec<SeriesPoint<'_>>, &'static str> {
    let width = rows.first().map_or(16, Vec::len);
    if rows.len() > 50 || width > 16 || label_column >= width || value_column >= width {
        return Err("invalid series size or column");
    }
    let mut seen = BTreeSet::new();
    let mut total = 0;
    let mut points = Vec::with_capacity(rows.len());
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
        let raw = &row[label_column];
        let label = raw.trim();
        if raw.len() > 64
            || raw.chars().any(char::is_control)
            || label.is_empty()
            || !seen.insert(label)
        {
            return Err("label must be bounded, printable and unique");
        }
        let numeric = row[value_column].trim();
        let value = if numeric.is_empty() {
            None
        } else {
            Some(
                numeric
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or("invalid numeric value")?,
            )
        };
        points.push(SeriesPoint { label, value });
    }
    Ok(points)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows(data: &[(&str, &str)]) -> Vec<Vec<String>> {
        data.iter()
            .map(|(a, b)| vec![(*a).into(), (*b).into()])
            .collect()
    }

    #[test]
    fn distinguishes_missing_zero_and_signed_values_in_order() {
        let data = rows(&[(" Été ", " "), ("z", "0"), ("x", "-2.5")]);
        let result = to_series(&data, 0, 1).unwrap();
        assert_eq!(
            result
                .iter()
                .map(|p| (p.label, p.value))
                .collect::<Vec<_>>(),
            [("Été", None), ("z", Some(0.0)), ("x", Some(-2.5))]
        );
    }

    #[test]
    fn rejects_ambiguous_labels_nonfinite_values_and_bad_shape() {
        for bad in [
            rows(&[("", "2")]),
            rows(&[("a", "2"), (" a ", "3")]),
            rows(&[("x", "NaN")]),
            rows(&[("x", "1e999")]),
            rows(&[("x", "bad")]),
            rows(&[("\t a", "1")]),
            rows(&[("a", "1"); 51]),
        ] {
            assert!(to_series(&bad, 0, 1).is_err());
        }
        assert!(to_series(&[vec!["x".into()], vec![]], 0, 0).is_err());
        assert!(to_series(&rows(&[("x", "1")]), 0, 2).is_err());
    }
}
