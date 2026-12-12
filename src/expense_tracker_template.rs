//! Pass a reviewed single-currency budget to the native editor as an editable
//! table. The existing budget helper owns validation/calculation; no totals are invented.

use crate::artifact_table::ArtifactTable;
use crate::budget_variance::{BudgetCategory, compare_budget};

pub fn build_expense_table(
    currency: &str,
    categories: &[BudgetCategory<'_>],
) -> Result<ArtifactTable, String> {
    let budget = compare_budget(currency, categories)?;
    let rows = budget
        .categories
        .into_iter()
        .map(|row| {
            let c = row.category;
            vec![
                c.name.into(),
                budget.currency.into(),
                c.planned_cents.to_string(),
                c.actual_cents
                    .map(|amount| amount.to_string())
                    .unwrap_or_default(),
            ]
        })
        .collect();
    ArtifactTable::new(
        ["Category", "Currency", "Planned cents", "Actual cents"]
            .map(String::from)
            .to_vec(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_amounts_and_distinguishes_zero_from_unknown() {
        let data = [
            BudgetCategory {
                name: " Food ",
                planned_cents: 105,
                actual_cents: Some(0),
            },
            BudgetCategory {
                name: "Rent",
                planned_cents: 120_000,
                actual_cents: None,
            },
        ];
        let table = build_expense_table("USD", &data).unwrap();
        assert_eq!(
            table.rows,
            [
                vec!["Food", "USD", "105", "0"],
                vec!["Rent", "USD", "120000", ""]
            ]
        );
        assert!(table.validate().is_ok());
        assert!(build_expense_table("USD", &[]).unwrap().rows.is_empty());
    }

    #[test]
    fn uses_the_existing_budget_validation_contract() {
        let category = BudgetCategory {
            name: "Books",
            planned_cents: 20,
            actual_cents: None,
        };
        assert!(build_expense_table("usd", &[category]).is_err());
        assert!(build_expense_table("USD", &[category, category]).is_err());
        assert!(
            build_expense_table(
                "USD",
                &[BudgetCategory {
                    actual_cents: Some(-1),
                    ..category
                }]
            )
            .is_err()
        );
        assert!(build_expense_table("USD", &[category; 101]).is_err());
    }
}
