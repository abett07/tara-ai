//! Inert, owner-scoped recipe revisions. Callers persist returned revisions
//! atomically after rechecking the current history; this module performs no I/O.
//! Supplied labels and numeric quantities are retained exactly. Missing values
//! remain unknown; no unit conversion, nutrition or allergen inference occurs.

use serde::{Deserialize, Serialize};

pub const MAX_RECIPE_REVISIONS: usize = 256;
pub const MAX_RECIPE_BYTES: usize = 65_536;

pub(crate) fn label(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeIngredient {
    pub name: String,
    /// Unsigned decimal (at most six fractional places) or integer fraction.
    /// None means unknown; raw supplied numeric text is preserved.
    pub quantity: Option<String>,
    /// An exact supplied label, never interpreted or converted. None is unknown.
    pub unit: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeDraft {
    pub title: String,
    pub ingredients: Vec<RecipeIngredient>,
    /// Ordered steps; empty means no instructions supplied.
    pub instructions: Vec<String>,
    pub servings: Option<u64>,
}

impl RecipeDraft {
    pub fn validate(&self) -> Result<(), String> {
        if !label(&self.title, 120)
            || self.ingredients.len() > 200
            || self.instructions.len() > 100
            || self.servings == Some(0)
        {
            return Err("invalid recipe title, servings or recipe size".into());
        }
        for ingredient in &self.ingredients {
            if !label(&ingredient.name, 120)
                || ingredient.unit.as_deref().is_some_and(|u| !label(u, 64))
            {
                return Err("invalid ingredient or unit label".into());
            }
            if let Some(q) = &ingredient.quantity {
                ExactQuantity::parse(q)?;
            }
        }
        if self.instructions.iter().any(|s| {
            s.trim().is_empty()
                || s.len() > 4096
                || s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
        }) || serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > MAX_RECIPE_BYTES
        {
            return Err("invalid or oversized recipe instructions".into());
        }
        Ok(())
    }
}

/// Reduced exact rational output. A fraction is intentional: no rounding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExactQuantity {
    pub numerator: u64,
    pub denominator: u64,
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl ExactQuantity {
    fn reduced(n: u128, d: u128) -> Result<Self, String> {
        if d == 0 {
            return Err("quantity denominator must be positive".into());
        }
        let divisor = gcd(n, d);
        Ok(Self {
            numerator: u64::try_from(n / divisor).map_err(|_| "quantity overflow")?,
            denominator: u64::try_from(d / divisor).map_err(|_| "quantity overflow")?,
        })
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        if let Some((n, d)) = raw.split_once('/') {
            if raw.len() > 41
                || n.is_empty()
                || d.is_empty()
                || !n.bytes().all(|b| b.is_ascii_digit())
                || !d.bytes().all(|b| b.is_ascii_digit())
            {
                return Err("invalid integer fraction".into());
            }
            let n: u64 = n.parse().map_err(|_| "quantity overflow")?;
            let d: u64 = d.parse().map_err(|_| "quantity overflow")?;
            return Self::reduced(u128::from(n), u128::from(d));
        }
        let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
        if raw.len() > 26
            || whole.is_empty()
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || (raw.contains('.') && fraction.is_empty())
            || fraction.len() > 6
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(
                "quantity must be an unsigned decimal with at most six decimal places".into(),
            );
        }
        let denominator = 10_u128.pow(fraction.len() as u32);
        let whole: u64 = whole.parse().map_err(|_| "quantity overflow")?;
        let fraction: u64 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().map_err(|_| "invalid quantity")?
        };
        Self::reduced(
            u128::from(whole) * denominator + u128::from(fraction),
            denominator,
        )
    }

    fn scale(self, n: u64, d: u64) -> Result<Self, String> {
        Self::reduced(
            u128::from(self.numerator) * u128::from(n),
            u128::from(self.denominator) * u128::from(d),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeReference {
    pub owner: i64,
    pub id: i64,
    pub revision: u64,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedRecipe {
    pub reference: RecipeReference,
    pub recipe: RecipeDraft,
}

impl SavedRecipe {
    pub fn validate(&self, owner: i64) -> Result<(), String> {
        self.recipe.validate()?;
        let r = &self.reference;
        if owner <= 0
            || r.owner != owner
            || r.id <= 0
            || r.revision == 0
            || r.revision > MAX_RECIPE_REVISIONS as u64
        {
            return Err("foreign or invalid recipe identity".into());
        }
        if r.digest != recipe_digest(owner, r.id, r.revision, &self.recipe)? {
            return Err("recipe revision content changed".into());
        }
        Ok(())
    }

    pub fn export_json(&self, owner: i64) -> Result<String, String> {
        self.validate(owner)?;
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn reopen_json(owner: i64, raw: &str) -> Result<Self, String> {
        // Pretty JSON adds indentation and metadata to the compact draft bound.
        if raw.len() > 1024 * 1024 {
            return Err("recipe export too large".into());
        }
        let saved: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        saved.validate(owner)?;
        Ok(saved)
    }
}

fn recipe_digest(
    owner: i64,
    id: i64,
    revision: u64,
    recipe: &RecipeDraft,
) -> Result<String, String> {
    Ok(crate::library::digest(
        &serde_json::to_vec(&("recipe-v1", owner, id, revision, recipe))
            .map_err(|e| e.to_string())?,
    ))
}

/// `history` is the complete retained history of this one recipe, oldest first.
/// Create: empty history + None. Edit: exact current reference. Returns an inert
/// new revision; append it transactionally, never overwrite older revisions.
pub fn save_recipe(
    owner: i64,
    id: i64,
    history: &[SavedRecipe],
    expected: Option<&RecipeReference>,
    draft: &RecipeDraft,
) -> Result<SavedRecipe, String> {
    draft.validate()?;
    if owner <= 0 || id <= 0 || history.len() >= MAX_RECIPE_REVISIONS {
        return Err("invalid recipe identity or history limit reached".into());
    }
    for (index, saved) in history.iter().enumerate() {
        saved.validate(owner)?;
        if saved.reference.id != id || saved.reference.revision != index as u64 + 1 {
            return Err("incomplete or mismatched recipe history".into());
        }
    }
    if expected != history.last().map(|r| &r.reference) {
        return Err("stale recipe edit; reopen the current revision".into());
    }
    let revision = history.len() as u64 + 1;
    Ok(SavedRecipe {
        reference: RecipeReference {
            owner,
            id,
            revision,
            digest: recipe_digest(owner, id, revision, draft)?,
        },
        recipe: draft.clone(),
    })
}

/// Resolve the explicitly selected historical revision, never latest-by-ID.
pub fn resolve_recipe<'a>(
    owner: i64,
    selected: &RecipeReference,
    recipes: &'a [SavedRecipe],
) -> Result<&'a SavedRecipe, String> {
    if selected.owner != owner || owner <= 0 {
        return Err("foreign recipe reference".into());
    }
    let mut matches = recipes.iter().filter(|r| {
        r.reference.owner == owner
            && r.reference.id == selected.id
            && r.reference.revision == selected.revision
    });
    let recipe = matches
        .next()
        .ok_or("selected recipe revision is missing")?;
    if matches.next().is_some() || &recipe.reference != selected {
        return Err("ambiguous or changed recipe revision".into());
    }
    recipe.validate(owner)?;
    Ok(recipe)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum RecipeScale {
    Batches(u64),
    Servings(u64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScaledIngredient {
    pub supplied: RecipeIngredient,
    pub scaled_quantity: Option<ExactQuantity>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScaledRecipe {
    pub servings: Option<u64>,
    pub ingredients: Vec<ScaledIngredient>,
}

pub fn scale_recipe(recipe: &RecipeDraft, scale: RecipeScale) -> Result<ScaledRecipe, String> {
    recipe.validate()?;
    let (numerator, denominator, servings) = match scale {
        RecipeScale::Batches(0) | RecipeScale::Servings(0) => {
            return Err("scale must be positive".into());
        }
        RecipeScale::Batches(n) => (
            n,
            1,
            recipe
                .servings
                .map(|s| s.checked_mul(n).ok_or("servings overflow"))
                .transpose()?,
        ),
        RecipeScale::Servings(n) => (n, recipe.servings.ok_or("base servings unknown")?, Some(n)),
    };
    let ingredients = recipe
        .ingredients
        .iter()
        .map(|i| {
            Ok(ScaledIngredient {
                supplied: i.clone(),
                scaled_quantity: i
                    .quantity
                    .as_deref()
                    .map(ExactQuantity::parse)
                    .transpose()?
                    .map(|q| q.scale(numerator, denominator))
                    .transpose()?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(ScaledRecipe {
        servings,
        ingredients,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> RecipeDraft {
        RecipeDraft {
            title: "  Supplied rice  ".into(),
            ingredients: vec![
                RecipeIngredient {
                    name: " Rice ".into(),
                    quantity: Some("1.50".into()),
                    unit: Some(" cups ".into()),
                },
                RecipeIngredient {
                    name: "Salt".into(),
                    quantity: None,
                    unit: None,
                },
                RecipeIngredient {
                    name: "Water".into(),
                    quantity: Some("1/2".into()),
                    unit: Some("L".into()),
                },
            ],
            instructions: vec!["Keep this exact step.\nThen the supplied next line.".into()],
            servings: Some(3),
        }
    }

    #[test]
    fn create_edit_reopen_export_and_exact_historical_selection() {
        let first = save_recipe(1, 7, &[], None, &draft()).unwrap();
        let mut changed = first.recipe.clone();
        changed.title = "Revised rice".into();
        changed.ingredients[0].quantity = Some("2".into());
        let history = vec![first.clone()];
        let second = save_recipe(1, 7, &history, Some(&first.reference), &changed).unwrap();
        assert_eq!(second.reference.revision, 2);
        let history = vec![first.clone(), second.clone()];
        assert!(save_recipe(1, 7, &history, Some(&first.reference), &changed).is_err());
        assert!(save_recipe(1, 7, &history, None, &changed).is_err());
        assert!(save_recipe(2, 7, &history, Some(&second.reference), &changed).is_err());
        assert!(save_recipe(1, 8, &history, Some(&second.reference), &changed).is_err());
        assert!(save_recipe(1, 7, &[second.clone()], Some(&second.reference), &changed).is_err());
        assert_eq!(
            resolve_recipe(1, &first.reference, &history).unwrap(),
            &first
        );
        let json = first.export_json(1).unwrap();
        let reopened = SavedRecipe::reopen_json(1, &json).unwrap();
        assert_eq!(reopened, first);
        assert_eq!(reopened.recipe.title, "  Supplied rice  ");
        assert_eq!(
            reopened.recipe.ingredients[0].quantity.as_deref(),
            Some("1.50")
        );
        assert_eq!(
            reopened.recipe.ingredients[0].unit.as_deref(),
            Some(" cups ")
        );
        assert!(SavedRecipe::reopen_json(2, &json).is_err());
        assert!(SavedRecipe::reopen_json(1, &json.replace("1.50", "9.50")).is_err());
        assert!(resolve_recipe(1, &second.reference, &[first.clone()]).is_err());
        assert!(resolve_recipe(1, &first.reference, &[first.clone(), first.clone()]).is_err());
        let mut forged = first.reference.clone();
        forged.digest = "a".repeat(64);
        assert!(resolve_recipe(1, &forged, &history).is_err());
        assert!(resolve_recipe(2, &first.reference, &history).is_err());
    }

    #[test]
    fn scaling_is_exact_and_preserves_unknowns_and_source_labels() {
        let recipe = draft();
        let servings = scale_recipe(&recipe, RecipeScale::Servings(1)).unwrap();
        assert_eq!(servings.servings, Some(1));
        assert_eq!(
            servings.ingredients[0].scaled_quantity,
            Some(ExactQuantity {
                numerator: 1,
                denominator: 2
            })
        );
        assert_eq!(
            servings.ingredients[2].scaled_quantity,
            Some(ExactQuantity {
                numerator: 1,
                denominator: 6
            })
        );
        assert_eq!(servings.ingredients[0].supplied, recipe.ingredients[0]);
        assert_eq!(servings.ingredients[1].scaled_quantity, None);
        assert_eq!(servings.ingredients[1].supplied.unit, None);
        let batches = scale_recipe(&recipe, RecipeScale::Batches(2)).unwrap();
        assert_eq!(batches.servings, Some(6));
        assert_eq!(
            batches.ingredients[0].scaled_quantity,
            Some(ExactQuantity {
                numerator: 3,
                denominator: 1
            })
        );
        let unknown = RecipeDraft {
            servings: None,
            ..recipe
        };
        assert_eq!(
            scale_recipe(&unknown, RecipeScale::Batches(2))
                .unwrap()
                .servings,
            None
        );
        assert!(scale_recipe(&unknown, RecipeScale::Servings(2)).is_err());
        assert!(scale_recipe(&unknown, RecipeScale::Batches(0)).is_err());
        assert!(scale_recipe(&unknown, RecipeScale::Servings(0)).is_err());
        assert_eq!(
            ExactQuantity::parse("000.00").unwrap(),
            ExactQuantity {
                numerator: 0,
                denominator: 1
            }
        );
        assert!(scale_recipe(&draft(), RecipeScale::Batches(u64::MAX)).is_err());
        let big = RecipeDraft {
            servings: None,
            ingredients: vec![RecipeIngredient {
                name: "x".into(),
                quantity: Some(u64::MAX.to_string()),
                unit: Some("g".into()),
            }],
            ..draft()
        };
        assert!(scale_recipe(&big, RecipeScale::Batches(2)).is_err());
    }

    #[test]
    fn rejects_invalid_quantity_unit_and_recipe_without_silently_repairing() {
        for invalid in [
            "",
            "-1",
            "+1",
            "NaN",
            "inf",
            "1e2",
            " 1",
            "1 ",
            ".5",
            "1.",
            "1.0000001",
            "1/0",
            "1/2/3",
            "1 /2",
            "18446744073709551616",
        ] {
            let mut recipe = draft();
            recipe.ingredients[0].quantity = Some(invalid.into());
            assert!(recipe.validate().is_err(), "{invalid}");
        }
        for invalid in ["", " ", "g\n", "\0", &"x".repeat(65)] {
            let mut recipe = draft();
            recipe.ingredients[0].unit = Some(invalid.into());
            assert!(recipe.validate().is_err(), "{invalid:?}");
        }
        let mut recipe = draft();
        recipe.servings = Some(0);
        assert!(recipe.validate().is_err());
        recipe.servings = None;
        recipe.title = "\n".into();
        assert!(recipe.validate().is_err());
        let json = serde_json::to_string(&draft()).unwrap();
        assert!(
            serde_json::from_str::<RecipeDraft>(&json.replacen('{', "{\"nutrition\":10,", 1))
                .is_err()
        );
    }
}
