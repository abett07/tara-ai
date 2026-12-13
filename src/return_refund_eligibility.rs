//! SR-198: local return/refund eligibility from explicitly supplied facts.
//!
//! The existing order/return observation flow deliberately performs no
//! eligibility determination. This module fills that gap deterministically:
//! given supplied order facts, supplied merchant-policy facts, item
//! condition, and a reason, it computes the return deadline, a verdict,
//! conditions, missing facts, an evidence checklist, and an inert draft
//! request the user must review before sending anywhere.
//!
//! It never fetches a live policy, contacts a merchant or carrier, initiates
//! a return, moves money, or sends a message. Unknown facts stay unknown and
//! yield `UnknownNeedsFacts` rather than a guessed verdict. A supplied
//! "final sale" or expired window is reported as supplied; defective or
//! damaged items are flagged for separate-remedy verification instead of
//! being silently denied. SR-198 remains Partial: no live merchant policy,
//! carrier, payment, or independent acceptance is claimed.

/// A validated calendar date (proleptic Gregorian, years 1970..=2100).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    year: i32,
    month: u32,
    day: u32,
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Result<Self, &'static str> {
        if !(1970..=2100).contains(&year)
            || !(1..=12).contains(&month)
            || day == 0
            || day > days_in_month(year, month)
        {
            return Err("invalid calendar date");
        }
        Ok(Self { year, month, day })
    }

    /// Days since 1970-01-01 (Howard Hinnant's civil algorithm).
    fn to_days(self) -> i64 {
        let y = if self.month <= 2 {
            self.year - 1
        } else {
            self.year
        } as i64;
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = ((self.month + 9) % 12) as i64;
        let doy = (153 * mp + 2) / 5 + self.day as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    fn from_days(days: i64) -> Result<Self, &'static str> {
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = if month <= 2 { y + 1 } else { y } as i32;
        Self::new(year, month, day)
    }

    pub fn add_days(self, days: i64) -> Result<Self, &'static str> {
        if !(-36_500..=36_500).contains(&days) {
            return Err("day offset out of bounds");
        }
        Self::from_days(self.to_days() + days)
    }

    /// Signed days from `self` to `other` (positive when `other` is later).
    pub fn days_until(self, other: Date) -> i64 {
        other.to_days() - self.to_days()
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Unopened,
    OpenedUnused,
    Used,
    /// Arrived defective or damaged; not caused by the buyer.
    DefectiveOrDamagedOnArrival,
    DamagedByBuyer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    ChangedMind,
    WrongItemOrdered,
    Defective,
    DamagedInTransit,
    WrongItemSent,
    NeverArrived,
}

