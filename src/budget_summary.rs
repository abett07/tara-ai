//! Planned vs actual budget totals in integer minor units
//! (SR-137, SR-183, SR-186). One explicit currency; no FX conversion and
//! no financial recommendation. A missing actual stays unknown.

pub const MAX_ITEMS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetItem {
    pub planned_minor: i64,
    pub actual_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetSummary {
    pub currency: String,
    pub planned_total_minor: i64,
    /// Sum of the actuals that were supplied.
    pub actual_known_total_minor: i64,
    pub missing_actual: usize,
    /// `None` while any actual is missing.
    pub actual_total_minor: Option<i64>,
    /// Actual minus planned; `None` while any actual is missing.
    pub variance_minor: Option<i64>,
}

pub fn summarize(currency: &str, items: &[BudgetItem]) -> Result<BudgetSummary, String> {
    let currency = currency.trim();
    if currency.is_empty() || currency.len() > 16 || currency.chars().any(char::is_control) {
        return Err("currency must be a short non-empty label".to_string());
    }
    if items.len() > MAX_ITEMS {
        return Err(format!("{} items, maximum is {MAX_ITEMS}", items.len()));
    }
    let mut planned = 0i64;
    let mut actual_known = 0i64;
    let mut missing_actual = 0usize;
    for item in items {
        if item.planned_minor < 0 || item.actual_minor.is_some_and(|a| a < 0) {
            return Err("amounts must be nonnegative minor units".to_string());
        }
        planned = planned
            .checked_add(item.planned_minor)
            .ok_or("planned total overflowed")?;
        match item.actual_minor {
            Some(actual) => {
                actual_known = actual_known
                    .checked_add(actual)
                    .ok_or("actual total overflowed")?;
            }
            None => missing_actual += 1,
        }
    }
    let actual_total = (missing_actual == 0).then_some(actual_known);
    let variance = match actual_total {
        Some(actual) => Some(actual.checked_sub(planned).ok_or("variance overflowed")?),
        None => None,
    };
    Ok(BudgetSummary {
        currency: currency.to_string(),
        planned_total_minor: planned,
        actual_known_total_minor: actual_known,
        missing_actual,
        actual_total_minor: actual_total,
        variance_minor: variance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(planned: i64, actual: Option<i64>) -> BudgetItem {
        BudgetItem {
            planned_minor: planned,
            actual_minor: actual,
        }
    }

    #[test]
    fn totals_and_variance_when_complete() {
        let s = summarize("INR", &[item(1000, Some(900)), item(500, Some(700))]).unwrap();
        assert_eq!(s.planned_total_minor, 1500);
        assert_eq!(s.actual_total_minor, Some(1600));
        assert_eq!(s.variance_minor, Some(100));
    }

    #[test]
    fn missing_actual_stays_unknown() {
        let s = summarize("USD", &[item(1000, Some(900)), item(500, None)]).unwrap();
        assert_eq!(s.actual_known_total_minor, 900);
        assert_eq!(s.missing_actual, 1);
        assert_eq!((s.actual_total_minor, s.variance_minor), (None, None));
    }

    #[test]
    fn rejects_negative_overflow_and_bad_currency() {
        assert!(summarize("USD", &[item(-1, None)]).is_err());
        assert!(summarize("USD", &[item(0, Some(-1))]).is_err());
        assert!(summarize("USD", &[item(i64::MAX, None), item(1, None)]).is_err());
        assert!(summarize("  ", &[]).is_err());
        assert!(summarize("US\nD", &[]).is_err());
        assert!(summarize("USD", &vec![item(0, None); MAX_ITEMS + 1]).is_err());
    }
}
