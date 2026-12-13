//! SR-190: local product price and specification comparison from
//! explicitly supplied offers.
//!
//! Given supplied, timestamped offers for one product key, this module
//! ranks usable offers by checked total cost (price + known shipping)
//! and only names a cheapest offer when every ranked offer carries an
//! identical specification set, is in stock, fresh, same-currency, and
//! free of contradictory duplicate facts. Unknown shipping/stock, stale
//! or future observations, invalid public fields, and overflow fail
//! closed into explicit exclusions instead of a guessed verdict.
//!
//! It never fetches a live price, contacts a merchant, prepares a cart,
//! or purchases anything. SR-190 remains Partial: no live catalog,
//! normalization across merchants, UI wiring, or independent acceptance
//! is claimed.

use std::collections::BTreeMap;

pub const MAX_OFFERS: usize = 256;
pub const MAX_SPECS: usize = 64;
pub const MAX_LABEL_BYTES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Money {
    pub minor: i64,
    pub currency: [u8; 3],
}

impl Money {
    fn currency_valid(&self) -> bool {
        self.currency.iter().all(|b| b.is_ascii_uppercase())
    }
    fn price_valid(&self) -> bool {
        self.minor > 0 && self.currency_valid()
    }
    fn shipping_valid(&self) -> bool {
        self.minor >= 0 && self.currency_valid()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub merchant: String,
    pub product_key: String,
    pub price: Money,
    /// `None` means shipping is unknown, never assumed free.
    pub shipping: Option<Money>,
    pub specs: Vec<Spec>,
    pub observed_at: i64,
    /// `None` means availability is unknown, never assumed in stock.
    pub in_stock: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComparisonRequest {
    pub product_key: String,
    pub currency: [u8; 3],
    pub required_spec_keys: Vec<String>,
    pub now: i64,
    pub max_staleness_secs: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion {
    Invalid,
    WrongProduct,
    CurrencyMismatch,
    UnknownShipping,
    UnknownStock,
    OutOfStock,
    Stale,
    FutureObservation,
    MissingRequiredSpec,
    ContradictoryDuplicate,
    TotalOverflow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedOffer {
    pub id: String,
    pub merchant: String,
    pub total_minor: i64,
    pub specs: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Cheapest,
    Tie,
    SpecsDiffer,
    InsufficientUsableOffers,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub ranked: Vec<RankedOffer>,
    pub excluded: Vec<(String, Exclusion)>,
    pub verdict: Verdict,
    /// Set only for `Verdict::Cheapest`.
    pub cheapest_id: Option<String>,
    /// Highest minus lowest ranked total, when at least two are ranked.
    pub spread_minor: Option<i64>,
}

fn label_valid(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= MAX_LABEL_BYTES && !s.chars().any(|c| c.is_control())
}

fn normalized_specs(offer: &Offer) -> Option<BTreeMap<String, String>> {
    if offer.specs.len() > MAX_SPECS {
        return None;
    }
    let mut map = BTreeMap::new();
    for spec in &offer.specs {
        // Cap the raw supplied label before trimming: a megabyte of
        // padding must not shrink into a valid 128-byte label, and
        // must not be copied by trim/lowercase first.
        if spec.key.len() > MAX_LABEL_BYTES || spec.value.len() > MAX_LABEL_BYTES {
            return None;
        }
        let key = spec.key.trim().to_ascii_lowercase();
        let value = spec.value.trim().to_string();
        if !label_valid(&key) || !label_valid(&value) {
            return None;
        }
        // A repeated key (even with the same value) is ambiguous input.
        if map.insert(key, value).is_some() {
            return None;
        }
    }
    Some(map)
}

pub fn compare(request: &ComparisonRequest, offers: &[Offer]) -> Result<Comparison, &'static str> {
    if !label_valid(&request.product_key) {
        return Err("product key must be 1..=128 non-control bytes");
    }
    if !request.currency.iter().all(|b| b.is_ascii_uppercase()) {
        return Err("currency must be three uppercase ASCII letters");
    }
    if request.max_staleness_secs <= 0 {
        return Err("max staleness must be positive");
    }
    if offers.is_empty() || offers.len() > MAX_OFFERS {
        return Err("offers must be 1..=256");
    }
    // More required keys than an offer may carry specs is a
    // structurally unsatisfiable request; reject before iterating.
    if request.required_spec_keys.len() > MAX_SPECS {
        return Err("required spec keys must not exceed 64");
    }
    let mut required: Vec<String> = Vec::new();
    for key in &request.required_spec_keys {
        if key.len() > MAX_LABEL_BYTES {
            return Err("required spec keys must be unique non-empty labels");
        }
        let key = key.trim().to_ascii_lowercase();
        if !label_valid(&key) || required.contains(&key) {
            return Err("required spec keys must be unique non-empty labels");
        }
        required.push(key);
    }

    // Contradictory duplicate ids poison every copy; identical copies
    // collapse to one so a replay cannot manufacture a tie or a winner.
    let mut first_by_id: BTreeMap<&str, &Offer> = BTreeMap::new();
    let mut contradictory: Vec<&str> = Vec::new();
    let mut unique: Vec<&Offer> = Vec::new();
    for offer in offers {
        match first_by_id.get(offer.id.as_str()) {
            None => {
                first_by_id.insert(offer.id.as_str(), offer);
                unique.push(offer);
            }
            Some(first) if *first != offer => {
                if !contradictory.contains(&offer.id.as_str()) {
                    contradictory.push(offer.id.as_str());
                }
            }
            Some(_) => {}
        }
    }

    let mut ranked: Vec<RankedOffer> = Vec::new();
    let mut excluded: Vec<(String, Exclusion)> = Vec::new();
    for offer in unique {
        let exclude = |excluded: &mut Vec<(String, Exclusion)>, reason| {
            excluded.push((offer.id.clone(), reason));
        };
        if contradictory.contains(&offer.id.as_str()) {
            exclude(&mut excluded, Exclusion::ContradictoryDuplicate);
            continue;
        }
        if !label_valid(&offer.id)
            || !label_valid(&offer.merchant)
            || !label_valid(&offer.product_key)
            || !offer.price.price_valid()
            || offer.shipping.is_some_and(|s| !s.shipping_valid())
        {
            exclude(&mut excluded, Exclusion::Invalid);
            continue;
        }
        let Some(specs) = normalized_specs(offer) else {
            exclude(&mut excluded, Exclusion::Invalid);
            continue;
        };
        if offer.product_key != request.product_key {
            exclude(&mut excluded, Exclusion::WrongProduct);
            continue;
        }
        if offer.price.currency != request.currency
            || offer
                .shipping
                .is_some_and(|s| s.currency != request.currency)
        {
            exclude(&mut excluded, Exclusion::CurrencyMismatch);
            continue;
        }
        let Some(shipping) = offer.shipping else {
            exclude(&mut excluded, Exclusion::UnknownShipping);
            continue;
        };
        match offer.in_stock {
            None => {
                exclude(&mut excluded, Exclusion::UnknownStock);
                continue;
            }
            Some(false) => {
                exclude(&mut excluded, Exclusion::OutOfStock);
                continue;
            }
            Some(true) => {}
        }
        // i128 arithmetic: i64-extreme timestamps cannot overflow.
        let age = request.now as i128 - offer.observed_at as i128;
        if age < 0 {
            exclude(&mut excluded, Exclusion::FutureObservation);
            continue;
        }
        if age > request.max_staleness_secs as i128 {
            exclude(&mut excluded, Exclusion::Stale);
            continue;
        }
        if required.iter().any(|k| !specs.contains_key(k)) {
            exclude(&mut excluded, Exclusion::MissingRequiredSpec);
            continue;
        }
        let Some(total) = offer.price.minor.checked_add(shipping.minor) else {
            exclude(&mut excluded, Exclusion::TotalOverflow);
            continue;
        };
        ranked.push(RankedOffer {
            id: offer.id.clone(),
            merchant: offer.merchant.clone(),
            total_minor: total,
            specs,
        });
    }

    ranked.sort_by(|a, b| {
        a.total_minor
            .cmp(&b.total_minor)
            .then_with(|| a.merchant.cmp(&b.merchant))
            .then_with(|| a.id.cmp(&b.id))
    });
    excluded.sort_by(|a, b| a.0.cmp(&b.0));

    let spread_minor = if ranked.len() >= 2 {
        ranked
            .last()
            .unwrap()
            .total_minor
            .checked_sub(ranked[0].total_minor)
    } else {
        None
    };
    let (verdict, cheapest_id) = if ranked.len() < 2 {
        (Verdict::InsufficientUsableOffers, None)
    } else if ranked.iter().any(|o| o.specs != ranked[0].specs) {
        // Prices are ranked for inspection, but differing specs mean the
        // cheapest total is not a like-for-like verdict.
        (Verdict::SpecsDiffer, None)
    } else if ranked[0].total_minor == ranked[1].total_minor {
        (Verdict::Tie, None)
    } else {
        (Verdict::Cheapest, Some(ranked[0].id.clone()))
    };

    Ok(Comparison {
        ranked,
        excluded,
        verdict,
        cheapest_id,
        spread_minor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money(minor: i64) -> Money {
        Money {
            minor,
            currency: *b"USD",
        }
    }

    fn offer(id: &str, price: i64, shipping: Option<i64>) -> Offer {
        Offer {
            id: id.into(),
            merchant: format!("shop-{id}"),
            product_key: "widget".into(),
            price: money(price),
            shipping: shipping.map(money),
            specs: vec![
                Spec {
                    key: "Capacity".into(),
                    value: "1L".into(),
                },
                Spec {
                    key: "color".into(),
                    value: "blue".into(),
                },
            ],
            observed_at: 1_000,
            in_stock: Some(true),
        }
    }

    fn request() -> ComparisonRequest {
        ComparisonRequest {
            product_key: "widget".into(),
            currency: *b"USD",
            required_spec_keys: vec!["capacity".into()],
            now: 1_100,
            max_staleness_secs: 3600,
        }
    }

    #[test]
    fn cheapest_uses_total_including_shipping() {
        let c = compare(
            &request(),
            &[offer("a", 900, Some(200)), offer("b", 1000, Some(0))],
        )
        .unwrap();
        assert_eq!(c.verdict, Verdict::Cheapest);
        assert_eq!(c.cheapest_id.as_deref(), Some("b"));
        assert_eq!(c.spread_minor, Some(100));
    }

    #[test]
    fn tie_names_no_cheapest() {
        let c = compare(
            &request(),
            &[offer("a", 1000, Some(0)), offer("b", 900, Some(100))],
        )
        .unwrap();
        assert_eq!(c.verdict, Verdict::Tie);
        assert_eq!(c.cheapest_id, None);
    }

    #[test]
    fn differing_specs_block_like_for_like_verdict() {
        let mut b = offer("b", 800, Some(0));
        b.specs[0].value = "2L".into();
        let c = compare(&request(), &[offer("a", 1000, Some(0)), b]).unwrap();
        assert_eq!(c.verdict, Verdict::SpecsDiffer);
        assert_eq!(c.cheapest_id, None);
        assert_eq!(c.ranked.len(), 2);
    }

    #[test]
    fn unknown_shipping_is_not_free() {
        let c = compare(
            &request(),
            &[offer("a", 100, None), offer("b", 1000, Some(0))],
        )
        .unwrap();
        assert_eq!(c.verdict, Verdict::InsufficientUsableOffers);
        assert_eq!(c.excluded, vec![("a".into(), Exclusion::UnknownShipping)]);
    }

    #[test]
    fn unknown_and_out_of_stock_excluded() {
        let mut a = offer("a", 100, Some(0));
        a.in_stock = None;
        let mut b = offer("b", 200, Some(0));
        b.in_stock = Some(false);
        let c = compare(&request(), &[a, b, offer("c", 1000, Some(0))]).unwrap();
        assert_eq!(c.ranked.len(), 1);
        assert!(c.excluded.contains(&("a".into(), Exclusion::UnknownStock)));
        assert!(c.excluded.contains(&("b".into(), Exclusion::OutOfStock)));
    }

    #[test]
    fn negative_public_price_and_shipping_fail_closed() {
        let c = compare(
            &request(),
            &[
                offer("a", -500, Some(0)),
                offer("b", 100, Some(-1)),
                offer("c", 1000, Some(0)),
            ],
        )
        .unwrap();
        assert_eq!(c.ranked.len(), 1);
        assert!(c.excluded.contains(&("a".into(), Exclusion::Invalid)));
        assert!(c.excluded.contains(&("b".into(), Exclusion::Invalid)));
    }

    #[test]
    fn currency_mismatch_and_wrong_product_excluded() {
        let mut a = offer("a", 100, Some(0));
        a.price.currency = *b"EUR";
        let mut b = offer("b", 100, Some(0));
        b.product_key = "gadget".into();
        let c = compare(&request(), &[a, b, offer("c", 1000, Some(0))]).unwrap();
        assert!(
            c.excluded
                .contains(&("a".into(), Exclusion::CurrencyMismatch))
        );
        assert!(c.excluded.contains(&("b".into(), Exclusion::WrongProduct)));
    }

    #[test]
    fn stale_future_and_extreme_timestamps_do_not_overflow() {
        let mut a = offer("a", 100, Some(0));
        a.observed_at = i64::MIN;
        let mut b = offer("b", 100, Some(0));
        b.observed_at = i64::MAX;
        let mut req = request();
        req.now = i64::MAX;
        let c = compare(&req, &[a, b]).unwrap();
        assert!(c.excluded.contains(&("a".into(), Exclusion::Stale)));
        // b observed exactly at now is fresh but alone is insufficient.
        assert_eq!(c.ranked.len(), 1);
        let mut future = offer("f", 100, Some(0));
        future.observed_at = 2_000;
        let c = compare(&request(), &[future, offer("c", 1000, Some(0))]).unwrap();
        assert!(
            c.excluded
                .contains(&("f".into(), Exclusion::FutureObservation))
        );
    }

    #[test]
    fn contradictory_duplicate_id_poisons_both_copies() {
        let c = compare(
            &request(),
            &[
                offer("a", 100, Some(0)),
                offer("a", 900, Some(0)),
                offer("b", 1000, Some(0)),
                offer("c", 1100, Some(0)),
            ],
        )
        .unwrap();
        assert_eq!(c.cheapest_id.as_deref(), Some("b"));
        assert!(
            c.excluded
                .contains(&("a".into(), Exclusion::ContradictoryDuplicate))
        );
    }

    #[test]
    fn identical_duplicate_collapses_without_fake_tie() {
        let a = offer("a", 1000, Some(0));
        let c = compare(&request(), &[a.clone(), a, offer("b", 1100, Some(0))]).unwrap();
        assert_eq!(c.verdict, Verdict::Cheapest);
        assert_eq!(c.ranked.len(), 2);
    }

    #[test]
    fn duplicate_spec_key_is_invalid() {
        let mut a = offer("a", 100, Some(0));
        a.specs.push(Spec {
            key: "CAPACITY".into(),
            value: "1L".into(),
        });
        let c = compare(&request(), &[a, offer("b", 1000, Some(0))]).unwrap();
        assert!(c.excluded.contains(&("a".into(), Exclusion::Invalid)));
    }

    #[test]
    fn missing_required_spec_excluded() {
        let mut a = offer("a", 100, Some(0));
        a.specs.retain(|s| s.key != "Capacity");
        let c = compare(&request(), &[a, offer("b", 1000, Some(0))]).unwrap();
        assert!(
            c.excluded
                .contains(&("a".into(), Exclusion::MissingRequiredSpec))
        );
    }

    #[test]
    fn total_overflow_excluded_not_wrapped() {
        let c = compare(
            &request(),
            &[
                offer("a", i64::MAX, Some(1)),
                offer("b", 1000, Some(0)),
                offer("c", 1100, Some(0)),
            ],
        )
        .unwrap();
        assert_eq!(c.cheapest_id.as_deref(), Some("b"));
        assert!(c.excluded.contains(&("a".into(), Exclusion::TotalOverflow)));
    }

    #[test]
    fn invalid_request_rejected() {
        let mut req = request();
        req.max_staleness_secs = 0;
        assert!(compare(&req, &[offer("a", 1, Some(0))]).is_err());
        let mut req = request();
        req.currency = *b"usd";
        assert!(compare(&req, &[offer("a", 1, Some(0))]).is_err());
        assert!(compare(&request(), &[]).is_err());
    }

    #[test]
    fn ranking_is_deterministic_regardless_of_input_order() {
        let offers = [
            offer("c", 1200, Some(0)),
            offer("a", 1000, Some(0)),
            offer("b", 1100, Some(0)),
        ];
        let mut reversed = offers.clone();
        reversed.reverse();
        let c1 = compare(&request(), &offers).unwrap();
        let c2 = compare(&request(), &reversed).unwrap();
        assert_eq!(c1, c2);
        assert_eq!(c1.cheapest_id.as_deref(), Some("a"));
    }

    #[test]
    fn dot_required_keys_bounded_by_max_specs() {
        // SR190-DOT-REQUIRED-BOUND: 65 required keys can never be met by
        // an offer capped at 64 specs; reject the request outright.
        let mut q = request();
        q.required_spec_keys = (0..MAX_SPECS + 1).map(|n| format!("key-{n}")).collect();
        assert!(compare(&q, &[offer("a", 100, Some(0))]).is_err());
        // Exactly MAX_SPECS required keys is a valid (if unsatisfiable
        // for these offers) request: exclusion, not request error.
        q.required_spec_keys = (0..MAX_SPECS).map(|n| format!("key-{n}")).collect();
        let c = compare(&q, &[offer("a", 100, Some(0))]).unwrap();
        assert_eq!(
            c.excluded,
            vec![("a".to_string(), Exclusion::MissingRequiredSpec)]
        );
    }

    #[test]
    fn dot_raw_spec_and_required_labels_bounded_before_trim() {
        // SR190-DOT-RAW-LABEL-BOUND: a 1 MiB whitespace-padded value
        // must not become a valid 128-byte label after trimming.
        let mut padded = offer("padded", 100, Some(0));
        padded.specs[0].value = format!("{}1L", " ".repeat(1 << 20));
        let c = compare(&request(), &[padded, offer("b", 200, Some(0))]).unwrap();
        assert_eq!(c.excluded, vec![("padded".to_string(), Exclusion::Invalid)]);
        assert_eq!(c.ranked.len(), 1);
        // Same for a padded spec key.
        let mut padded_key = offer("padded-key", 100, Some(0));
        padded_key.specs[0].key = format!("{}Capacity", " ".repeat(1 << 20));
        let c = compare(&request(), &[padded_key]).unwrap();
        assert_eq!(
            c.excluded,
            vec![("padded-key".to_string(), Exclusion::Invalid)]
        );
        // And for a padded required key in the request.
        let mut q = request();
        q.required_spec_keys = vec![format!("{}capacity", " ".repeat(1 << 20))];
        assert!(compare(&q, &[offer("a", 100, Some(0))]).is_err());
        // Exactly 128 raw bytes (padding included) remains valid.
        let mut exact = offer("exact", 100, Some(0));
        exact.specs[0].value = format!("{}1L", " ".repeat(MAX_LABEL_BYTES - 2));
        assert_eq!(exact.specs[0].value.len(), MAX_LABEL_BYTES);
        let c = compare(&request(), &[exact, offer("b", 200, Some(0))]).unwrap();
        assert_eq!(c.ranked.len(), 2);
        assert!(c.excluded.is_empty());
        // 129 raw bytes is over the bound even though trimmed is short.
        let mut over = offer("over", 100, Some(0));
        over.specs[0].value = format!("{}1L", " ".repeat(MAX_LABEL_BYTES - 1));
        let c = compare(&request(), &[over]).unwrap();
        assert_eq!(c.excluded, vec![("over".to_string(), Exclusion::Invalid)]);
    }
}