impl Reason {
    /// Merchant-fault reasons are not defeated by final-sale/condition terms
    /// in the supplied facts; they are flagged for verification instead.
    fn merchant_fault(self) -> bool {
        matches!(
            self,
            Reason::Defective
                | Reason::DamagedInTransit
                | Reason::WrongItemSent
                | Reason::NeverArrived
        )
    }
    fn label(self) -> &'static str {
        match self {
            Reason::ChangedMind => "changed mind",
            Reason::WrongItemOrdered => "wrong item ordered",
            Reason::Defective => "item is defective",
            Reason::DamagedInTransit => "item damaged in transit",
            Reason::WrongItemSent => "wrong item sent",
            Reason::NeverArrived => "item never arrived",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowBasis {
    FromDelivery,
    FromPurchase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnShipping {
    FreeLabel,
    PaidByBuyer,
    Unknown,
}

/// Merchant policy exactly as supplied by the user; nothing is fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyFacts {
    pub window_days: u32,
    pub basis: WindowBasis,
    pub opened_allowed: bool,
    pub used_allowed: bool,
    pub final_sale: bool,
    /// `None` means the supplied policy does not say; never assumed zero.
    pub restocking_fee_percent: Option<u8>,
    pub return_shipping: ReturnShipping,
}

/// Order facts exactly as supplied; unknown amount/currency stay unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderFacts {
    pub item_name: String,
    pub purchase_date: Date,
    pub delivery_date: Option<Date>,
    pub amount_minor: Option<i64>,
    pub currency: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Eligible,
    EligibleWithConditions,
    Ineligible,
    UnknownNeedsFacts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment {
    pub verdict: Verdict,
    pub deadline: Option<Date>,
    /// Negative once the deadline has passed; `None` when no deadline is known.
    pub days_remaining: Option<i64>,
    pub conditions: Vec<&'static str>,
    pub missing_facts: Vec<&'static str>,
    pub checklist: Vec<&'static str>,
    /// Amount minus a known restocking fee, only when both are supplied.
    pub estimated_refund_minor: Option<i64>,
    /// Inert draft; review before sending. Nothing is sent by this module.
    pub draft_request: String,
}

fn validate(order: &OrderFacts, policy: &PolicyFacts) -> Result<(), &'static str> {
    let name = order.item_name.trim();
    if name.is_empty()
        || name.chars().count() > 120
        || order.item_name.chars().any(char::is_control)
    {
        return Err("item name must be 1..=120 non-control characters");
    }
    if policy.window_days > 730 {
        return Err("return window exceeds 730 days");
    }
    if policy.restocking_fee_percent.is_some_and(|fee| fee > 100) {
        return Err("restocking fee percent exceeds 100");
    }
    if order.amount_minor.is_some_and(|amount| amount < 0) {
        return Err("amount must not be negative");
    }
    if let Some(currency) = &order.currency {
        if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err("currency must be a 3-letter uppercase code");
        }
    }
    if let Some(delivery) = order.delivery_date {
        if delivery < order.purchase_date {
            return Err("delivery date precedes purchase date");
        }
    }
    Ok(())
}

