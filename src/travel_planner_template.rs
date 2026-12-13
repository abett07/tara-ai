//! Legacy table projection and typed editable local itineraries.
//! Every row is unconfirmed; no booking, research or quotes.

// Reachable without changes to the shared module registry.
#[path = "travel_itinerary_plan.rs"]
pub mod itinerary_plan;

use crate::artifact_table::{ArtifactTable, MAX_ROWS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItineraryItem<'a> {
    pub date: &'a str,
    pub destination: &'a str,
    pub activity: &'a str,
    pub cost_cents: Option<i64>,
    pub currency: Option<&'a str>,
}

pub fn build_itinerary_table(items: &[ItineraryItem<'_>]) -> Result<ArtifactTable, String> {
    if items.len() > MAX_ROWS {
        return Err("too many itinerary rows".into());
    }
    let valid =
        |s: &str, n| s.len() <= n && !s.trim().is_empty() && !s.chars().any(char::is_control);
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        if !valid(item.date, 32) || !valid(item.destination, 80) || !valid(item.activity, 160) {
            return Err("invalid date label, destination or activity".into());
        }
        if item
            .currency
            .is_some_and(|c| c.len() != 3 || !c.bytes().all(|b| b.is_ascii_uppercase()))
            || item
                .cost_cents
                .is_some_and(|n| n < 0 || item.currency.is_none())
        {
            return Err(
                "a supplied cost needs nonnegative cents and an explicit uppercase currency code"
                    .into(),
            );
        }
        rows.push(vec![
            item.date.into(),
            item.destination.into(),
            item.activity.into(),
            item.cost_cents.map(|n| n.to_string()).unwrap_or_default(),
            item.currency.unwrap_or("").into(),
            "Unconfirmed".into(),
        ]);
    }
    ArtifactTable::new(
        [
            "Date",
            "Destination",
            "Activity",
            "Cost cents",
            "Currency",
            "Status",
        ]
        .map(String::from)
        .to_vec(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const ITEM: ItineraryItem<'_> = ItineraryItem {
        date: "2027-01-02",
        destination: "Québec",
        activity: "Visit a museum",
        cost_cents: None,
        currency: None,
    };

    #[test]
    fn preserves_unknown_cost_and_marks_every_row_unconfirmed() {
        let quoted = ItineraryItem {
            cost_cents: Some(0),
            currency: Some("CAD"),
            ..ITEM
        };
        let table = build_itinerary_table(&[ITEM, quoted]).unwrap();
        assert_eq!(
            table.rows[0],
            [
                "2027-01-02",
                "Québec",
                "Visit a museum",
                "",
                "",
                "Unconfirmed"
            ]
        );
        assert_eq!(&table.rows[1][3..], ["0", "CAD", "Unconfirmed"]);
        assert!(table.validate().is_ok());
    }

    #[test]
    fn requires_explicit_currency_when_cost_is_known_and_validates_labels() {
        assert!(
            build_itinerary_table(&[ItineraryItem {
                cost_cents: Some(10),
                ..ITEM
            }])
            .is_err()
        );
        assert!(
            build_itinerary_table(&[ItineraryItem {
                currency: Some("cad"),
                ..ITEM
            }])
            .is_err()
        );
        assert!(
            build_itinerary_table(&[ItineraryItem {
                cost_cents: Some(-1),
                currency: Some("CAD"),
                ..ITEM
            }])
            .is_err()
        );
        assert!(build_itinerary_table(&[ItineraryItem { date: "", ..ITEM }]).is_err());
        assert!(build_itinerary_table(&[ITEM; 201]).is_err());
    }
}
