//! Combine explicitly supplied ingredient quantities (SR-148).
//! Exact name/unit pairs only: units are never converted and no nutrition
//! facts are invented.

use std::collections::BTreeMap;

// Kept under the existing module so integration needs no lib.rs change.
#[path = "grocery_cart_plan.rs"]
pub mod cart_plan;

pub const MAX_INGREDIENTS: usize = 200;
pub const MAX_LABEL_BYTES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ingredient {
    pub name: String,
    pub unit: String,
    pub quantity: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroceryItem {
    pub name: String,
    pub unit: String,
    pub quantity: i64,
}

fn check_label(label: &str, what: &str) -> Result<String, String> {
    let trimmed = label.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_LABEL_BYTES
        || trimmed.chars().any(char::is_control)
    {
        return Err(format!("{what} must be a short non-empty label"));
    }
    Ok(trimmed.to_string())
}

/// Combines quantities by exact trimmed (name, unit) pair, sorted by name
/// then unit. Quantities must be nonnegative integers.
pub fn combine(ingredients: &[Ingredient]) -> Result<Vec<GroceryItem>, String> {
    if ingredients.len() > MAX_INGREDIENTS {
        return Err(format!(
            "{} ingredients, maximum is {MAX_INGREDIENTS}",
            ingredients.len()
        ));
    }
    let mut totals: BTreeMap<(String, String), i64> = BTreeMap::new();
    for ingredient in ingredients {
        let name = check_label(&ingredient.name, "ingredient name")?;
        let unit = check_label(&ingredient.unit, "unit")?;
        if ingredient.quantity < 0 {
            return Err("quantities must be nonnegative".to_string());
        }
        let entry = totals.entry((name, unit)).or_insert(0);
        *entry = entry
            .checked_add(ingredient.quantity)
            .ok_or("quantity total overflowed")?;
    }
    Ok(totals
        .into_iter()
        .map(|((name, unit), quantity)| GroceryItem {
            name,
            unit,
            quantity,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ingredient(name: &str, unit: &str, quantity: i64) -> Ingredient {
        Ingredient {
            name: name.to_string(),
            unit: unit.to_string(),
            quantity,
        }
    }

    #[test]
    fn combines_exact_name_unit_pairs_sorted() {
        let items = combine(&[
            ingredient("rice", "g", 500),
            ingredient(" milk ", "ml", 1000),
            ingredient("rice", "g", 250),
            ingredient("rice", "kg", 1),
        ])
        .unwrap();
        assert_eq!(
            items,
            vec![
                GroceryItem {
                    name: "milk".into(),
                    unit: "ml".into(),
                    quantity: 1000
                },
                GroceryItem {
                    name: "rice".into(),
                    unit: "g".into(),
                    quantity: 750
                },
                GroceryItem {
                    name: "rice".into(),
                    unit: "kg".into(),
                    quantity: 1
                },
            ]
        );
    }

    #[test]
    fn zero_quantity_is_kept() {
        let items = combine(&[ingredient("salt", "g", 0)]).unwrap();
        assert_eq!(items[0].quantity, 0);
    }

    #[test]
    fn rejects_invalid_labels_negative_and_overflow() {
        assert!(combine(&[ingredient("", "g", 1)]).is_err());
        assert!(combine(&[ingredient("rice", " ", 1)]).is_err());
        assert!(combine(&[ingredient(&"x".repeat(65), "g", 1)]).is_err());
        assert!(combine(&[ingredient("ri\nce", "g", 1)]).is_err());
        assert!(combine(&[ingredient("rice", "g", -1)]).is_err());
        assert!(
            combine(&[
                ingredient("rice", "g", i64::MAX),
                ingredient("rice", "g", 1)
            ])
            .is_err()
        );
    }
}
