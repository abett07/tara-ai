//! SR-203: inert, merchant-neutral grocery lists and LOCAL DRAFT carts.
//!
//! Integration: `meal_grocery::cart_plan::{Draft, ListInput, Edit}`. Supply the
//! authenticated scope and CURRENT owned source snapshots from storage on every
//! call; never construct those snapshots from untrusted request scope fields.
//! Source excerpts establish supplied provenance, not independent fact checking.
//! Persist `save_json` in the existing local artifact transaction (with a stored
//! revision compare-and-swap); `reopen_json` validates it again. The caller owns
//! native controls, durable storage, export approval and destination handling.
//! These functions perform no I/O, tool calls, permissions, checkout or purchase.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_ITEMS: usize = super::MAX_INGREDIENTS;
pub const MAX_JSON_BYTES: usize = 512 * 1024;
pub const MAX_USED_IDS: usize = 2000;
pub const LIMITATIONS: &str = "LOCAL DRAFT ONLY — not an external merchant cart. User-supplied products, quantities and observed prices only; no availability verification, unit conversion, substitution, currency conversion, tax, shipping, fees, checkout or purchase. Totals are supplied integer minor units; no currency decimal scale is inferred. Unknown values remain unknown.";

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub owner_id: i64,
    pub chat_id: i64,
}

/// Trusted adapter input, not part of the persisted draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSnapshot {
    pub scope: Scope,
    pub source_id: String,
    pub revision: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceTrace {
    pub source_id: String,
    pub revision: u64,
    pub excerpt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuppliedPrice {
    pub amount_minor: Option<i64>,
    /// Exact three-letter uppercase supplied currency label, or unknown.
    pub currency: Option<String>,
    /// Price per ONE of this exact unit. Must equal the item unit.
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub quantity: Option<i64>,
    pub price: Option<SuppliedPrice>,
    pub sources: Vec<SourceTrace>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    pub list_id: String,
    pub title: String,
    pub items: Vec<Item>,
}

/// Bind native edits to the selected artifact identity AND exact revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fence {
    pub list_id: String,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", deny_unknown_fields)]
pub enum Edit {
    Rename {
        title: String,
    },
    Add {
        item: Item,
    },
    Replace {
        item: Item,
    },
    Remove {
        item_id: String,
    },
    /// Explicit ordered item IDs; never fuzzy-match product names.
    PrepareCart {
        item_ids: Vec<String>,
    },
    ClearCart,
}

/// Private fields and no public Deserialize: only validated construction/open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft(StoredDraft);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredDraft {
    version: u8,
    scope: Scope,
    revision: u64,
    list: ListInput,
    /// Retired IDs cannot be reassigned to another product after deletion.
    used_ids: Vec<String>,
    cart: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QuantityGroup {
    pub name: String,
    pub unit: String,
    pub item_ids: Vec<String>,
    pub known_quantity: Option<i64>,
    pub unknown_quantities: usize,
    pub complete_quantity: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CurrencyGroup {
    pub currency: String,
    pub item_ids: Vec<String>,
    pub known_subtotal_minor: Option<i64>,
    pub unknown_line_ids: Vec<String>,
    pub complete_total_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub currencies: Vec<CurrencyGroup>,
    pub unknown_currency_ids: Vec<String>,
    pub unknown_quantity_ids: Vec<String>,
    pub unknown_price_ids: Vec<String>,
    pub all_lines_known: bool,
}

/// Recomputed inspection, never trusted cached totals. All sources are retained.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inspection {
    pub fence: Fence,
    pub title: String,
    pub items: Vec<Item>,
    pub quantities: Vec<QuantityGroup>,
    pub list_totals: Totals,
    /// None means no cart prepared; Some(empty) is an explicitly empty draft.
    pub local_draft_cart: Option<Vec<String>>,
    pub cart_totals: Option<Totals>,
    pub limitations: &'static str,
}

fn label(value: &str, max: usize) -> Result<()> {
    if value.is_empty()
        || value.len() > max
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err("invalid exact label (no trimming or inference)".into());
    }
    Ok(())
}

