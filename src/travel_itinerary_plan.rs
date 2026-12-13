//! SR-210: editable user-supplied itineraries, with no I/O or tool authority.
//!
//! Lead integration: resolve CURRENT owned, unarchived bot/chat scope; load the
//! complete single-ID history from domain_revision_store. `Review::prepare`
//! produces the exact candidate and inspection for the existing review panel.
//! In the save transaction re-resolve ownership/history and call `accept` with
//! current inputs, then append its canonical `save_json` with the store's exact
//! expected Record. A Review is consumed and expires after five minutes. The
//! caller must clear it on cancel/navigation and commit append atomically.
//! `reopen_json` checks content/scope, not ownership or latest-head authority.
//! `export_json` returns text only: use the existing reviewed local file export.
//! Domain kind/migration/native controls are intentionally owned by the lead.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;
pub const MAX_ITEMS: usize = 40;
pub const MAX_REVISIONS: usize = 32;
pub const MAX_JSON_BYTES: usize = 128 * 1024;
pub const LIMITATIONS: &str = "UNCONFIRMED LOCAL ITINERARY — supplied activities and integer minor-unit costs only. Civil date / exact clock-basis groups are ordered locally; no global timeline, timezone validation or conversion. Missing times and costs remain unknown. Overlap checks use same-day same-basis half-open intervals only; no overlap does not prove travel feasibility. No flight/hotel booking, reservation confirmation, routing, availability, live prices or external research.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub owner_id: i64,
    pub chat_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalClock {
    /// Exact supplied timezone/clock label. Never interpreted as an IANA zone.
    pub basis: String,
    /// Canonical HH:MM. A start alone is allowed; its duration stays unknown.
    pub start: String,
    /// Optional same-day HH:MM, strictly after start; no overnight inference.
    pub end: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Stable local identity: editing or sorting must retain this value.
    pub id: String,
    pub date: String,
    pub place: String,
    pub activity: String,
    pub clock: Option<LocalClock>,
    pub cost_minor: Option<i64>,
    /// Exact uppercase three-letter label; no decimal scale is inferred.
    pub currency: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub title: String,
    /// Original editable order is retained. Inspection supplies a sorted copy.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Add(Item),
    Replace(Item),
    Remove(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedItinerary {
    pub scope: Scope,
    pub id: i64,
    pub revision: u64,
    pub draft: Draft,
    /// Fixed warning travels with persisted and exported data.
    pub limitations: String,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CurrencyTotal {
    pub currency: String,
    pub known_minor: i64,
    pub known_items: usize,
    pub unknown_items: usize,
    /// None when any amount in this currency is unknown; never an all-currency total.
    pub complete_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inspection {
    pub limitations: String,
    /// Date, basis, start (unknown clocks last), stable ID. No UTC ordering claim.
    pub ordered_items: Vec<Item>,
    pub currency_totals: Vec<CurrencyTotal>,
    pub unassigned_currency_items: usize,
    pub unknown_cost_items: usize,
    pub unknown_clock_items: usize,
    pub unknown_end_items: usize,
    /// Deterministic stable-ID pairs; touching endpoints do not overlap.
    pub overlaps: Vec<(String, String)>,
    pub compared_pairs: usize,
    pub unassessed_same_day_pairs: usize,
    pub unassessed_cross_day_pairs: usize,
}

fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= max && !s.chars().any(char::is_control)
}
fn scope_ok(s: &Scope) -> bool {
    s.owner_id >= 0 && s.chat_id >= 0
}
fn item_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}
fn date(s: &str) -> bool {
    s.parse::<jiff::civil::Date>()
        .is_ok_and(|d| (1970..=2100).contains(&d.year()) && d.to_string() == s)
}
fn clock(s: &str) -> Option<u16> {
    let b = s.as_bytes();
    if b.len() != 5 || b[2] != b':' || ![b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let h = u16::from(b[0] - b'0') * 10 + u16::from(b[1] - b'0');
    let m = u16::from(b[3] - b'0') * 10 + u16::from(b[4] - b'0');
    (h < 24 && m < 60).then_some(h * 60 + m)
}
fn interval(i: &Item) -> Option<(u16, u16)> {
    let c = i.clock.as_ref()?;
    Some((clock(&c.start)?, clock(c.end.as_deref()?)?))
}

impl Draft {
    /// Atomic typed edit: failed validation leaves the original draft intact.
    /// Removed IDs are also checked against saved history at review time.
    pub fn edit(&mut self, edit: Edit) -> Result<()> {
        let mut next = self.clone();
        match edit {
            Edit::Add(item) => {
                if next.items.iter().any(|i| i.id == item.id) {
                    return Err("item ID already exists".into());
                }
                next.items.push(item);
            }
            Edit::Replace(item) => {
                let old = next
                    .items
                    .iter_mut()
                    .find(|i| i.id == item.id)
                    .ok_or("item ID does not exist")?;
                *old = item;
            }
            Edit::Remove(id) => {
                let index = next
                    .items
                    .iter()
                    .position(|i| i.id == id)
                    .ok_or("item ID does not exist")?;
                next.items.remove(index);
            }
        }
        next.inspect()?;
        *self = next;
        Ok(())
    }

    pub fn inspect(&self) -> Result<Inspection> {
        // Empty drafts are valid so the final item can be explicitly removed.
        if !label(&self.title, 120) || self.items.len() > MAX_ITEMS {
            return Err("invalid title or itinerary item count".into());
        }
        let mut seen = BTreeSet::new();
        let mut totals: BTreeMap<String, CurrencyTotal> = BTreeMap::new();
        let mut out = Inspection {
            limitations: LIMITATIONS.into(),
            ordered_items: self.items.clone(),
            currency_totals: vec![],
            unassigned_currency_items: 0,
            unknown_cost_items: 0,
            unknown_clock_items: 0,
            unknown_end_items: 0,
            overlaps: vec![],
            compared_pairs: 0,
            unassessed_same_day_pairs: 0,
            unassessed_cross_day_pairs: 0,
        };
        for i in &self.items {
            if !item_id(&i.id)
                || !seen.insert(&i.id)
                || !date(&i.date)
                || !label(&i.place, 120)
                || !label(&i.activity, 300)
                || i.cost_minor.is_some_and(|n| n < 0 || i.currency.is_none())
                || i.currency
                    .as_ref()
                    .is_some_and(|c| c.len() != 3 || !c.bytes().all(|b| b.is_ascii_uppercase()))
            {
                return Err(
                    "invalid item ID, date, place, activity or supplied cost/currency".into(),
                );
            }
            if let Some(c) = &i.clock {
                let start = clock(&c.start).ok_or("invalid local start clock")?;
                if !label(&c.basis, 80)
                    || c.end
                        .as_ref()
                        .is_some_and(|e| clock(e).is_none_or(|e| e <= start))
                {
                    return Err("invalid local clock basis or same-day interval".into());
                }
                out.unknown_end_items += usize::from(c.end.is_none());
            } else {
                out.unknown_clock_items += 1;
                out.unknown_end_items += 1;
            }
            out.unknown_cost_items += usize::from(i.cost_minor.is_none());
            if let Some(c) = &i.currency {
                let t = totals.entry(c.clone()).or_insert(CurrencyTotal {
                    currency: c.clone(),
                    known_minor: 0,
                    known_items: 0,
                    unknown_items: 0,
                    complete_minor: None,
                });
                if let Some(n) = i.cost_minor {
                    t.known_minor = t
                        .known_minor
                        .checked_add(n)
                        .ok_or("currency subtotal overflow")?;
                    t.known_items += 1;
                } else {
                    t.unknown_items += 1;
                }
            } else {
                out.unassigned_currency_items += 1;
            }
        }
        out.ordered_items.sort_by(|a, b| {
            (
                &a.date,
                a.clock.is_none(),
                a.clock.as_ref().map(|c| &c.basis),
                a.clock.as_ref().map(|c| &c.start),
                &a.id,
            )
                .cmp(&(
                    &b.date,
                    b.clock.is_none(),
                    b.clock.as_ref().map(|c| &c.basis),
                    b.clock.as_ref().map(|c| &c.start),
                    &b.id,
                ))
        });
        for (index, a) in out.ordered_items.iter().enumerate() {
            for b in out.ordered_items.iter().skip(index + 1) {
                if a.date != b.date {
                    out.unassessed_cross_day_pairs += 1;
                    continue;
                }
                match (interval(a), interval(b)) {
                    (Some((sa, ea)), Some((sb, eb)))
                        if a.clock.as_ref().map(|c| &c.basis)
                            == b.clock.as_ref().map(|c| &c.basis) =>
                    {
                        out.compared_pairs += 1;
                        if sa < eb && sb < ea {
                            out.overlaps.push((a.id.clone(), b.id.clone()));
                        }
                    }
                    _ => out.unassessed_same_day_pairs += 1,
                }
            }
        }
        out.currency_totals = totals
            .into_values()
            .map(|mut t| {
                t.complete_minor = (t.unknown_items == 0).then_some(t.known_minor);
                t
            })
            .collect();
        Ok(out)
    }
}

fn digest(s: &SavedItinerary) -> Result<String> {
    Ok(crate::library::digest(
        &serde_json::to_vec(&("local-itinerary-v1", &s.scope, s.id, s.revision, &s.draft))
            .map_err(|e| e.to_string())?,
    ))
}
impl SavedItinerary {
    pub fn inspect(&self, scope: &Scope) -> Result<Inspection> {
        if !scope_ok(scope)
            || self.scope != *scope
            || self.id <= 0
            || self.revision == 0
            || self.revision > MAX_REVISIONS as u64
            || self.limitations != LIMITATIONS
            || self.digest != digest(self)?
        {
            return Err("foreign, invalid or changed itinerary".into());
        }
        self.draft.inspect()
    }
    /// Canonical store payload, not a durable write or export authorization.
    pub fn save_json(&self, scope: &Scope) -> Result<String> {
        self.inspect(scope)?;
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if raw.len() > MAX_JSON_BYTES {
            return Err("itinerary payload too large".into());
        }
        Ok(raw)
    }
    pub fn reopen_json(scope: &Scope, raw: &str) -> Result<Self> {
        if raw.len() > MAX_JSON_BYTES {
            return Err("itinerary payload too large".into());
        }
        let saved: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        saved.inspect(scope)?;
        Ok(saved)
    }
    /// The validated original data retains every ID and unknown; inspection is reproducible.
    pub fn export_json(&self, scope: &Scope) -> Result<String> {
        self.inspect(scope)?;
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }
}

fn candidate(
    scope: &Scope,
    id: i64,
    history: &[SavedItinerary],
    expected: Option<&SavedItinerary>,
    draft: &Draft,
) -> Result<SavedItinerary> {
    if !scope_ok(scope) || id <= 0 || history.len() >= MAX_REVISIONS {
        return Err("invalid scope/identity or history limit reached".into());
    }
    draft.inspect()?;
    let mut used = BTreeSet::new();
    let mut previous = BTreeSet::new();
    for (n, old) in history.iter().enumerate() {
        old.inspect(scope)?;
        if old.id != id || old.revision != n as u64 + 1 {
            return Err("incomplete or foreign itinerary history".into());
        }
        let ids: BTreeSet<_> = old.draft.items.iter().map(|i| i.id.clone()).collect();
        if ids
            .iter()
            .any(|id| used.contains(id) && !previous.contains(id))
        {
            return Err("retired item ID reused".into());
        }
        used.extend(ids.iter().cloned());
        previous = ids;
    }
    if history.last() != expected {
        return Err("stale itinerary edit; reopen current revision".into());
    }
    if draft
        .items
        .iter()
        .any(|i| used.contains(&i.id) && !previous.contains(&i.id))
    {
        return Err("retired item ID reused".into());
    }
    let mut saved = SavedItinerary {
        scope: scope.clone(),
        id,
        revision: history.len() as u64 + 1,
        draft: draft.clone(),
        limitations: LIMITATIONS.into(),
        digest: String::new(),
    };
    saved.digest = digest(&saved)?;
    saved.save_json(scope)?;
    Ok(saved)
}

/// Inert exact review. Does not establish ownership; the adapter must do that.
#[derive(Debug)]
pub struct Review {
    scope: Scope,
    id: i64,
    history: Vec<SavedItinerary>,
    expected: Option<SavedItinerary>,
    draft: Draft,
    saved: SavedItinerary,
    expires: Instant,
}
impl Review {
    pub fn prepare(
        scope: &Scope,
        id: i64,
        history: &[SavedItinerary],
        expected: Option<&SavedItinerary>,
        draft: &Draft,
    ) -> Result<Self> {
        let saved = candidate(scope, id, history, expected, draft)?;
        Ok(Self {
            scope: scope.clone(),
            id,
            history: history.to_vec(),
            expected: expected.cloned(),
            draft: draft.clone(),
            saved,
            expires: Instant::now() + Duration::from_secs(300),
        })
    }
    pub fn inspection(&self) -> Result<Inspection> {
        self.saved.inspect(&self.scope)
    }
    pub fn display_json(&self) -> Result<String> {
        self.saved.export_json(&self.scope)
    }
    /// Consumes this review even on failure. Current scope/history/input must be
    /// read from the native state and trusted store, not copied from this review.
    pub fn accept(
        self,
        scope: &Scope,
        id: i64,
        history: &[SavedItinerary],
        expected: Option<&SavedItinerary>,
        draft: &Draft,
    ) -> Result<SavedItinerary> {
        if Instant::now() >= self.expires
            || self.scope != *scope
            || self.id != id
            || self.history != history
            || self.expected.as_ref() != expected
            || self.draft != *draft
        {
            return Err("expired, changed, stale or foreign itinerary review".into());
        }
        let saved = candidate(scope, id, history, expected, draft)?;
        if saved != self.saved {
            return Err("itinerary review changed".into());
        }
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scope() -> Scope {
        Scope {
            owner_id: 1,
            chat_id: 2,
        }
    }
    fn item(id: &str, start: &str, end: Option<&str>) -> Item {
        Item {
            id: id.into(),
            date: "2028-02-29".into(),
            place: "Québec".into(),
            activity: "Visit museum".into(),
            clock: Some(LocalClock {
                basis: "Québec local clock".into(),
                start: start.into(),
                end: end.map(str::to_owned),
            }),
            cost_minor: None,
            currency: None,
        }
    }
    fn draft() -> Draft {
        Draft {
            title: "Supplied itinerary".into(),
            items: vec![item("museum", "10:00", Some("11:00"))],
        }
    }
    fn save(history: &[SavedItinerary], d: &Draft) -> SavedItinerary {
        Review::prepare(&scope(), 7, history, history.last(), d)
            .unwrap()
            .accept(&scope(), 7, history, history.last(), d)
            .unwrap()
    }

    #[test]
    fn create_edit_save_reopen_export_preserves_identity_and_unknowns() {
        let mut d = draft();
        let first = save(&[], &d);
        let raw = first.save_json(&scope()).unwrap();
        let reopened = SavedItinerary::reopen_json(&scope(), &raw).unwrap();
        assert_eq!(first, reopened);
        let mut changed = reopened.draft.items[0].clone();
        changed.activity = "Visit different museum".into();
        changed.cost_minor = Some(0);
        changed.currency = Some("CAD".into());
        d.edit(Edit::Replace(changed.clone())).unwrap();
        let next = save(std::slice::from_ref(&reopened), &d);
        assert_eq!(next.revision, 2);
        assert_eq!(next.draft.items[0].id, "museum");
        assert_eq!(next.draft.items[0], changed);
        assert_ne!(next.digest, first.digest);
        assert_eq!(first.draft.items[0].cost_minor, None);
        let export = next.export_json(&scope()).unwrap();
        assert_eq!(
            SavedItinerary::reopen_json(&scope(), &export).unwrap(),
            next
        );
        assert!(export.contains("Visit different museum"));
        assert!(export.contains("UNCONFIRMED LOCAL ITINERARY"));
        let view = next.inspect(&scope()).unwrap();
        assert_eq!(view.currency_totals[0].complete_minor, Some(0));
        assert_eq!(view.unknown_cost_items, 0);
    }

    #[test]
    fn chronology_is_local_date_basis_start_then_stable_id_and_keeps_edit_order() {
        let mut d = draft();
        let mut early_day = item("prior", "23:00", None);
        early_day.date = "2028-02-28".into();
        let mut unknown = item("unknown", "10:00", None);
        unknown.clock = None;
        let mut other_basis = item("other", "08:00", None);
        other_basis.clock.as_mut().unwrap().basis = "Z supplied clock".into();
        d.items = vec![
            unknown,
            other_basis,
            item("z", "10:00", None),
            item("late", "12:00", None),
            early_day,
            item("a", "10:00", None),
        ];
        let view = d.inspect().unwrap();
        assert_eq!(
            view.ordered_items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            ["prior", "a", "z", "late", "other", "unknown"]
        );
        assert_eq!(d.items[0].id, "unknown");
        d.items.reverse();
        assert_eq!(d.inspect().unwrap(), view);
    }

    #[test]
    fn overlaps_touching_unknown_durations_different_bases_and_days() {
        let mut d = draft();
        let mut foreign_clock = item("other", "10:00", Some("10:45"));
        foreign_clock.clock.as_mut().unwrap().basis = "Different local clock".into();
        let mut unknown = item("unknown", "10:00", None);
        unknown.clock = None;
        let mut tomorrow = item("tomorrow", "10:00", Some("11:00"));
        tomorrow.date = "2028-03-01".into();
        d.items.extend([
            item("overlap", "10:30", Some("11:00")),
            item("touch", "11:00", Some("12:00")),
            item("point", "10:30", None),
            foreign_clock,
            unknown,
            tomorrow,
        ]);
        let v = d.inspect().unwrap();
        assert_eq!(v.overlaps, vec![("museum".into(), "overlap".into())]);
        assert_eq!(v.compared_pairs, 3);
        assert_eq!(v.unassessed_same_day_pairs, 12);
        assert_eq!(v.unassessed_cross_day_pairs, 6);
        assert_eq!(v.unknown_clock_items, 1);
        assert_eq!(v.unknown_end_items, 2);
    }

    #[test]
    fn costs_keep_unknowns_separate_and_only_sum_compatible_currencies() {
        let mut d = draft();
        d.items = (0..5)
            .map(|n| item(&n.to_string(), "10:00", None))
            .collect();
        d.items[0].cost_minor = Some(25);
        d.items[0].currency = Some("CAD".into());
        d.items[1].currency = Some("CAD".into());
        d.items[2].cost_minor = Some(90);
        d.items[2].currency = Some("USD".into());
        d.items[3].currency = Some("JPY".into());
        let v = d.inspect().unwrap();
        assert_eq!(v.unknown_cost_items, 3);
        assert_eq!(v.unassigned_currency_items, 1);
        assert_eq!(
            v.currency_totals,
            vec![
                CurrencyTotal {
                    currency: "CAD".into(),
                    known_minor: 25,
                    known_items: 1,
                    unknown_items: 1,
                    complete_minor: None
                },
                CurrencyTotal {
                    currency: "JPY".into(),
                    known_minor: 0,
                    known_items: 0,
                    unknown_items: 1,
                    complete_minor: None
                },
                CurrencyTotal {
                    currency: "USD".into(),
                    known_minor: 90,
                    known_items: 1,
                    unknown_items: 0,
                    complete_minor: Some(90)
                },
            ]
        );
        d.items[0].cost_minor = Some(i64::MAX);
        d.items[1].cost_minor = Some(1);
        assert!(d.inspect().is_err());
        assert!(Review::prepare(&scope(), 7, &[], None, &d).is_err());
        d.items[1].currency = Some("USD".into());
        assert!(d.inspect().is_ok());
    }

    #[test]
    fn rejects_invalid_dates_clocks_labels_costs_and_duplicate_ids_atomically() {
        for value in [
            "2027-02-29",
            "2028-02-30",
            "2028-2-29",
            "1969-12-31",
            "2101-01-01",
            "tomorrow",
        ] {
            let mut d = draft();
            d.items[0].date = value.into();
            assert!(d.inspect().is_err(), "accepted {value}");
        }
        for value in ["24:00", "09:60", "9:00", "09:00:00", "aa:bb", "１２:００"] {
            let mut d = draft();
            d.items[0].clock.as_mut().unwrap().start = value.into();
            assert!(d.inspect().is_err(), "accepted {value}");
        }
        for value in ["10:00", "09:59", "24:00"] {
            let mut d = draft();
            d.items[0].clock.as_mut().unwrap().end = Some(value.into());
            assert!(d.inspect().is_err());
        }
        let original = draft();
        let mut d = original.clone();
        let mut bad = d.items[0].clone();
        bad.clock.as_mut().unwrap().basis = " ".into();
        assert!(d.edit(Edit::Replace(bad)).is_err());
        assert_eq!(d, original);
        assert!(d.edit(Edit::Add(d.items[0].clone())).is_err());
        assert_eq!(d, original);
        assert!(d.edit(Edit::Remove("absent".into())).is_err());
        for currency in [None, Some("usd"), Some("US"), Some(" USD")] {
            let mut d = draft();
            d.items[0].cost_minor = Some(5);
            d.items[0].currency = currency.map(str::to_owned);
            assert!(d.inspect().is_err());
        }
        let mut d = draft();
        d.items[0].cost_minor = Some(-1);
        d.items[0].currency = Some("CAD".into());
        assert!(d.inspect().is_err());
        let mut d = draft();
        d.items.push(d.items[0].clone());
        assert!(d.inspect().is_err());
        let mut d = draft();
        d.items[0].id = "bad id".into();
        assert!(d.inspect().is_err());
        let mut d = draft();
        d.items = (0..=MAX_ITEMS)
            .map(|n| item(&n.to_string(), "10:00", None))
            .collect();
        assert!(d.inspect().is_err());
    }

    #[test]
    fn review_rejects_changed_input_stale_heads_foreign_scope_expiry_and_history() {
        let d = draft();
        let first = save(&[], &d);
        let h = vec![first.clone()];
        let mut changed = d.clone();
        changed.title = "Changed".into();
        let review = || Review::prepare(&scope(), 7, &h, Some(&first), &d).unwrap();
        assert!(
            review()
                .accept(&scope(), 7, &h, Some(&first), &changed)
                .is_err()
        );
        assert!(review().accept(&scope(), 8, &h, Some(&first), &d).is_err());
        for foreign in [
            Scope {
                owner_id: 2,
                ..scope()
            },
            Scope {
                chat_id: 3,
                ..scope()
            },
        ] {
            assert!(review().accept(&foreign, 7, &h, Some(&first), &d).is_err());
            assert!(
                SavedItinerary::reopen_json(&foreign, &first.save_json(&scope()).unwrap()).is_err()
            );
        }
        let second = save(&h, &changed);
        let newer = vec![first.clone(), second.clone()];
        assert!(
            review()
                .accept(&scope(), 7, &newer, Some(&second), &d)
                .is_err()
        );
        assert!(Review::prepare(&scope(), 7, &newer, Some(&first), &d).is_err());
        assert!(Review::prepare(&scope(), 7, &[second], None, &d).is_err());
        assert!(Review::prepare(&scope(), 8, &h, Some(&first), &d).is_err());
        let mut expired = review();
        expired.expires = Instant::now();
        assert!(expired.accept(&scope(), 7, &h, Some(&first), &d).is_err());
        let mut corrupt = first.clone();
        corrupt.draft.title = "Tampered".into();
        assert!(
            SavedItinerary::reopen_json(&scope(), &serde_json::to_string(&corrupt).unwrap())
                .is_err()
        );
        let raw = first.save_json(&scope()).unwrap();
        let mut extra: serde_json::Value = serde_json::from_str(&raw).unwrap();
        extra["booking"] = true.into();
        assert!(SavedItinerary::reopen_json(&scope(), &extra.to_string()).is_err());
        assert!(SavedItinerary::reopen_json(&scope(), &" ".repeat(MAX_JSON_BYTES + 1)).is_err());
    }

    #[test]
    fn removal_empty_plan_retired_id_and_bounded_revision_history() {
        let mut d = draft();
        let first = save(&[], &d);
        d.edit(Edit::Remove("museum".into())).unwrap();
        let second = save(std::slice::from_ref(&first), &d);
        assert!(second.inspect(&scope()).unwrap().ordered_items.is_empty());
        let mut h = vec![first, second];
        assert!(Review::prepare(&scope(), 7, &h, h.last(), &draft()).is_err());
        d.edit(Edit::Add(item("new-museum", "10:00", None)))
            .unwrap();
        h.push(save(&h, &d));
        while h.len() < MAX_REVISIONS {
            h.push(save(&h, &d));
        }
        assert_eq!(h.last().unwrap().revision, 32);
        assert!(Review::prepare(&scope(), 7, &h, h.last(), &d).is_err());
    }
}
