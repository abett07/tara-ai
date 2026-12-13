//! Editable weekly recipe plans, exact saved revision links and inspection.
//! The legacy table builder retains opaque grocery references. Aggregation
//! remains owned by meal_grocery; these plans convey no shopping authority.

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use std::collections::BTreeSet;

// Nested so this owned-file increment is reachable without editing lib.rs.
#[path = "recipe_organization.rs"]
pub mod recipe_organization;

use recipe_organization::{
    RecipeReference, RecipeScale, SavedRecipe, ScaledRecipe, label, resolve_recipe, scale_recipe,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedRecipe {
    pub recipe: RecipeReference,
    pub scale: RecipeScale,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeMealSlot {
    /// Monday = 1, Sunday = 7. A slot is explicitly blank when planned is None.
    pub day: u8,
    pub meal: String,
    pub planned: Option<PlannedRecipe>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeeklyPlanDraft {
    pub title: String,
    /// Explicit ISO date of the Monday starting this plan.
    pub week_start: String,
    /// Only supplied slots exist; absent meal labels are not inferred.
    pub slots: Vec<RecipeMealSlot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedWeeklyPlan {
    pub owner: i64,
    pub id: i64,
    pub revision: u64,
    pub draft: WeeklyPlanDraft,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SlotInspection {
    pub day: u8,
    pub meal: String,
    pub recipe: Option<RecipeReference>,
    pub title: Option<String>,
    pub scaled: Option<ScaledRecipe>,
}

/// Validates and inspects exact recipe revisions, retaining supplied slot order.
/// Unknown quantity/unit values remain visible in scaled ingredient rows.
pub fn inspect_weekly_plan(
    owner: i64,
    draft: &WeeklyPlanDraft,
    recipes: &[SavedRecipe],
) -> Result<Vec<SlotInspection>, String> {
    let date: jiff::civil::Date = draft.week_start.parse().map_err(|_| "invalid week date")?;
    if owner < 0
        || !label(&draft.title, 120)
        || date.to_string() != draft.week_start
        || date.weekday() != jiff::civil::Weekday::Monday
        || draft.slots.is_empty()
        || draft.slots.len() > MAX_ROWS
    {
        return Err("invalid weekly plan title, Monday date or slot count".into());
    }
    let mut seen = BTreeSet::new();
    let mut selected = BTreeSet::new();
    let mut out = Vec::with_capacity(draft.slots.len());
    for slot in &draft.slots {
        if !(1..=7).contains(&slot.day)
            || !label(&slot.meal, 48)
            || !seen.insert((slot.day, slot.meal.trim()))
        {
            return Err("invalid or duplicate weekly slot".into());
        }
        let mut row = SlotInspection {
            day: slot.day,
            meal: slot.meal.clone(),
            recipe: None,
            title: None,
            scaled: None,
        };
        if let Some(planned) = &slot.planned {
            let saved = resolve_recipe(owner, &planned.recipe, recipes)?;
            selected.insert((saved.reference.id, saved.reference.revision));
            if selected.len() > 32 {
                return Err("at most 32 distinct recipe revisions per plan".into());
            }
            row.recipe = Some(saved.reference.clone());
            row.title = Some(saved.recipe.title.clone());
            row.scaled = Some(scale_recipe(&saved.recipe, planned.scale)?);
        }
        out.push(row);
    }
    Ok(out)
}

fn plan_digest(plan: &SavedWeeklyPlan) -> Result<String, String> {
    Ok(crate::library::digest(
        &serde_json::to_vec(&(
            "weekly-recipe-plan-v1",
            plan.owner,
            plan.id,
            plan.revision,
            &plan.draft,
        ))
        .map_err(|e| e.to_string())?,
    ))
}

impl SavedWeeklyPlan {
    pub fn inspect(
        &self,
        owner: i64,
        recipes: &[SavedRecipe],
    ) -> Result<Vec<SlotInspection>, String> {
        if owner < 0
            || self.owner != owner
            || self.id <= 0
            || self.revision == 0
            || self.revision > 256
            || self.digest != plan_digest(self)?
        {
            return Err("foreign, invalid or changed weekly plan".into());
        }
        inspect_weekly_plan(owner, &self.draft, recipes)
    }

    /// Self-contained exact JSON: original plan plus each selected recipe
    /// revision once, in first-use order. No latest-revision substitution.
    pub fn export_json(&self, owner: i64, recipes: &[SavedRecipe]) -> Result<String, String> {
        self.inspect(owner, recipes)?;
        let mut seen = BTreeSet::new();
        let mut selected = vec![];
        for slot in &self.draft.slots {
            if let Some(p) = &slot.planned {
                if seen.insert((p.recipe.id, p.recipe.revision)) {
                    selected.push(resolve_recipe(owner, &p.recipe, recipes)?.clone());
                }
            }
        }
        serde_json::to_string_pretty(&WeeklyPlanExport {
            plan: self.clone(),
            recipes: selected,
        })
        .map_err(|e| e.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeeklyPlanExport {
    pub plan: SavedWeeklyPlan,
    pub recipes: Vec<SavedRecipe>,
}

impl WeeklyPlanExport {
    /// Decode for inspection/reopen only. Import into a trusted store requires
    /// the lead's separate ownership/provenance checks; a digest is not authority.
    pub fn reopen_json(owner: i64, raw: &str) -> Result<Self, String> {
        if raw.len() > 16 * 1024 * 1024 {
            return Err("plan export too large".into());
        }
        let export: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        // Canonical export comparison rejects unused/duplicate/foreign payloads.
        let canonical = export.plan.export_json(owner, &export.recipes)?;
        let checked: Self = serde_json::from_str(&canonical).map_err(|e| e.to_string())?;
        if checked != export {
            return Err("export contains unused or unordered recipe revisions".into());
        }
        Ok(export)
    }
}

/// Complete history for this one plan, oldest first. As with save_recipe, the
/// caller must re-read history and append the result in one store transaction.
/// Current review inputs and recipe references must also be rechecked at save.
pub fn save_weekly_plan(
    owner: i64,
    id: i64,
    history: &[SavedWeeklyPlan],
    expected: Option<&SavedWeeklyPlan>,
    draft: &WeeklyPlanDraft,
    recipes: &[SavedRecipe],
) -> Result<SavedWeeklyPlan, String> {
    inspect_weekly_plan(owner, draft, recipes)?;
    if id <= 0 || history.len() >= 256 {
        return Err("invalid plan identity or history limit reached".into());
    }
    for (i, old) in history.iter().enumerate() {
        old.inspect(owner, recipes)?;
        if old.id != id || old.revision != i as u64 + 1 {
            return Err("incomplete or mismatched weekly plan history".into());
        }
    }
    if expected != history.last() {
        return Err("stale weekly plan edit; reopen the current revision".into());
    }
    let mut saved = SavedWeeklyPlan {
        owner,
        id,
        revision: history.len() as u64 + 1,
        draft: draft.clone(),
        digest: String::new(),
    };
    saved.digest = plan_digest(&saved)?;
    Ok(saved)
}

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
    use recipe_organization::{ExactQuantity, RecipeDraft, RecipeIngredient, save_recipe};
    const SLOT: MealSlot<'_> = MealSlot {
        day: "Monday",
        meal: "Dinner",
        dish: Some("Rice"),
        servings: Some(2),
        grocery_reference: Some("  Local list #7  "),
    };

    fn recipe() -> SavedRecipe {
        save_recipe(
            1,
            10,
            &[],
            None,
            &RecipeDraft {
                title: "Exact rice".into(),
                ingredients: vec![
                    RecipeIngredient {
                        name: "Rice".into(),
                        quantity: Some("1.50".into()),
                        unit: Some("cup".into()),
                    },
                    RecipeIngredient {
                        name: "Salt".into(),
                        quantity: None,
                        unit: None,
                    },
                ],
                instructions: vec!["Supplied preparation step".into()],
                servings: Some(3),
            },
        )
        .unwrap()
    }

    fn plan(recipe: &SavedRecipe) -> WeeklyPlanDraft {
        WeeklyPlanDraft {
            title: "Supplied week".into(),
            week_start: "2026-12-14".into(),
            slots: vec![
                RecipeMealSlot {
                    day: 1,
                    meal: "Dinner".into(),
                    planned: Some(PlannedRecipe {
                        recipe: recipe.reference.clone(),
                        scale: RecipeScale::Servings(1),
                    }),
                },
                RecipeMealSlot {
                    day: 2,
                    meal: "Dinner".into(),
                    planned: None,
                },
            ],
        }
    }

    #[test]
    fn weekly_plan_exact_revision_edit_clear_reopen_inspect_and_export() {
        let first = recipe();
        let mut edited = first.recipe.clone();
        edited.ingredients[0].quantity = Some("9".into());
        let second = save_recipe(1, 10, &[first.clone()], Some(&first.reference), &edited).unwrap();
        let recipes = [first.clone(), second];
        let draft = plan(&first);
        let saved = save_weekly_plan(1, 20, &[], None, &draft, &recipes).unwrap();
        let inspection = saved.inspect(1, &recipes).unwrap();
        assert_eq!(inspection.len(), 2);
        assert_eq!(inspection[0].recipe, Some(first.reference.clone()));
        assert_eq!(
            inspection[0].scaled.as_ref().unwrap().ingredients[0].scaled_quantity,
            Some(ExactQuantity {
                numerator: 1,
                denominator: 2
            })
        );
        assert_eq!(
            inspection[0].scaled.as_ref().unwrap().ingredients[1].scaled_quantity,
            None
        );
        assert_eq!(inspection[1].recipe, None);
        assert_eq!(inspection[1].title, None);
        assert_eq!(inspection[1].scaled, None);
        let raw = saved.export_json(1, &recipes).unwrap();
        let reopened = WeeklyPlanExport::reopen_json(1, &raw).unwrap();
        assert_eq!(reopened.plan, saved);
        assert_eq!(reopened.recipes, vec![first.clone()]);
        assert_eq!(
            reopened.plan.inspect(1, &reopened.recipes).unwrap(),
            inspection
        );
        assert_eq!(
            reopened.plan.export_json(1, &reopened.recipes).unwrap(),
            raw
        );
        let mut cleared = draft.clone();
        cleared.slots[0].planned = None;
        let changed =
            save_weekly_plan(1, 20, &[saved.clone()], Some(&saved), &cleared, &recipes).unwrap();
        assert_eq!(changed.revision, 2);
        assert!(
            changed
                .inspect(1, &recipes)
                .unwrap()
                .iter()
                .all(|r| r.recipe.is_none())
        );
        let blank =
            WeeklyPlanExport::reopen_json(1, &changed.export_json(1, &recipes).unwrap()).unwrap();
        assert!(blank.recipes.is_empty());
        assert!(
            save_weekly_plan(
                1,
                20,
                &[saved.clone(), changed.clone()],
                Some(&saved),
                &draft,
                &recipes
            )
            .is_err()
        );
        assert!(
            save_weekly_plan(1, 20, &[changed.clone()], Some(&changed), &draft, &recipes).is_err()
        );
        // The original plan still has its immutable historical quantity.
        assert_eq!(saved.inspect(1, &recipes).unwrap(), inspection);
    }

    #[test]
    fn weekly_plan_rejects_foreign_missing_tampered_and_invalid_inputs() {
        let recipe = recipe();
        let recipes = [recipe.clone()];
        let draft = plan(&recipe);
        let saved = save_weekly_plan(1, 20, &[], None, &draft, &recipes).unwrap();
        assert!(saved.inspect(2, &recipes).is_err());
        assert!(saved.inspect(1, &[]).is_err());
        assert!(save_weekly_plan(1, 21, &[saved.clone()], Some(&saved), &draft, &recipes).is_err());
        let mut altered = saved.clone();
        altered.draft.slots[0].planned = None;
        assert!(altered.inspect(1, &recipes).is_err());
        let mut foreign = draft.clone();
        foreign.slots[0].planned.as_mut().unwrap().recipe.owner = 2;
        assert!(inspect_weekly_plan(1, &foreign, &recipes).is_err());
        let mut missing = draft.clone();
        missing.slots[0].planned.as_mut().unwrap().recipe.revision = 2;
        assert!(inspect_weekly_plan(1, &missing, &recipes).is_err());
        let mut invalid = draft.clone();
        invalid.slots[0].planned.as_mut().unwrap().scale = RecipeScale::Batches(0);
        assert!(inspect_weekly_plan(1, &invalid, &recipes).is_err());
        for date in ["2026-12-15", "2026-02-30", "2026-12-14 "] {
            let mut invalid = draft.clone();
            invalid.week_start = date.into();
            assert!(inspect_weekly_plan(1, &invalid, &recipes).is_err());
        }
        for day in [0, 8] {
            let mut invalid = draft.clone();
            invalid.slots[0].day = day;
            assert!(inspect_weekly_plan(1, &invalid, &recipes).is_err());
        }
        let mut duplicate = draft.clone();
        duplicate.slots.push(RecipeMealSlot {
            meal: " Dinner ".into(),
            ..draft.slots[0].clone()
        });
        assert!(inspect_weekly_plan(1, &duplicate, &recipes).is_err());
        let raw = saved.export_json(1, &recipes).unwrap();
        assert!(WeeklyPlanExport::reopen_json(2, &raw).is_err());
        assert!(WeeklyPlanExport::reopen_json(1, &raw.replace("1.50", "2.50")).is_err());
        let mut export = WeeklyPlanExport::reopen_json(1, &raw).unwrap();
        export.recipes.push(recipe);
        assert!(
            WeeklyPlanExport::reopen_json(1, &serde_json::to_string(&export).unwrap()).is_err()
        );
    }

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