fn id(value: &str) -> Result<()> {
    label(value, 64)?;
    if !value
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"-_.:".contains(&c))
    {
        return Err("IDs must be explicit ASCII identifiers".into());
    }
    Ok(())
}

fn check_scope(scope: &Scope) -> Result<()> {
    if scope.owner_id <= 0 || scope.chat_id <= 0 {
        return Err("invalid owner/chat scope".into());
    }
    Ok(())
}

fn quantities(items: &[Item]) -> Result<Vec<QuantityGroup>> {
    let mut groups: BTreeMap<(&str, &str), QuantityGroup> = BTreeMap::new();
    for item in items {
        let group = groups
            .entry((&item.name, &item.unit))
            .or_insert_with(|| QuantityGroup {
                name: item.name.clone(),
                unit: item.unit.clone(),
                item_ids: vec![],
                known_quantity: None,
                unknown_quantities: 0,
                complete_quantity: None,
            });
        group.item_ids.push(item.id.clone());
        if let Some(quantity) = item.quantity {
            group.known_quantity = Some(
                group
                    .known_quantity
                    .unwrap_or(0)
                    .checked_add(quantity)
                    .ok_or("quantity total overflowed")?,
            );
        } else {
            group.unknown_quantities += 1;
        }
        group.complete_quantity = if group.unknown_quantities == 0 {
            group.known_quantity
        } else {
            None
        };
    }
    Ok(groups.into_values().collect())
}

fn totals<'a>(items: impl Iterator<Item = &'a Item>) -> Result<Totals> {
    let mut currencies: BTreeMap<String, CurrencyGroup> = BTreeMap::new();
    let mut result = Totals {
        currencies: vec![],
        unknown_currency_ids: vec![],
        unknown_quantity_ids: vec![],
        unknown_price_ids: vec![],
        all_lines_known: true,
    };
    for item in items {
        let amount = item.price.as_ref().and_then(|p| p.amount_minor);
        let currency = item.price.as_ref().and_then(|p| p.currency.as_ref());
        if item.quantity.is_none() {
            result.unknown_quantity_ids.push(item.id.clone());
        }
        if amount.is_none() {
            result.unknown_price_ids.push(item.id.clone());
        }
        // Check even a known amount with an unknown currency for overflow.
        let line = match (item.quantity, amount) {
            (Some(q), Some(p)) => Some(q.checked_mul(p).ok_or("line total overflowed")?),
            _ => None,
        };
        if line.is_none() || currency.is_none() {
            result.all_lines_known = false;
        }
        let Some(currency) = currency else {
            result.unknown_currency_ids.push(item.id.clone());
            continue;
        };
        let group = currencies
            .entry(currency.clone())
            .or_insert_with(|| CurrencyGroup {
                currency: currency.clone(),
                item_ids: vec![],
                known_subtotal_minor: None,
                unknown_line_ids: vec![],
                complete_total_minor: None,
            });
        group.item_ids.push(item.id.clone());
        if let Some(line) = line {
            group.known_subtotal_minor = Some(
                group
                    .known_subtotal_minor
                    .unwrap_or(0)
                    .checked_add(line)
                    .ok_or("currency subtotal overflowed")?,
            );
        } else {
            group.unknown_line_ids.push(item.id.clone());
        }
        group.complete_total_minor = if group.unknown_line_ids.is_empty() {
            group.known_subtotal_minor
        } else {
            None
        };
    }
    result.currencies = currencies.into_values().collect();
    Ok(result)
}

impl Draft {
    pub fn build(scope: Scope, input: ListInput, current: &[SourceSnapshot]) -> Result<Self> {
        let draft = Self(StoredDraft {
            version: 1,
            scope,
            revision: 1,
            used_ids: input.items.iter().map(|i| i.id.clone()).collect(),
            list: input,
            cart: None,
        });
        draft.validate(&draft.0.scope, current)?;
        Ok(draft)
    }

