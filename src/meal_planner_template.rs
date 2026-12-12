//! Build an editable weekly slot draft. Grocery references are opaque text;
//! ingredient quantities, if available separately, belong to meal_grocery.

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MealSlot<'a> {
    pub day: &'a str,
    pub meal: &'a str,
    pub dish: Option<&'a str>,
    pub servings: Option<i64>,
    pub grocery_reference: Option<&'a str>,
}

/// At most seven distinct supplied day labels, with one row per day/meal pair.
pub fn build_meal_table(slots: &[MealSlot<'_>]) -> Result<ArtifactTable, String> {
    if slots.len() > MAX_ROWS {
        return Err("too many meal slots".into());
    }
    let valid =
        |s: &str, n| s.len() <= n && !s.trim().is_empty() && !s.chars().any(char::is_control);
    let (mut days, mut seen) = (BTreeSet::new(), BTreeSet::new());
    let mut rows = Vec::with_capacity(slots.len());
    for slot in slots {
        if !valid(slot.day, 32)
            || !valid(slot.meal, 48)
            || slot.dish.is_some_and(|s| !valid(s, 120))
            || slot.grocery_reference.is_some_and(|s| !valid(s, 256))
            || slot.servings.is_some_and(|n| n <= 0)
        {
            return Err("invalid meal label, grocery reference or servings".into());
        }
        days.insert(slot.day.trim());
        if days.len() > 7 || !seen.insert((slot.day.trim(), slot.meal.trim())) {
            return Err("more than seven days or duplicate meal slot".into());
        }
        rows.push(vec![
            slot.day.into(),
            slot.meal.into(),
            slot.dish.unwrap_or("").into(),
            slot.servings.map(|n| n.to_string()).unwrap_or_default(),
            slot.grocery_reference.unwrap_or("").into(),
        ]);
    }
    ArtifactTable::new(
        ["Day", "Meal", "Dish", "Servings", "Grocery reference"]
            .map(String::from)
            .to_vec(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const SLOT: MealSlot<'_> = MealSlot {
        day: "Monday",
        meal: "Dinner",
        dish: Some("Rice"),
        servings: Some(2),
        grocery_reference: Some("  Local list #7  "),
    };

    #[test]
    fn keeps_exact_reference_and_unplanned_slots_blank() {
        let blank = MealSlot {
            meal: "Breakfast",
            dish: None,
            servings: None,
            grocery_reference: None,
            ..SLOT
        };
        let table = build_meal_table(&[SLOT, blank]).unwrap();
        assert_eq!(
            table.rows,
            [
                vec!["Monday", "Dinner", "Rice", "2", "  Local list #7  "],
                vec!["Monday", "Breakfast", "", "", ""]
            ]
        );
        assert!(table.validate().is_ok());
    }

    #[test]
    fn rejects_duplicates_invalid_values_and_more_than_a_week() {
        assert!(
            build_meal_table(&[
                SLOT,
                MealSlot {
                    meal: " Dinner ",
                    ..SLOT
                }
            ])
            .is_err()
        );
        assert!(
            build_meal_table(&[MealSlot {
                servings: Some(-1),
                ..SLOT
            }])
            .is_err()
        );
        assert!(
            build_meal_table(&[MealSlot {
                grocery_reference: Some("bad\nid"),
                ..SLOT
            }])
            .is_err()
        );
        let days: Vec<_> = ["1", "2", "3", "4", "5", "6", "7", "8"]
            .iter()
            .map(|&day| MealSlot { day, ..SLOT })
            .collect();
        assert!(build_meal_table(&days).is_err());
    }
}
