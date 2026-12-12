//! Expense totals grouped by exact category (SR-146, SR-183).
//! One explicit currency, integer minor units, no inferred categories.

use std::collections::BTreeMap;

pub const MAX_EXPENSES: usize = 200;
pub const MAX_CATEGORY_BYTES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expense {
    pub category: String,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseSummary {
    pub currency: String,
    /// `(category, total_minor)` sorted by category.
    pub categories: Vec<(String, i64)>,
    pub total_minor: i64,
}

pub fn summarize(currency: &str, expenses: &[Expense]) -> Result<ExpenseSummary, String> {
    let currency = currency.trim();
    if currency.is_empty() || currency.len() > 16 || currency.chars().any(char::is_control) {
        return Err("currency must be a short non-empty label".to_string());
    }
    if expenses.len() > MAX_EXPENSES {
        return Err(format!(
            "{} expenses, maximum is {MAX_EXPENSES}",
            expenses.len()
        ));
    }
    let mut by_category: BTreeMap<String, i64> = BTreeMap::new();
    let mut total = 0i64;
    for expense in expenses {
        let category = expense.category.trim();
        if category.is_empty()
            || category.len() > MAX_CATEGORY_BYTES
            || category.chars().any(char::is_control)
        {
            return Err("category must be a short non-empty label".to_string());
        }
        if expense.amount_minor < 0 {
            return Err("amounts must be nonnegative minor units".to_string());
        }
        let entry = by_category.entry(category.to_string()).or_insert(0);
        *entry = entry
            .checked_add(expense.amount_minor)
            .ok_or("category total overflowed")?;
        total = total
            .checked_add(expense.amount_minor)
            .ok_or("expense total overflowed")?;
    }
    Ok(ExpenseSummary {
        currency: currency.to_string(),
        categories: by_category.into_iter().collect(),
        total_minor: total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expense(category: &str, amount_minor: i64) -> Expense {
        Expense {
            category: category.to_string(),
            amount_minor,
        }
    }

    #[test]
    fn groups_by_trimmed_category_in_sorted_order() {
        let s = summarize(
            "INR",
            &[
                expense("travel", 500),
                expense(" food ", 300),
                expense("travel", 200),
            ],
        )
        .unwrap();
        assert_eq!(
            s.categories,
            vec![("food".to_string(), 300), ("travel".to_string(), 700)]
        );
        assert_eq!(s.total_minor, 1000);
    }

    #[test]
    fn categories_are_exact_not_case_folded() {
        let s = summarize("USD", &[expense("Food", 1), expense("food", 2)]).unwrap();
        assert_eq!(s.categories.len(), 2);
    }

    #[test]
    fn rejects_invalid_labels_amounts_and_overflow() {
        assert!(summarize("USD", &[expense("  ", 1)]).is_err());
        assert!(summarize("USD", &[expense(&"x".repeat(65), 1)]).is_err());
        assert!(summarize("USD", &[expense("a\nb", 1)]).is_err());
        assert!(summarize("USD", &[expense("food", -1)]).is_err());
        assert!(summarize("USD", &[expense("a", i64::MAX), expense("b", 1)]).is_err());
        assert!(summarize("", &[]).is_err());
    }
}