    pub fn fence(&self) -> Fence {
        Fence {
            list_id: self.0.list.list_id.clone(),
            revision: self.0.revision,
        }
    }

    fn validate(&self, scope: &Scope, current: &[SourceSnapshot]) -> Result<()> {
        check_scope(scope)?;
        if scope != &self.0.scope {
            return Err("foreign grocery scope".into());
        }
        if self.0.version != 1 || self.0.revision == 0 {
            return Err("unsupported grocery version/revision".into());
        }
        id(&self.0.list.list_id)?;
        label(&self.0.list.title, 120)?;
        if self.0.list.items.len() > MAX_ITEMS || self.0.used_ids.len() > MAX_USED_IDS {
            return Err("grocery item/identity limit exceeded".into());
        }
        let mut used = BTreeSet::new();
        for key in &self.0.used_ids {
            id(key)?;
            if !used.insert(key.as_str()) {
                return Err("duplicate historical item ID".into());
            }
        }
        if current.len() > MAX_ITEMS * 8 {
            return Err("source catalog limit exceeded".into());
        }
        let mut catalog = BTreeMap::new();
        for source in current {
            id(&source.source_id)?;
            if &source.scope != scope || source.revision == 0 || source.text.len() > 65536 {
                return Err("invalid or foreign source snapshot".into());
            }
            if catalog.insert(source.source_id.as_str(), source).is_some() {
                return Err("ambiguous source snapshot".into());
            }
        }
        let mut active = BTreeSet::new();
        for item in &self.0.list.items {
            id(&item.id)?;
            if !used.contains(item.id.as_str()) || !active.insert(item.id.as_str()) {
                return Err("duplicate or unregistered item ID".into());
            }
            label(&item.name, super::MAX_LABEL_BYTES)?;
            label(&item.unit, super::MAX_LABEL_BYTES)?;
            if item.quantity.is_some_and(|q| q < 0) {
                return Err("negative quantity".into());
            }
            if let Some(price) = &item.price {
                if price.unit != item.unit || price.amount_minor.is_some_and(|p| p < 0) {
                    return Err("negative price or mixed price/item unit".into());
                }
                if price
                    .currency
                    .as_ref()
                    .is_some_and(|c| c.len() != 3 || !c.bytes().all(|b| b.is_ascii_uppercase()))
                {
                    return Err("currency must be supplied as three uppercase letters".into());
                }
            }
            if item.sources.is_empty() || item.sources.len() > 8 {
                return Err("each item needs 1–8 explicit source traces".into());
            }
            let mut traces = BTreeSet::new();
            for trace in &item.sources {
                id(&trace.source_id)?;
                if trace.excerpt.trim().is_empty()
                    || trace.excerpt.len() > 4096
                    || !traces.insert((
                        trace.source_id.as_str(),
                        trace.revision,
                        trace.excerpt.as_str(),
                    ))
                {
                    return Err("invalid or duplicate source trace".into());
                }
                let source = catalog
                    .get(trace.source_id.as_str())
                    .ok_or("source not owned or missing")?;
                if trace.revision != source.revision || !source.text.contains(&trace.excerpt) {
                    return Err("stale source revision or changed exact excerpt".into());
                }
            }
        }
        if let Some(cart) = &self.0.cart {
            let mut selected = BTreeSet::new();
            if cart.len() > MAX_ITEMS {
                return Err("cart item limit exceeded".into());
            }
            for key in cart {
                if !active.contains(key.as_str()) || !selected.insert(key.as_str()) {
                    return Err("foreign, removed or duplicate cart item ID".into());
                }
            }
        }
        quantities(&self.0.list.items)?;
        totals(self.0.list.items.iter())?;
        if serde_json::to_vec(&self.0)
            .map_err(|e| e.to_string())?
            .len()
            > MAX_JSON_BYTES
        {
            return Err("grocery artifact byte limit exceeded".into());
        }
        Ok(())
    }

