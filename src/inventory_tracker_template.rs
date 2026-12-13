//! Makes an editable native inventory draft from recorded values; no stock
//! inference, purchasing or automatic reorder state.

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use std::collections::BTreeSet;

/// Reviewed current-source projections for the existing shared dashboard.
/// Kept under this registered module so integration needs no second registration.
#[path = "inventory_business_dashboard.rs"]
pub mod dashboard;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InventoryItem<'a> {
    pub sku: &'a str,
    pub title: &'a str,
    pub recorded_quantity: Option<i64>,
    pub reorder_threshold: Option<i64>,
}

/// SKU identity is exact and case-sensitive after trimming.
pub fn build_inventory_table(items: &[InventoryItem<'_>]) -> Result<ArtifactTable, String> {
    if items.len() > MAX_ROWS {
        return Err("too many inventory rows".into());
    }
    let valid =
        |s: &str, n| s.len() <= n && !s.trim().is_empty() && !s.chars().any(char::is_control);
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        if !valid(item.sku, 64)
            || !seen.insert(item.sku.trim())
            || !valid(item.title, 120)
            || [item.recorded_quantity, item.reorder_threshold]
                .into_iter()
                .flatten()
                .any(|n| n < 0)
        {
            return Err("invalid or duplicate SKU, title or quantity".into());
        }
        rows.push(vec![
            item.sku.trim().into(),
            item.title.into(),
            item.recorded_quantity
                .map(|n| n.to_string())
                .unwrap_or_default(),
            item.reorder_threshold
                .map(|n| n.to_string())
                .unwrap_or_default(),
        ]);
    }
    ArtifactTable::new(
        ["SKU", "Title", "Recorded quantity", "Reorder threshold"]
            .map(String::from)
            .to_vec(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const ITEM: InventoryItem<'_> = InventoryItem {
        sku: " A-02 ",
        title: "Notebooks",
        recorded_quantity: None,
        reorder_threshold: Some(3),
    };

    #[test]
    fn distinguishes_unknown_quantity_zero_and_threshold() {
        let other = InventoryItem {
            sku: "A-03",
            recorded_quantity: Some(0),
            reorder_threshold: None,
            ..ITEM
        };
        let table = build_inventory_table(&[ITEM, other]).unwrap();
        assert_eq!(
            table.rows,
            [
                vec!["A-02", "Notebooks", "", "3"],
                vec!["A-03", "Notebooks", "0", ""]
            ]
        );
        assert!(table.validate().is_ok());
    }

    #[test]
    fn rejects_duplicates_negative_counts_and_invalid_skus() {
        assert!(
            build_inventory_table(&[
                ITEM,
                InventoryItem {
                    sku: "A-02",
                    ..ITEM
                }
            ])
            .is_err()
        );
        assert!(
            build_inventory_table(&[InventoryItem {
                sku: "\tA-02",
                ..ITEM
            }])
            .is_err()
        );
        assert!(
            build_inventory_table(&[InventoryItem {
                sku: &"é".repeat(33),
                ..ITEM
            }])
            .is_err()
        );
        assert!(
            build_inventory_table(&[InventoryItem {
                recorded_quantity: Some(-1),
                ..ITEM
            }])
            .is_err()
        );
        assert!(
            build_inventory_table(&[InventoryItem {
                reorder_threshold: Some(-1),
                ..ITEM
            }])
            .is_err()
        );
        assert!(build_inventory_table(&[ITEM; 201]).is_err());
    }
}
