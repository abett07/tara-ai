//! Compares explicit, single-currency amounts in integer cents. No FX.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetCategory<'a> {
    pub name: &'a str,
    pub planned_cents: i64,
    pub actual_cents: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CategoryVariance<'a> {
    pub category: BudgetCategory<'a>,
    pub variance_cents: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BudgetVariance<'a> {
    pub currency: &'a str,
    pub categories: Vec<CategoryVariance<'a>>,
    pub planned_total_cents: i64,
    pub known_actual_cents: i64,
    pub actual_total_cents: Option<i64>,
    pub variance_cents: Option<i64>,
    pub missing_actuals: usize,
}

/// Validates uppercase three-letter currency syntax, not an ISO registry.
/// Category identity is exact after trimming. Missing actuals suppress total variance.
pub fn compare_budget<'a>(
    currency: &'a str,
    categories: &[BudgetCategory<'a>],
) -> Result<BudgetVariance<'a>, &'static str> {
    if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
        return Err("expected an explicit three-letter uppercase currency code");
    }
    if categories.len() > 100 {
        return Err("more than 100 categories");
    }
    let mut seen = BTreeSet::new();
    let mut result = BudgetVariance {
        currency,
        categories: Vec::with_capacity(categories.len()),
        planned_total_cents: 0,
        known_actual_cents: 0,
        actual_total_cents: None,
        variance_cents: None,
        missing_actuals: 0,
    };
    for &category in categories {
        let name = category.name.trim();
        if category.name.len() > 64
            || category.name.chars().any(char::is_control)
            || name.is_empty()
            || !seen.insert(name)
        {
            return Err("category must be bounded, printable and unique");
        }
        if category.planned_cents < 0 || category.actual_cents.is_some_and(|a| a < 0) {
            return Err("amounts must be nonnegative");
        }
        result.planned_total_cents = result
            .planned_total_cents
            .checked_add(category.planned_cents)
            .ok_or("planned total overflow")?;
        let variance_cents = if let Some(actual) = category.actual_cents {
            result.known_actual_cents = result
                .known_actual_cents
                .checked_add(actual)
                .ok_or("actual total overflow")?;
            Some(
                actual
                    .checked_sub(category.planned_cents)
                    .ok_or("variance overflow")?,
            )
        } else {
            result.missing_actuals += 1;
            None
        };
        result.categories.push(CategoryVariance {
            category: BudgetCategory { name, ..category },
            variance_cents,
        });
    }
    if result.missing_actuals == 0 {
        result.actual_total_cents = Some(result.known_actual_cents);
        result.variance_cents = Some(
            result
                .known_actual_cents
                .checked_sub(result.planned_total_cents)
                .ok_or("total variance overflow")?,
        );
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(name: &str, planned_cents: i64, actual_cents: Option<i64>) -> BudgetCategory<'_> {
        BudgetCategory {
            name,
            planned_cents,
            actual_cents,
        }
    }

    #[test]
    fn preserves_unknown_actual_and_signed_variance() {
        let a = item(" Food ", 1000, Some(700));
        let b = item("Rent", 2000, None);
        let s = compare_budget("USD", &[a, b]).unwrap();
        assert_eq!(
            (
                s.planned_total_cents,
                s.known_actual_cents,
                s.actual_total_cents,
                s.variance_cents,
                s.missing_actuals
            ),
            (3000, 700, None, None, 1)
        );
        assert_eq!(s.categories[0].category.name, "Food");
        assert_eq!(s.categories[0].variance_cents, Some(-300));
        assert_eq!(s.categories[1].variance_cents, None);
        let full = compare_budget("USD", &[a, item("Rent", 2000, Some(2500))]).unwrap();
        assert_eq!(
            (full.actual_total_cents, full.variance_cents),
            (Some(3200), Some(200))
        );
    }

    #[test]
    fn rejects_invalid_currency_categories_amounts_and_overflows() {
        for currency in ["usd", "", " USD", "U1D", "€"] {
            assert!(compare_budget(currency, &[]).is_err());
        }
        for entry in [
            item(" ", 1, None),
            item("\tFood", 1, None),
            item("Food", -1, None),
            item("Food", 0, Some(-1)),
        ] {
            assert!(compare_budget("USD", &[entry]).is_err());
        }
        assert!(compare_budget("USD", &[item("A", 0, None), item(" A ", 0, None)]).is_err());
        assert!(compare_budget("USD", &[item("A", i64::MAX, None), item("B", 1, None)]).is_err());
        assert!(
            compare_budget(
                "USD",
                &[item("A", 0, Some(i64::MAX)), item("B", 0, Some(1))]
            )
            .is_err()
        );
        assert!(compare_budget("USD", &[item("A", 0, None); 101]).is_err());
    }
}