    /// Atomic in-memory edit; failed transitions leave the entire draft intact.
    /// Caller must ALSO compare stored revision transactionally on durable save.
    pub fn edit(
        &mut self,
        scope: &Scope,
        expected: &Fence,
        edit: Edit,
        current: &[SourceSnapshot],
    ) -> Result<()> {
        if expected != &self.fence() {
            return Err("stale revision or foreign list ID".into());
        }
        self.validate(scope, current)?;
        let mut next = self.clone();
        match edit {
            Edit::Rename { title } => next.0.list.title = title,
            Edit::Add { item } => {
                if next.0.used_ids.contains(&item.id) {
                    return Err("item ID already used (including removed items)".into());
                }
                next.0.used_ids.push(item.id.clone());
                next.0.list.items.push(item);
            }
            Edit::Replace { item } => {
                let row = next
                    .0
                    .list
                    .items
                    .iter_mut()
                    .find(|i| i.id == item.id)
                    .ok_or("unknown item ID")?;
                *row = item;
            }
            Edit::Remove { item_id } => {
                let index = next
                    .0
                    .list
                    .items
                    .iter()
                    .position(|i| i.id == item_id)
                    .ok_or("unknown item ID")?;
                next.0.list.items.remove(index);
            }
            Edit::PrepareCart { item_ids } => next.0.cart = Some(item_ids),
            Edit::ClearCart => next.0.cart = None,
        }
        next.0.revision = next
            .0
            .revision
            .checked_add(1)
            .ok_or("revision overflowed")?;
        next.validate(scope, current)?;
        *self = next;
        Ok(())
    }

    pub fn inspect(&self, scope: &Scope, current: &[SourceSnapshot]) -> Result<Inspection> {
        self.validate(scope, current)?;
        let cart_totals = self
            .0
            .cart
            .as_ref()
            .map(|ids| {
                totals(
                    ids.iter()
                        .map(|id| self.0.list.items.iter().find(|i| &i.id == id).unwrap()),
                )
            })
            .transpose()?;
        Ok(Inspection {
            fence: self.fence(),
            title: self.0.list.title.clone(),
            items: self.0.list.items.clone(),
            quantities: quantities(&self.0.list.items)?,
            list_totals: totals(self.0.list.items.iter())?,
            local_draft_cart: self.0.cart.clone(),
            cart_totals,
            limitations: LIMITATIONS,
        })
    }

    pub fn save_json(&self, scope: &Scope, current: &[SourceSnapshot]) -> Result<String> {
        self.validate(scope, current)?;
        serde_json::to_string(&self.0).map_err(|e| e.to_string())
    }

    pub fn reopen_json(scope: &Scope, raw: &str, current: &[SourceSnapshot]) -> Result<Self> {
        if raw.len() > MAX_JSON_BYTES {
            return Err("grocery artifact byte limit exceeded".into());
        }
        let draft =
            Self(serde_json::from_str(raw).map_err(|e| format!("invalid grocery artifact: {e}"))?);
        draft.validate(scope, current)?;
        Ok(draft)
    }

    /// Readable JSON with exact rows, selected IDs, unknowns, totals and traces.
    /// Data only: caller must use the existing reviewed local-file export path.
    pub fn export_json(&self, scope: &Scope, current: &[SourceSnapshot]) -> Result<String> {
        serde_json::to_string_pretty(&self.inspect(scope, current)?).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        Scope {
            owner_id: 7,
            chat_id: 11,
        }
    }

    fn sources() -> Vec<SourceSnapshot> {
        vec![SourceSnapshot {
            scope: scope(),
            source_id: "user-note:1".into(),
            revision: 3,
            text: "Exact supplied grocery/product data. User quantities and observed prices."
                .into(),
        }]
    }