/// Assess return/refund eligibility from supplied facts only.
pub fn assess(
    as_of: Date,
    order: &OrderFacts,
    policy: &PolicyFacts,
    condition: Condition,
    reason: Reason,
) -> Result<Assessment, &'static str> {
    validate(order, policy)?;
    if as_of < order.purchase_date {
        return Err("as-of date precedes purchase date");
    }
    if order.delivery_date.is_some_and(|delivery| delivery > as_of) {
        return Err("delivery date follows as-of date");
    }

    let mut conditions: Vec<&'static str> = Vec::new();
    let mut missing: Vec<&'static str> = Vec::new();
    let mut checklist: Vec<&'static str> = vec![
        "order confirmation or receipt",
        "photos of the item and packaging",
        "merchant policy text as supplied",
    ];
    if reason.merchant_fault() {
        checklist.push("evidence of the defect, damage, wrong item, or non-delivery");
    }

    // Deadline from the supplied window and basis.
    let basis_date = match policy.basis {
        WindowBasis::FromPurchase => Some(order.purchase_date),
        WindowBasis::FromDelivery => order.delivery_date,
    };
    let deadline = basis_date
        .map(|date| date.add_days(i64::from(policy.window_days)))
        .transpose()?;
    let days_remaining = deadline.map(|date| as_of.days_until(date));

    let verdict = if reason == Reason::NeverArrived && order.delivery_date.is_some() {
        missing.push("reconcile never-arrived reason with the supplied delivery date");
        Verdict::UnknownNeedsFacts
    } else if reason == Reason::NeverArrived {
        conditions.push("confirm carrier tracking shows no delivery before claiming");
        Verdict::EligibleWithConditions
    } else if deadline.is_none() {
        missing.push("delivery date (policy window runs from delivery)");
        Verdict::UnknownNeedsFacts
    } else if days_remaining.is_some_and(|days| days < 0) {
        if reason.merchant_fault() {
            conditions.push(
                "supplied return window has expired; verify any separate warranty or \
                 merchant-fault remedy directly with the merchant",
            );
            Verdict::UnknownNeedsFacts
        } else {
            conditions.push("supplied return window has expired");
            Verdict::Ineligible
        }
    } else if policy.final_sale && !reason.merchant_fault() {
        conditions.push("supplied policy marks this item final sale");
        Verdict::Ineligible
    } else if condition == Condition::DamagedByBuyer && !reason.merchant_fault() {
        conditions.push("buyer-caused damage is outside the supplied return terms");
        Verdict::Ineligible
    } else if condition == Condition::OpenedUnused
        && !policy.opened_allowed
        && !reason.merchant_fault()
    {
        conditions.push("supplied policy does not accept opened items");
        Verdict::Ineligible
    } else if condition == Condition::Used && !policy.used_allowed && !reason.merchant_fault() {
        conditions.push("supplied policy does not accept used items");
        Verdict::Ineligible
    } else {
        if policy.final_sale && reason.merchant_fault() {
            conditions
                .push("supplied policy says final sale; merchant-fault remedy must be verified");
        }
        if condition == Condition::OpenedUnused && !policy.opened_allowed {
            conditions
                .push("opened-item restriction may not apply to merchant-fault returns; verify");
        }
        if condition == Condition::Used && !policy.used_allowed {
            conditions
                .push("used-item restriction may not apply to merchant-fault returns; verify");
        }
        match policy.restocking_fee_percent {
            Some(fee) if fee > 0 => {
                conditions.push("restocking fee applies under the supplied policy")
            }
            None => missing.push("whether a restocking fee applies"),
            _ => {}
        }
        match policy.return_shipping {
            ReturnShipping::PaidByBuyer => {
                conditions.push("return shipping is paid by the buyer under the supplied policy")
            }
            ReturnShipping::Unknown => missing.push("who pays return shipping"),
            ReturnShipping::FreeLabel => {}
        }
        if conditions.is_empty() && missing.is_empty() {
            Verdict::Eligible
        } else {
            Verdict::EligibleWithConditions
        }
    };

    let estimated_refund_minor = match (order.amount_minor, policy.restocking_fee_percent) {
        (Some(amount), Some(fee))
            if matches!(verdict, Verdict::Eligible | Verdict::EligibleWithConditions) =>
        {
            Some(amount - ((i128::from(amount) * i128::from(fee)) / 100) as i64)
        }
        _ => None,
    };

    let amount_text = match (order.amount_minor, &order.currency) {
        (Some(amount), Some(currency)) => {
            format!("{currency} {}.{:02}", amount / 100, (amount % 100).abs())
        }
        _ => "[amount unknown]".to_string(),
    };
    let deadline_text =
        deadline.map_or_else(|| "[deadline unknown]".to_string(), |date| date.to_string());
    let draft_request = format!(
        "Hello, I would like to request a return/refund for \"{}\" purchased on {} \
         (amount: {}). Reason: {}. Under the policy supplied to me the return \
         deadline is {}. Please confirm the return steps and refund method. \
         [Draft only: review every fact before sending; nothing has been sent.]",
        order.item_name.trim(),
        order.purchase_date,
        amount_text,
        reason.label(),
        deadline_text,
    );

    Ok(Assessment {
        verdict,
        deadline,
        days_remaining,
        conditions,
        missing_facts: missing,
        checklist,
        estimated_refund_minor,
        draft_request,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> Date {
        Date::new(y, m, d).unwrap()
    }
    fn order() -> OrderFacts {
        OrderFacts {
            item_name: "Synthetic kettle".into(),
            purchase_date: date(2026, 11, 1),
            delivery_date: Some(date(2026, 11, 5)),
            amount_minor: Some(10_000),
            currency: Some("USD".into()),
        }
    }
    fn policy() -> PolicyFacts {
        PolicyFacts {
            window_days: 30,
            basis: WindowBasis::FromDelivery,
            opened_allowed: true,
            used_allowed: false,
            final_sale: false,
            restocking_fee_percent: Some(0),
            return_shipping: ReturnShipping::FreeLabel,
        }
    }

    #[test]
    fn date_math_leap_and_year_boundaries() {
        assert_eq!(date(2024, 2, 28).add_days(1).unwrap(), date(2024, 2, 29));
        assert_eq!(date(2025, 2, 28).add_days(1).unwrap(), date(2025, 3, 1));
        assert_eq!(date(2026, 12, 31).add_days(1).unwrap(), date(2027, 1, 1));
        assert_eq!(date(2026, 11, 5).days_until(date(2026, 12, 5)), 30);
        assert!(Date::new(2025, 2, 29).is_err());
        assert!(Date::new(2026, 13, 1).is_err());
    }

    #[test]
    fn eligible_unopened_within_window() {
        let a = assess(
            date(2026, 11, 20),
            &order(),
            &policy(),
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::Eligible);
        assert_eq!(a.deadline, Some(date(2026, 12, 5)));
        assert_eq!(a.days_remaining, Some(15));
        assert_eq!(a.estimated_refund_minor, Some(10_000));
        assert!(a.draft_request.contains("nothing has been sent"));
    }

    #[test]
    fn deadline_day_itself_is_still_eligible() {
        let a = assess(
            date(2026, 12, 5),
            &order(),
            &policy(),
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::Eligible);
        assert_eq!(a.days_remaining, Some(0));
    }

    #[test]
    fn expired_window_ineligible_for_changed_mind() {
        let a = assess(
            date(2026, 12, 6),
            &order(),
            &policy(),
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::Ineligible);
        assert_eq!(a.days_remaining, Some(-1));
        assert_eq!(a.estimated_refund_minor, None);
    }

    #[test]
    fn expired_window_defective_is_unknown_not_denied() {
        let a = assess(
            date(2027, 2, 1),
            &order(),
            &policy(),
            Condition::DefectiveOrDamagedOnArrival,
            Reason::Defective,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::UnknownNeedsFacts);
        assert!(a.conditions.iter().any(|c| c.contains("warranty")));
    }

    #[test]
    fn final_sale_blocks_changed_mind_but_not_merchant_fault() {
        let mut p = policy();
        p.final_sale = true;
        let a = assess(
            date(2026, 11, 20),
            &order(),
            &p,
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::Ineligible);
        let b = assess(
            date(2026, 11, 20),
            &order(),
            &p,
            Condition::DefectiveOrDamagedOnArrival,
            Reason::DamagedInTransit,
        )
        .unwrap();
        assert_eq!(b.verdict, Verdict::EligibleWithConditions);
    }

    #[test]
    fn opened_and_used_restrictions_apply() {
        let mut p = policy();
        p.opened_allowed = false;
        let a = assess(
            date(2026, 11, 20),
            &order(),
            &p,
            Condition::OpenedUnused,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::Ineligible);
        let b = assess(
            date(2026, 11, 20),
            &order(),
            &policy(),
            Condition::Used,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(b.verdict, Verdict::Ineligible);
        let c = assess(
            date(2026, 11, 20),
            &order(),
            &policy(),
            Condition::DamagedByBuyer,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(c.verdict, Verdict::Ineligible);
    }

    #[test]
    fn missing_delivery_date_is_unknown_not_guessed() {
        let mut o = order();
        o.delivery_date = None;
        let a = assess(
            date(2026, 11, 20),
            &o,
            &policy(),
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::UnknownNeedsFacts);
        assert_eq!(a.deadline, None);
        assert!(a.missing_facts.iter().any(|m| m.contains("delivery date")));
        assert!(a.draft_request.contains("[deadline unknown]"));
    }

    #[test]
    fn never_arrived_paths() {
        let mut o = order();
        o.delivery_date = None;
        let a = assess(
            date(2026, 11, 20),
            &o,
            &policy(),
            Condition::Unopened,
            Reason::NeverArrived,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::EligibleWithConditions);
        let b = assess(
            date(2026, 11, 20),
            &order(),
            &policy(),
            Condition::Unopened,
            Reason::NeverArrived,
        )
        .unwrap();
        assert_eq!(b.verdict, Verdict::UnknownNeedsFacts);
    }

    #[test]
    fn fee_and_shipping_conditions_and_estimate() {
        let mut p = policy();
        p.restocking_fee_percent = Some(15);
        p.return_shipping = ReturnShipping::PaidByBuyer;
        let a = assess(
            date(2026, 11, 20),
            &order(),
            &p,
            Condition::OpenedUnused,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::EligibleWithConditions);
        assert_eq!(a.estimated_refund_minor, Some(8_500));
        assert_eq!(a.conditions.len(), 2);
    }

    #[test]
    fn unknown_fee_and_shipping_stay_unknown() {
        let mut p = policy();
        p.restocking_fee_percent = None;
        p.return_shipping = ReturnShipping::Unknown;
        let mut o = order();
        o.amount_minor = None;
        o.currency = None;
        let a = assess(
            date(2026, 11, 20),
            &o,
            &p,
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.verdict, Verdict::EligibleWithConditions);
        assert_eq!(a.missing_facts.len(), 2);
        assert_eq!(a.estimated_refund_minor, None);
        assert!(a.draft_request.contains("[amount unknown]"));
    }

    #[test]
    fn purchase_basis_window() {
        let mut p = policy();
        p.basis = WindowBasis::FromPurchase;
        p.window_days = 14;
        let a = assess(
            date(2026, 11, 15),
            &order(),
            &p,
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.deadline, Some(date(2026, 11, 15)));
        assert_eq!(a.verdict, Verdict::Eligible);
    }

    #[test]
    fn invalid_inputs_fail_closed() {
        let mut o = order();
        o.item_name = "  ".into();
        assert!(
            assess(
                date(2026, 11, 20),
                &o,
                &policy(),
                Condition::Unopened,
                Reason::ChangedMind
            )
            .is_err()
        );
        let mut p = policy();
        p.window_days = 731;
        assert!(
            assess(
                date(2026, 11, 20),
                &order(),
                &p,
                Condition::Unopened,
                Reason::ChangedMind
            )
            .is_err()
        );
        let mut o = order();
        o.delivery_date = Some(date(2026, 10, 31));
        assert!(
            assess(
                date(2026, 11, 20),
                &o,
                &policy(),
                Condition::Unopened,
                Reason::ChangedMind
            )
            .is_err()
        );
        assert!(
            assess(
                date(2026, 10, 1),
                &order(),
                &policy(),
                Condition::Unopened,
                Reason::ChangedMind
            )
            .is_err()
        );
        let mut o = order();
        o.currency = Some("usd".into());
        assert!(
            assess(
                date(2026, 11, 20),
                &o,
                &policy(),
                Condition::Unopened,
                Reason::ChangedMind
            )
            .is_err()
        );
    }
    #[test]
    fn lead_sr198_large_minor_units_no_overflow() {
        let mut o = order();
        let mut p = policy();
        o.amount_minor = Some(i64::MAX);
        p.restocking_fee_percent = Some(50);
        let a = assess(
            date(2026, 11, 6),
            &o,
            &p,
            Condition::Unopened,
            Reason::ChangedMind,
        )
        .unwrap();
        assert_eq!(a.estimated_refund_minor, Some(i64::MAX - i64::MAX / 2));
        p.restocking_fee_percent = Some(100);
        assert_eq!(
            assess(
                date(2026, 11, 6),
                &o,
                &p,
                Condition::Unopened,
                Reason::ChangedMind
            )
            .unwrap()
            .estimated_refund_minor,
            Some(0)
        );
    }
    #[test]
    fn lead_sr198_reject_future_delivery_and_raw_controls() {
        let mut o = order();
        let p = policy();
        assert!(
            assess(
                date(2026, 11, 2),
                &o,
                &p,
                Condition::Unopened,
                Reason::ChangedMind
            )
            .is_err()
        );
        o.item_name = "\nSynthetic kettle".into();
        assert!(
            assess(
                date(2026, 11, 6),
                &o,
                &p,
                Condition::Unopened,
                Reason::ChangedMind
            )
            .is_err()
        );
    }
}
