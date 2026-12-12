//! User-supplied domain template inputs become inert native table drafts.
use crate::artifact_table::ArtifactTable;
use serde::Deserialize;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Habit,
    Expense,
    Fitness,
    Meal,
    Study,
    Travel,
    Content,
    Inventory,
}
impl Template {
    pub const ALL: [Self; 8] = [
        Self::Habit,
        Self::Expense,
        Self::Fitness,
        Self::Meal,
        Self::Study,
        Self::Travel,
        Self::Content,
        Self::Inventory,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Habit => "Habit tracker",
            Self::Expense => "Expense tracker",
            Self::Fitness => "Fitness tracker",
            Self::Meal => "Meal planner",
            Self::Study => "Study tracker",
            Self::Travel => "Travel planner",
            Self::Content => "Content calendar",
            Self::Inventory => "Inventory tracker",
        }
    }
    pub fn initial(self) -> &'static str {
        match self {
            Self::Habit => r#"{"habits":[],"dates":[],"planned":[]}"#,
            Self::Expense => r#"{"currency":"","categories":[]}"#,
            _ => "[]",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Habit => {
                "habits: names; dates: YYYY-MM-DD strings; planned: [date index, habit index] pairs (zero-based)."
            }
            Self::Expense => {
                "currency: explicit 3-letter code; categories: objects with name, planned_cents, optional actual_cents."
            }
            Self::Fitness => {
                "Rows: exercise, session, planned_date; optional recorded_seconds, recorded_repetitions."
            }
            Self::Meal => "Rows: day, meal; optional dish, servings, grocery_reference.",
            Self::Study => {
                "Rows: subject, topic, session_goal; optional planned_minutes, recorded_minutes."
            }
            Self::Travel => "Rows: date, destination, activity; optional cost_cents and currency.",
            Self::Content => {
                "Rows: title, channel, date, reviewed (true or false); optional draft_reference."
            }
            Self::Inventory => "Rows: sku, title; optional recorded_quantity, reorder_threshold.",
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Habit {
    habits: Vec<String>,
    dates: Vec<String>,
    planned: Vec<(usize, usize)>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expense {
    currency: String,
    categories: Vec<Category>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Category {
    name: String,
    planned_cents: i64,
    actual_cents: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fitness {
    exercise: String,
    session: String,
    planned_date: String,
    recorded_seconds: Option<i64>,
    recorded_repetitions: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Meal {
    day: String,
    meal: String,
    dish: Option<String>,
    servings: Option<i64>,
    grocery_reference: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    subject: String,
    topic: String,
    session_goal: String,
    planned_minutes: Option<i64>,
    recorded_minutes: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Travel {
    date: String,
    destination: String,
    activity: String,
    cost_cents: Option<i64>,
    currency: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Content {
    title: String,
    channel: String,
    date: String,
    reviewed: bool,
    draft_reference: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    sku: String,
    title: String,
    recorded_quantity: Option<i64>,
    reorder_threshold: Option<i64>,
}
fn parse<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T, String> {
    if raw.len() > 64 * 1024 {
        return Err("Template input exceeds 64 KiB.".into());
    }
    serde_json::from_str(raw).map_err(|e| format!("Invalid template input: {e}"))
}
pub fn build(kind: Template, raw: &str) -> Result<ArtifactTable, String> {
    let table = match kind {
        Template::Habit => {
            let x: Habit = parse(raw)?;
            crate::habit_tracker_template::build_habit_table(
                &x.habits.iter().map(String::as_str).collect::<Vec<_>>(),
                &x.dates.iter().map(String::as_str).collect::<Vec<_>>(),
                &x.planned,
            )
        }
        Template::Expense => {
            let x: Expense = parse(raw)?;
            crate::expense_tracker_template::build_expense_table(
                &x.currency,
                &x.categories
                    .iter()
                    .map(|c| crate::budget_variance::BudgetCategory {
                        name: &c.name,
                        planned_cents: c.planned_cents,
                        actual_cents: c.actual_cents,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        Template::Fitness => {
            let x: Vec<Fitness> = parse(raw)?;
            crate::fitness_tracker_template::build_fitness_table(
                &x.iter()
                    .map(|c| crate::fitness_tracker_template::FitnessSession {
                        exercise: &c.exercise,
                        session: &c.session,
                        planned_date: &c.planned_date,
                        recorded_seconds: c.recorded_seconds,
                        recorded_repetitions: c.recorded_repetitions,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        Template::Meal => {
            let x: Vec<Meal> = parse(raw)?;
            crate::meal_planner_template::build_meal_table(
                &x.iter()
                    .map(|c| crate::meal_planner_template::MealSlot {
                        day: &c.day,
                        meal: &c.meal,
                        dish: c.dish.as_deref(),
                        servings: c.servings,
                        grocery_reference: c.grocery_reference.as_deref(),
                    })
                    .collect::<Vec<_>>(),
            )
        }
        Template::Study => {
            let x: Vec<Study> = parse(raw)?;
            crate::study_tracker_template::build_study_table(
                &x.iter()
                    .map(|c| crate::study_tracker_template::StudySession {
                        subject: &c.subject,
                        topic: &c.topic,
                        session_goal: &c.session_goal,
                        planned_minutes: c.planned_minutes,
                        recorded_minutes: c.recorded_minutes,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        Template::Travel => {
            let x: Vec<Travel> = parse(raw)?;
            crate::travel_planner_template::build_itinerary_table(
                &x.iter()
                    .map(|c| crate::travel_planner_template::ItineraryItem {
                        date: &c.date,
                        destination: &c.destination,
                        activity: &c.activity,
                        cost_cents: c.cost_cents,
                        currency: c.currency.as_deref(),
                    })
                    .collect::<Vec<_>>(),
            )
        }
        Template::Content => {
            let x: Vec<Content> = parse(raw)?;
            crate::content_calendar_template::build_content_table(
                &x.iter()
                    .map(|c| crate::content_calendar_template::ContentSlot {
                        title: &c.title,
                        channel: &c.channel,
                        date: &c.date,
                        status: if c.reviewed {
                            crate::content_calendar::DraftStatus::Reviewed
                        } else {
                            crate::content_calendar::DraftStatus::Draft
                        },
                        draft_reference: c.draft_reference.as_deref(),
                    })
                    .collect::<Vec<_>>(),
            )
        }
        Template::Inventory => {
            let x: Vec<Inventory> = parse(raw)?;
            crate::inventory_tracker_template::build_inventory_table(
                &x.iter()
                    .map(|c| crate::inventory_tracker_template::InventoryItem {
                        sku: &c.sku,
                        title: &c.title,
                        recorded_quantity: c.recorded_quantity,
                        reorder_threshold: c.reorder_threshold,
                    })
                    .collect::<Vec<_>>(),
            )
        }
    }?;
    table.validate()?;
    Ok(table)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_are_inert_and_missing_values_are_not_invented() {
        for kind in Template::ALL {
            let input = if kind == Template::Expense {
                r#"{"currency":"USD","categories":[]}"#
            } else {
                kind.initial()
            };
            let t = build(kind, input).unwrap();
            assert!(!t.columns.is_empty());
            assert!(t.rows.is_empty());
        }
        let t = build(
            Template::Inventory,
            r#"[{"sku":"A","title":"Synthetic","reorder_threshold":3}]"#,
        )
        .unwrap();
        assert_eq!(t.rows[0], ["A", "Synthetic", "", "3"]);
        assert!(
            build(
                Template::Inventory,
                r#"[{"sku":"A","title":"X","recorded_quantity":-1}]"#
            )
            .is_err()
        );
        assert!(
            build(
                Template::Expense,
                r#"{"currency":"USD","categories":[],"bank_access":true}"#
            )
            .is_err()
        );
    }
}
