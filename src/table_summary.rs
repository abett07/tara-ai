//! Numeric summary for supplied table values (SR-139, SR-140).
//! Missing values stay missing; they are never treated as zero.

pub const MAX_VALUES: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct NumericSummary {
    pub count: usize,
    pub missing: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
}

/// Summarizes at most 200 optional values. Present values must be finite;
/// a sum that overflows to a non-finite value is rejected.
pub fn summarize(values: &[Option<f64>]) -> Result<NumericSummary, String> {
    if values.len() > MAX_VALUES {
        return Err(format!("{} values, maximum is {MAX_VALUES}", values.len()));
    }
    let mut count = 0usize;
    let mut missing = 0usize;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0f64;
    for value in values {
        match value {
            None => missing += 1,
            Some(v) => {
                if !v.is_finite() {
                    return Err("values must be finite, not NaN or infinite".to_string());
                }
                count += 1;
                min = min.min(*v);
                max = max.max(*v);
                sum += v;
                if !sum.is_finite() {
                    return Err("numeric sum overflowed".to_string());
                }
            }
        }
    }
    Ok(NumericSummary {
        count,
        missing,
        min: (count > 0).then_some(min),
        max: (count > 0).then_some(max),
        mean: (count > 0).then_some(sum / count as f64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_are_not_zero() {
        let s = summarize(&[Some(2.0), None, Some(4.0), None]).unwrap();
        assert_eq!((s.count, s.missing), (2, 2));
        assert_eq!((s.min, s.max, s.mean), (Some(2.0), Some(4.0), Some(3.0)));
    }

    #[test]
    fn empty_and_all_missing_have_no_statistics() {
        for input in [&[][..], &[None, None][..]] {
            let s = summarize(input).unwrap();
            assert_eq!((s.min, s.max, s.mean), (None, None, None));
        }
    }

    #[test]
    fn rejects_non_finite_overflow_and_oversized_input() {
        assert!(summarize(&[Some(f64::NAN)]).is_err());
        assert!(summarize(&[Some(f64::INFINITY)]).is_err());
        assert!(summarize(&[Some(1e308), Some(1e308)]).is_err());
        assert!(summarize(&vec![Some(1.0); MAX_VALUES + 1]).is_err());
    }
}