    fn item(
        key: &str,
        name: &str,
        unit: &str,
        quantity: Option<i64>,
        amount: Option<i64>,
        currency: Option<&str>,
    ) -> Item {
        Item {
            id: key.into(),
            name: name.into(),
            unit: unit.into(),
            quantity,
            price: Some(SuppliedPrice {
                amount_minor: amount,
                currency: currency.map(str::to_string),
                unit: unit.into(),
            }),
            sources: vec![SourceTrace {
                source_id: "user-note:1".into(),
                revision: 3,
                excerpt: "Exact supplied grocery/product data.".into(),
            }],
        }
    }

    fn build(items: Vec<Item>) -> Result<Draft> {
        Draft::build(
            scope(),
            ListInput {
                list_id: "weekly:1".into(),
                title: "Supplied groceries".into(),
                items,
            },
            &sources(),
        )
    }

    fn change(draft: &mut Draft, edit: Edit) -> Result<()> {
        draft.edit(&scope(), &draft.fence(), edit, &sources())
    }

    #[test]
    fn create_prepare_edit_save_reopen_inspect_export_preserves_exact_data() {
        let rice = item("rice-a", "Rice", "bag", Some(2), Some(125), Some("USD"));
        let milk = item("milk-b", "Milk", "bottle", None, None, Some("USD"));
        let mut draft = build(vec![rice.clone(), milk.clone()]).unwrap();
        let initial = draft.inspect(&scope(), &sources()).unwrap();
        assert_eq!(initial.items, vec![rice.clone(), milk.clone()]);
        assert_eq!(initial.local_draft_cart, None);
        change(
            &mut draft,
            Edit::PrepareCart {
                item_ids: vec!["rice-a".into(), "milk-b".into()],
            },
        )
        .unwrap();
        let mut edited = rice;
        edited.quantity = Some(3);
        change(
            &mut draft,
            Edit::Replace {
                item: edited.clone(),
            },
        )
        .unwrap();
        let saved = draft.save_json(&scope(), &sources()).unwrap();
        let reopened = Draft::reopen_json(&scope(), &saved, &sources()).unwrap();
        assert_eq!(reopened, draft);
        let view = reopened.inspect(&scope(), &sources()).unwrap();
        assert_eq!(view.fence.revision, 3);
        assert_eq!(view.items, vec![edited, milk]);
        let totals = view.cart_totals.unwrap();
        assert_eq!(totals.currencies[0].known_subtotal_minor, Some(375));
        assert_eq!(totals.currencies[0].complete_total_minor, None);
        assert_eq!(totals.unknown_quantity_ids, vec!["milk-b"]);
        assert_eq!(totals.unknown_price_ids, vec!["milk-b"]);
        let export: serde_json::Value =
            serde_json::from_str(&reopened.export_json(&scope(), &sources()).unwrap()).unwrap();
        assert_eq!(export["items"][0]["sources"][0]["revision"], 3);
        assert_eq!(export["local_draft_cart"][0], "rice-a");
        assert!(
            export["limitations"]
                .as_str()
                .unwrap()
                .contains("not an external merchant cart")
        );
        assert!(export.get("checkout").is_none());
    }

    #[test]
    fn totals_group_currencies_and_retain_each_kind_of_unknown() {
        let draft = build(vec![
            item("usd", "A", "pack", Some(2), Some(300), Some("USD")),
            item("eur", "B", "pack", Some(3), Some(200), Some("EUR")),
            item("unknown-price", "C", "pack", Some(1), None, Some("USD")),
            item("unknown-currency", "D", "pack", Some(1), Some(10), None),
            item("unknown-quantity", "E", "pack", None, Some(10), Some("EUR")),
        ])
        .unwrap();
        let totals = draft.inspect(&scope(), &sources()).unwrap().list_totals;
        assert_eq!(
            totals
                .currencies
                .iter()
                .map(|c| c.currency.as_str())
                .collect::<Vec<_>>(),
            vec!["EUR", "USD"]
        );
        assert_eq!(totals.currencies[0].known_subtotal_minor, Some(600));
        assert_eq!(totals.currencies[1].known_subtotal_minor, Some(600));
        assert!(
            totals
                .currencies
                .iter()
                .all(|c| c.complete_total_minor.is_none())
        );
        assert_eq!(totals.unknown_currency_ids, vec!["unknown-currency"]);
        assert_eq!(totals.unknown_quantity_ids, vec!["unknown-quantity"]);
        assert_eq!(totals.unknown_price_ids, vec!["unknown-price"]);
        assert!(!totals.all_lines_known);
    }

