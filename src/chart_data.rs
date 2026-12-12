//! Bounded chart series validation (SR-140, SR-181).
//! Missing values stay missing; no fake zeros and no analytics claims.

use std::collections::HashSet;

pub const MAX_POINTS: usize = 50;
pub const MAX_LABEL_BYTES: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    pub label: String,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartSummary {
    pub count: usize,
    pub present: usize,
    pub missing: usize,
    /// Range of present values; `None` when every value is missing.
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Validates at most 50 points with unique non-empty labels and finite
/// present values, and reports the present-value range.
pub fn validate_series(points: &[ChartPoint]) -> Result<ChartSummary, String> {
    if points.len() > MAX_POINTS {
        return Err(format!("{} points, maximum is {MAX_POINTS}", points.len()));
    }
    let mut labels = HashSet::new();
    let mut present = 0usize;
    let mut missing = 0usize;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for point in points {
        let label = point.label.trim();
        if label.is_empty() || label.len() > MAX_LABEL_BYTES || label.chars().any(char::is_control)
        {
            return Err("labels must be short non-empty text".to_string());
        }
        if !labels.insert(label.to_string()) {
            return Err(format!("duplicate label {label:?}"));
        }
        match point.value {
            None => missing += 1,
            Some(value) => {
                if !value.is_finite() {
                    return Err("values must be finite, not NaN or infinite".to_string());
                }
                present += 1;
                min = min.min(value);
                max = max.max(value);
            }
        }
    }
    Ok(ChartSummary {
        count: points.len(),
        present,
        missing,
        min: (present > 0).then_some(min),
        max: (present > 0).then_some(max),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(label: &str, value: Option<f64>) -> ChartPoint {
        ChartPoint {
            label: label.to_string(),
            value,
        }
    }

    #[test]
    fn range_covers_present_values_only() {
        let s = validate_series(&[
            point("Mon", Some(3.0)),
            point("Tue", None),
            point("Wed", Some(-1.5)),
        ])
        .unwrap();
        assert_eq!((s.count, s.present, s.missing), (3, 2, 1));
        assert_eq!((s.min, s.max), (Some(-1.5), Some(3.0)));
    }

    #[test]
    fn all_missing_has_no_range() {
        let s = validate_series(&[point("a", None)]).unwrap();
        assert_eq!((s.min, s.max), (None, None));
    }

    #[test]
    fn rejects_duplicates_bad_labels_and_non_finite() {
        assert!(validate_series(&[point("a", Some(1.0)), point(" a ", Some(2.0))]).is_err());
        assert!(validate_series(&[point("", Some(1.0))]).is_err());
        assert!(validate_series(&[point(&"x".repeat(65), Some(1.0))]).is_err());
        assert!(validate_series(&[point("a", Some(f64::NAN))]).is_err());
        let many: Vec<ChartPoint> = (0..=MAX_POINTS)
            .map(|i| point(&format!("p{i}"), Some(1.0)))
            .collect();
        assert!(validate_series(&many).is_err());
    }
}