    #[test]
    fn unknown_only_is_not_zero_and_explicit_zero_is_known() {
        let mut unknown = item("a", "A", "g", None, None, Some("USD"));
        let view = build(vec![unknown.clone()])
            .unwrap()
            .inspect(&scope(), &sources())
            .unwrap();
        assert_eq!(view.list_totals.currencies[0].known_subtotal_minor, None);
        assert_eq!(view.quantities[0].known_quantity, None);
        unknown.quantity = Some(0);
        unknown.price.as_mut().unwrap().amount_minor = Some(0);
        let view = build(vec![unknown.clone()])
            .unwrap()
            .inspect(&scope(), &sources())
            .unwrap();
        assert_eq!(view.list_totals.currencies[0].complete_total_minor, Some(0));
        assert_eq!(view.quantities[0].complete_quantity, Some(0));
        assert!(view.list_totals.all_lines_known);
        unknown.price = None;
        let totals = build(vec![unknown])
            .unwrap()
            .inspect(&scope(), &sources())
            .unwrap()
            .list_totals;
        assert_eq!(totals.unknown_price_ids, vec!["a"]);
        assert_eq!(totals.unknown_currency_ids, vec!["a"]);
        assert!(totals.currencies.is_empty());
    }

    #[test]
    fn exact_name_units_remain_separate_and_partial_quantities_stay_unknown() {
        let draft = build(vec![
            item("g1", "Rice", "g", Some(4), None, None),
            item("g2", "Rice", "g", None, None, None),
            item("kg", "Rice", "kg", Some(1), None, None),
            item("case", "rice", "g", Some(2), None, None),
        ])
        .unwrap();
        let groups = draft.inspect(&scope(), &sources()).unwrap().quantities;
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].item_ids, vec!["g1", "g2"]);
        assert_eq!(groups[0].known_quantity, Some(4));
        assert_eq!(groups[0].complete_quantity, None);
        assert_eq!(groups[1].unit, "kg");
        assert_eq!(groups[1].complete_quantity, Some(1));
        let mut bad = item("bad", "Rice", "kg", Some(1), Some(2), Some("USD"));
        bad.price.as_mut().unwrap().unit = "g".into();
        assert!(build(vec![bad]).unwrap_err().contains("mixed"));
    }

    #[test]
    fn stale_foreign_and_ambiguous_sources_fail_closed() {
        let mut draft = build(vec![item("a", "A", "g", Some(1), None, None)]).unwrap();
        let original = draft.clone();
        let mut stale = sources();
        stale[0].revision += 1;
        assert!(draft.inspect(&scope(), &stale).is_err());
        assert!(draft.save_json(&scope(), &stale).is_err());
        assert!(draft.export_json(&scope(), &stale).is_err());
        assert!(
            draft
                .edit(&scope(), &draft.fence(), Edit::ClearCart, &stale)
                .is_err()
        );
        let saved = draft.save_json(&scope(), &sources()).unwrap();
        assert!(Draft::reopen_json(&scope(), &saved, &stale).is_err());
        stale[0].revision = 3;
        stale[0].text = "Changed source content".into();
        assert!(draft.inspect(&scope(), &stale).is_err());
        stale = sources();
        stale[0].scope.owner_id += 1;
        assert!(draft.inspect(&scope(), &stale).is_err());
        assert!(draft.inspect(&scope(), &[]).is_err());
        let mut duplicate = sources();
        duplicate.push(duplicate[0].clone());
        assert!(draft.inspect(&scope(), &duplicate).is_err());
        let foreign = Scope {
            owner_id: 8,
            chat_id: 11,
        };
        assert!(draft.inspect(&foreign, &sources()).is_err());
        assert!(Draft::reopen_json(&foreign, &saved, &sources()).is_err());
        assert_eq!(draft, original);
    }

    #[test]
    fn stale_fence_foreign_identity_and_invalid_cart_edits_are_atomic() {
        let mut draft = build(vec![item("a", "A", "g", Some(1), None, None)]).unwrap();
        let stale = draft.fence();
        change(
            &mut draft,
            Edit::Rename {
                title: "Edited".into(),
            },
        )
        .unwrap();
        let original = draft.clone();
        assert!(
            draft
                .edit(&scope(), &stale, Edit::ClearCart, &sources())
                .is_err()
        );
        let mut foreign = draft.fence();
        foreign.list_id = "other-list".into();
        assert!(
            draft
                .edit(&scope(), &foreign, Edit::ClearCart, &sources())
                .is_err()
        );
        for ids in [vec!["foreign".into()], vec!["a".into(), "a".into()]] {
            assert!(change(&mut draft, Edit::PrepareCart { item_ids: ids }).is_err());
        }
        assert_eq!(draft, original);
        change(
            &mut draft,
            Edit::PrepareCart {
                item_ids: vec!["a".into()],
            },
        )
        .unwrap();
        let selected = draft.clone();
        assert!(
            change(
                &mut draft,
                Edit::Remove {
                    item_id: "a".into()
                }
            )
            .is_err()
        );
        assert_eq!(draft, selected);
        change(&mut draft, Edit::PrepareCart { item_ids: vec![] }).unwrap();
        assert!(
            draft
                .inspect(&scope(), &sources())
                .unwrap()
                .cart_totals
                .unwrap()
                .all_lines_known
        );
        change(&mut draft, Edit::ClearCart).unwrap();
        assert!(
            draft
                .inspect(&scope(), &sources())
                .unwrap()
                .cart_totals
                .is_none()
        );
    }

    #[test]
    fn add_remove_and_tombstones_keep_stable_item_ids() {
        let row = item("a", "A", "g", Some(1), None, None);
        let mut draft = build(vec![]).unwrap();
        change(&mut draft, Edit::Add { item: row.clone() }).unwrap();
        assert!(change(&mut draft, Edit::Add { item: row.clone() }).is_err());
        change(
            &mut draft,
            Edit::Remove {
                item_id: "a".into(),
            },
        )
        .unwrap();
        let saved = draft.save_json(&scope(), &sources()).unwrap();
        let mut reopened = Draft::reopen_json(&scope(), &saved, &sources()).unwrap();
        assert!(change(&mut reopened, Edit::Add { item: row.clone() }).is_err());
        assert!(change(&mut reopened, Edit::Replace { item: row }).is_err());
        assert!(
            change(
                &mut reopened,
                Edit::Remove {
                    item_id: "missing".into()
                }
            )
            .is_err()
        );
        assert!(
            reopened
                .inspect(&scope(), &sources())
                .unwrap()
                .items
                .is_empty()
        );
    }

    #[test]
    fn checked_line_currency_quantity_and_revision_overflow() {
        assert!(
            build(vec![item(
                "a",
                "A",
                "g",
                Some(2),
                Some(i64::MAX),
                Some("USD")
            )])
            .unwrap_err()
            .contains("line total")
        );
        assert!(build(vec![item("a", "A", "g", Some(2), Some(i64::MAX), None)]).is_err());
        assert!(
            build(vec![
                item("a", "A", "g", Some(1), Some(i64::MAX), Some("USD")),
                item("b", "B", "g", Some(1), Some(1), Some("USD")),
            ])
            .unwrap_err()
            .contains("currency subtotal")
        );
        assert!(
            build(vec![
                item("a", "A", "g", Some(i64::MAX), None, None),
                item("b", "A", "g", Some(1), None, None),
            ])
            .unwrap_err()
            .contains("quantity total")
        );
        // Different currencies are never summed together.
        assert!(
            build(vec![
                item("a", "A", "g", Some(1), Some(i64::MAX), Some("USD")),
                item("b", "B", "g", Some(1), Some(i64::MAX), Some("EUR")),
            ])
            .is_ok()
        );
        let mut draft = build(vec![item("a", "A", "g", Some(1), None, None)]).unwrap();
        draft.0.revision = u64::MAX;
        let original = draft.clone();
        assert!(
            change(&mut draft, Edit::ClearCart)
                .unwrap_err()
                .contains("revision overflowed")
        );
        assert_eq!(draft, original);
    }

    #[test]
    fn overflow_edit_does_not_change_prepared_cart_or_list() {
        let mut draft = build(vec![item("a", "A", "g", Some(1), Some(2), Some("USD"))]).unwrap();
        change(
            &mut draft,
            Edit::PrepareCart {
                item_ids: vec!["a".into()],
            },
        )
        .unwrap();
        let original = draft.clone();
        let bad = item("a", "A", "g", Some(i64::MAX), Some(2), Some("USD"));
        assert!(change(&mut draft, Edit::Replace { item: bad }).is_err());
        assert_eq!(draft, original);
    }

    #[test]
    fn rejects_invalid_data_and_unbounded_or_untrusted_saved_fields() {
        let row = item("a", "A", "g", Some(1), Some(2), Some("USD"));
        let mut bad_rows = vec![];
        let mut bad = row.clone();
        bad.quantity = Some(-1);
        bad_rows.push(bad);
        let mut bad = row.clone();
        bad.price.as_mut().unwrap().amount_minor = Some(-1);
        bad_rows.push(bad);
        let mut bad = row.clone();
        bad.price.as_mut().unwrap().currency = Some("usd".into());
        bad_rows.push(bad);
        let mut bad = row.clone();
        bad.name = " A ".into();
        bad_rows.push(bad);
        let mut bad = row.clone();
        bad.unit.clear();
        bad_rows.push(bad);
        let mut bad = row.clone();
        bad.sources.clear();
        bad_rows.push(bad);
        let mut bad = row.clone();
        bad.sources[0].excerpt = "not supplied".into();
        bad_rows.push(bad);
        let mut bad = row.clone();
        bad.id = "not an ID".into();
        bad_rows.push(bad);
        for bad in bad_rows {
            assert!(build(vec![bad]).is_err());
        }
        assert!(build(vec![row.clone(), row.clone()]).is_err());
        assert!(
            build(
                (0..=MAX_ITEMS)
                    .map(|i| {
                        let mut x = row.clone();
                        x.id = format!("item-{i}");
                        x
                    })
                    .collect()
            )
            .is_err()
        );
        let draft = build(vec![row]).unwrap();
        let saved = draft.save_json(&scope(), &sources()).unwrap();
        let value: serde_json::Value = serde_json::from_str(&saved).unwrap();
        for (key, changed) in [
            ("version", serde_json::json!(2)),
            ("revision", serde_json::json!(0)),
            ("cart", serde_json::json!(["foreign"])),
            ("used_ids", serde_json::json!([])),
            ("checkout", serde_json::json!(true)),
            ("totals", serde_json::json!({"USD": 0})),
        ] {
            let mut invalid = value.clone();
            invalid[key] = changed;
            assert!(Draft::reopen_json(&scope(), &invalid.to_string(), &sources()).is_err());
        }
        assert!(Draft::reopen_json(&scope(), &" ".repeat(MAX_JSON_BYTES + 1), &sources()).is_err());
    }
}
