//! SR-192: local price-monitoring and deal-alert decisions from explicitly
//! supplied observations.
//!
//! Given a user-reviewed price watch (target price and/or percentage drop
//! from a supplied baseline) and a bounded list of supplied, timestamped
//! price observations, this module deterministically decides whether a
//! deal alert is warranted, suppressed (cooldown / duplicate), stale,
//! expired, or unknown for lack of usable facts.
//!
//! It never fetches a live price, contacts a merchant, sends a
//! notification, prepares a cart, or purchases anything. Unknown or
//! mismatched facts (currency, staleness, future timestamps) yield an
//! explicit non-alert decision instead of a guessed alert. SR-192 remains
//! Partial: no live price source, notification delivery, scheduling, UI
//! wiring, or independent acceptance is claimed.

/// Maximum observations accepted in one evaluation.
pub const MAX_OBSERVATIONS: usize = 512;
/// Maximum watch label length in bytes.
pub const MAX_LABEL_BYTES: usize = 128;

/// A supplied amount in minor currency units (e.g. cents) with an
/// uppercase ISO-4217-style three-letter currency code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Money {
    pub minor: i64,
    pub currency: [u8; 3],
}

impl Money {
    pub fn new(minor: i64, currency: &[u8; 3]) -> Result<Self, &'static str> {
        let money = Self {
            minor,
            currency: *currency,
        };
        if !money.is_valid() {
            return Err(if minor <= 0 {
                "amount must be positive"
            } else {
                "currency must be three uppercase ASCII letters"
            });
        }
        Ok(money)
    }

    /// Fields are public for supplied-fact construction, so validity is
    /// re-checked at every evaluation boundary: a directly constructed
    /// negative/zero amount or malformed currency is never trusted.
    pub fn is_valid(&self) -> bool {
        self.minor > 0 && self.currency.iter().all(|b| b.is_ascii_uppercase())
    }
}

/// A user-reviewed price watch. At least one trigger must be configured:
/// `target` (alert at or below) and/or `drop_basis_points` measured from
/// `baseline` (100 bp = 1%).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceWatch {
    pub label: String,
    pub target: Option<Money>,
    pub baseline: Option<Money>,
    pub drop_basis_points: Option<u32>,
    /// Minimum seconds between alerts at the same or a higher price.
    pub cooldown_secs: i64,
    /// Observations older than this many seconds are stale.
    pub max_staleness_secs: i64,
    /// Optional expiry (unix seconds); at/after it the watch is expired.
    pub expires_at: Option<i64>,
}

impl PriceWatch {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.label.is_empty() || self.label.len() > MAX_LABEL_BYTES {
            return Err("label must be 1..=128 bytes");
        }
        if self.target.is_some_and(|m| !m.is_valid())
            || self.baseline.is_some_and(|m| !m.is_valid())
        {
            return Err("target/baseline amount must be positive with uppercase currency");
        }
        if self.target.is_none() && self.drop_basis_points.is_none() {
            return Err("watch needs a target price and/or a drop threshold");
        }
        if let Some(bp) = self.drop_basis_points {
            if bp == 0 || bp > 10_000 {
                return Err("drop threshold must be 1..=10000 basis points");
            }
            if self.baseline.is_none() {
                return Err("drop threshold needs a supplied baseline price");
            }
        }
        if let (Some(t), Some(b)) = (self.target, self.baseline) {
            if t.currency != b.currency {
                return Err("target and baseline currencies differ");
            }
        }
        if self.cooldown_secs < 0 {
            return Err("cooldown must not be negative");
        }
        if self.max_staleness_secs <= 0 {
            return Err("max staleness must be positive");
        }
        Ok(())
    }

    fn currency(&self) -> Option<[u8; 3]> {
        self.target
            .map(|m| m.currency)
            .or_else(|| self.baseline.map(|m| m.currency))
    }
}

/// One supplied price observation. `observed_at` is unix seconds as
/// supplied by the caller; the module does not verify the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub price: Money,
    pub observed_at: i64,
}

/// Prior alert bookkeeping supplied by the caller for dedup/cooldown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlertState {
    pub last_alert_at: Option<i64>,
    pub last_alert_price: Option<Money>,
}

/// Why an alert fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertReason {
    TargetReached,
    DropThresholdReached,
    TargetAndDropReached,
}

/// The deterministic outcome of one evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Alert {
        price: Money,
        observed_at: i64,
        reason: AlertReason,
        /// Drop from baseline in basis points, when a baseline exists.
        drop_basis_points: Option<u32>,
    },
    /// Latest usable price does not meet any trigger.
    NoDeal { price: Money, observed_at: i64 },
    /// Trigger met but an identical-price alert already fired.
    SuppressedDuplicate { price: Money },
    /// Trigger met inside the cooldown window at a non-improving price.
    SuppressedCooldown { price: Money, retry_after: i64 },
    /// No observation at or before `now` was supplied.
    UnknownNoObservation,
    /// Latest observation is older than the staleness bound.
    UnknownStale { observed_at: i64 },
    /// Latest observation currency differs from the watch currency.
    UnknownCurrencyMismatch,
    /// Watch expiry reached; no alert is issued.
    Expired,
    /// Watch configuration is invalid; see `PriceWatch::validate`.
    InvalidWatch(&'static str),
    /// More than `MAX_OBSERVATIONS` observations were supplied.
    TooManyObservations,
    /// A supplied observation carries an invalid public amount.
    InvalidObservation(&'static str),
    /// Prior alert state is invalid or internally contradictory.
    InvalidState(&'static str),
    /// Latest-timestamp observations contradict each other; fail closed
    /// rather than letting input order pick a price.
    ConflictingObservations { observed_at: i64 },
}

/// Drop from `baseline` to `price` in basis points, floored, using
/// checked integer arithmetic. `None` when price is not below baseline.
fn drop_bp(baseline: Money, price: Money) -> Option<u32> {
    if price.minor >= baseline.minor {
        return None;
    }
    let diff = baseline.minor as i128 - price.minor as i128;
    let bp = diff * 10_000 / baseline.minor as i128;
    u32::try_from(bp).ok()
}

/// Evaluate `watch` against supplied `observations` at time `now`
/// (unix seconds), honouring prior `state` for dedup and cooldown.
///
/// Only the latest observation at or before `now` is considered; future
/// observations are ignored rather than trusted. A strictly lower price
/// than the last alert bypasses cooldown, so a deepening deal still
/// alerts; an equal price never re-alerts.
pub fn evaluate(
    watch: &PriceWatch,
    observations: &[Observation],
    state: &AlertState,
    now: i64,
) -> Decision {
    if let Err(e) = watch.validate() {
        return Decision::InvalidWatch(e);
    }
    if observations.len() > MAX_OBSERVATIONS {
        return Decision::TooManyObservations;
    }
    if observations.iter().any(|o| !o.price.is_valid()) {
        return Decision::InvalidObservation(
            "observation amount must be positive with uppercase currency",
        );
    }
    match (state.last_alert_at, state.last_alert_price) {
        (None, None) => {}
        (Some(last_at), Some(last_price)) => {
            if !last_price.is_valid() {
                return Decision::InvalidState("last alert amount is invalid");
            }
            if watch
                .currency()
                .is_some_and(|cur| last_price.currency != cur)
            {
                return Decision::InvalidState("last alert currency differs from watch");
            }
            if last_at > now {
                return Decision::InvalidState("last alert time is in the future");
            }
        }
        _ => {
            return Decision::InvalidState("last alert time and price must be supplied together");
        }
    }
    if let Some(exp) = watch.expires_at {
        if now >= exp {
            return Decision::Expired;
        }
    }
    let latest = observations
        .iter()
        .filter(|o| o.observed_at <= now)
        .max_by_key(|o| o.observed_at);
    let Some(latest) = latest else {
        return Decision::UnknownNoObservation;
    };
    if observations
        .iter()
        .filter(|o| o.observed_at == latest.observed_at)
        .any(|o| o.price != latest.price)
    {
        return Decision::ConflictingObservations {
            observed_at: latest.observed_at,
        };
    }
    // Widened arithmetic: extreme supplied timestamps must not overflow.
    if now as i128 - latest.observed_at as i128 > watch.max_staleness_secs as i128 {
        return Decision::UnknownStale {
            observed_at: latest.observed_at,
        };
    }
    if let Some(cur) = watch.currency() {
        if latest.price.currency != cur {
            return Decision::UnknownCurrencyMismatch;
        }
    }

    let target_hit = watch
        .target
        .map(|t| latest.price.minor <= t.minor)
        .unwrap_or(false);
    let drop = watch.baseline.and_then(|b| drop_bp(b, latest.price));
    let drop_hit = match (watch.drop_basis_points, drop) {
        (Some(threshold), Some(actual)) => actual >= threshold,
        _ => false,
    };
    if !target_hit && !drop_hit {
        return Decision::NoDeal {
            price: latest.price,
            observed_at: latest.observed_at,
        };
    }

    if let Some(last_price) = state.last_alert_price {
        if last_price.currency == latest.price.currency && last_price.minor == latest.price.minor {
            return Decision::SuppressedDuplicate {
                price: latest.price,
            };
        }
        let improving =
            last_price.currency == latest.price.currency && latest.price.minor < last_price.minor;
        if !improving {
            if let Some(last_at) = state.last_alert_at {
                // Compare actual elapsed time in widened arithmetic:
                // retry_after saturates at i64::MAX, so `now < retry_after`
                // would wrongly release a non-improving price at the max
                // clock after only a second of a longer cooldown. The
                // saturated retry_after is display only.
                let elapsed = now as i128 - last_at as i128;
                if elapsed < watch.cooldown_secs as i128 {
                    let retry_after = last_at.saturating_add(watch.cooldown_secs);
                    return Decision::SuppressedCooldown {
                        price: latest.price,
                        retry_after,
                    };
                }
            }
        }
    }

    let reason = match (target_hit, drop_hit) {
        (true, true) => AlertReason::TargetAndDropReached,
        (true, false) => AlertReason::TargetReached,
        _ => AlertReason::DropThresholdReached,
    };
    Decision::Alert {
        price: latest.price,
        observed_at: latest.observed_at,
        reason,
        drop_basis_points: drop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usd(minor: i64) -> Money {
        Money::new(minor, b"USD").unwrap()
    }

    fn watch() -> PriceWatch {
        PriceWatch {
            label: "headphones".into(),
            target: Some(usd(8_000)),
            baseline: Some(usd(10_000)),
            drop_basis_points: Some(1_500),
            cooldown_secs: 3_600,
            max_staleness_secs: 86_400,
            expires_at: None,
        }
    }

    fn obs(minor: i64, at: i64) -> Observation {
        Observation {
            price: usd(minor),
            observed_at: at,
        }
    }

    #[test]
    fn target_and_drop_alert() {
        // 7500 is below the 8000 target and a 2500 bp drop from 10000.
        let d = evaluate(&watch(), &[obs(7_500, 100)], &AlertState::default(), 200);
        assert_eq!(
            d,
            Decision::Alert {
                price: usd(7_500),
                observed_at: 100,
                reason: AlertReason::TargetAndDropReached,
                drop_basis_points: Some(2_500),
            }
        );
    }

    #[test]
    fn drop_only_alert_above_target() {
        // 8400 misses the target but is a 1600 bp drop >= 1500 bp.
        let d = evaluate(&watch(), &[obs(8_400, 100)], &AlertState::default(), 200);
        assert!(matches!(
            d,
            Decision::Alert {
                reason: AlertReason::DropThresholdReached,
                drop_basis_points: Some(1_600),
                ..
            }
        ));
    }

    #[test]
    fn no_deal_above_triggers() {
        let d = evaluate(&watch(), &[obs(9_000, 100)], &AlertState::default(), 200);
        assert_eq!(
            d,
            Decision::NoDeal {
                price: usd(9_000),
                observed_at: 100
            }
        );
    }

    #[test]
    fn latest_observation_wins_and_future_is_ignored() {
        let d = evaluate(
            &watch(),
            &[obs(7_000, 50), obs(9_500, 150), obs(100, 999_999)],
            &AlertState::default(),
            200,
        );
        assert!(matches!(d, Decision::NoDeal { .. }));
    }

    #[test]
    fn no_observation_is_unknown_not_alert() {
        assert_eq!(
            evaluate(&watch(), &[], &AlertState::default(), 200),
            Decision::UnknownNoObservation
        );
        assert_eq!(
            evaluate(&watch(), &[obs(100, 300)], &AlertState::default(), 200),
            Decision::UnknownNoObservation
        );
    }

    #[test]
    fn stale_observation_is_unknown() {
        let d = evaluate(&watch(), &[obs(100, 0)], &AlertState::default(), 86_401);
        assert_eq!(d, Decision::UnknownStale { observed_at: 0 });
    }

    #[test]
    fn currency_mismatch_is_unknown() {
        let eur = Observation {
            price: Money::new(100, b"EUR").unwrap(),
            observed_at: 100,
        };
        assert_eq!(
            evaluate(&watch(), &[eur], &AlertState::default(), 200),
            Decision::UnknownCurrencyMismatch
        );
    }

    #[test]
    fn expired_watch_never_alerts() {
        let mut w = watch();
        w.expires_at = Some(150);
        assert_eq!(
            evaluate(&w, &[obs(100, 100)], &AlertState::default(), 200),
            Decision::Expired
        );
    }

    #[test]
    fn duplicate_price_suppressed() {
        let state = AlertState {
            last_alert_at: Some(0),
            last_alert_price: Some(usd(7_500)),
        };
        assert_eq!(
            evaluate(&watch(), &[obs(7_500, 100)], &state, 200),
            Decision::SuppressedDuplicate { price: usd(7_500) }
        );
    }

    #[test]
    fn cooldown_suppresses_non_improving_but_not_improving() {
        let state = AlertState {
            last_alert_at: Some(100),
            last_alert_price: Some(usd(7_500)),
        };
        // Higher (but still deal) price inside cooldown: suppressed.
        assert_eq!(
            evaluate(&watch(), &[obs(7_900, 150)], &state, 200),
            Decision::SuppressedCooldown {
                price: usd(7_900),
                retry_after: 3_700
            }
        );
        // Strictly lower price bypasses cooldown.
        assert!(matches!(
            evaluate(&watch(), &[obs(7_400, 150)], &state, 200),
            Decision::Alert { .. }
        ));
        // After cooldown the non-improving price alerts again.
        assert!(matches!(
            evaluate(&watch(), &[obs(7_900, 3_800)], &state, 3_900),
            Decision::Alert { .. }
        ));
    }

    #[test]
    fn invalid_watches_rejected() {
        let mut w = watch();
        w.target = None;
        w.drop_basis_points = None;
        assert!(matches!(
            evaluate(&w, &[obs(100, 100)], &AlertState::default(), 200),
            Decision::InvalidWatch(_)
        ));
        let mut w = watch();
        w.baseline = None;
        assert!(matches!(
            evaluate(&w, &[obs(100, 100)], &AlertState::default(), 200),
            Decision::InvalidWatch(_)
        ));
        let mut w = watch();
        w.drop_basis_points = Some(10_001);
        assert!(matches!(
            evaluate(&w, &[obs(100, 100)], &AlertState::default(), 200),
            Decision::InvalidWatch(_)
        ));
    }

    #[test]
    fn too_many_observations_rejected() {
        let many: Vec<Observation> = (0..=MAX_OBSERVATIONS as i64)
            .map(|i| obs(9_000, i))
            .collect();
        assert_eq!(
            evaluate(&watch(), &many, &AlertState::default(), 10_000),
            Decision::TooManyObservations
        );
    }

    #[test]
    fn money_validation() {
        assert!(Money::new(0, b"USD").is_err());
        assert!(Money::new(-5, b"USD").is_err());
        assert!(Money::new(100, b"usd").is_err());
        assert!(Money::new(100, b"US1").is_err());
        assert!(Money::new(100, b"USD").is_ok());
    }

    #[test]
    fn exact_target_boundary_alerts() {
        // At target exactly; drop is 2000 bp so both reasons fire.
        let d = evaluate(&watch(), &[obs(8_000, 100)], &AlertState::default(), 200);
        assert!(matches!(
            d,
            Decision::Alert {
                reason: AlertReason::TargetAndDropReached,
                ..
            }
        ));
    }

    #[test]
    fn invalid_public_amounts_fail_closed() {
        // Directly constructed (bypassing Money::new) negative price.
        let bad_obs = Observation {
            price: Money {
                minor: -1,
                currency: *b"USD",
            },
            observed_at: 100,
        };
        assert!(matches!(
            evaluate(&watch(), &[bad_obs], &AlertState::default(), 100),
            Decision::InvalidObservation(_)
        ));
        // Invalid target / baseline in the watch itself.
        let mut w = watch();
        w.target = Some(Money {
            minor: 0,
            currency: *b"USD",
        });
        assert!(matches!(
            evaluate(&w, &[obs(100, 100)], &AlertState::default(), 200),
            Decision::InvalidWatch(_)
        ));
        let mut w = watch();
        w.baseline = Some(Money {
            minor: -5,
            currency: *b"USD",
        });
        assert!(matches!(
            evaluate(&w, &[obs(100, 100)], &AlertState::default(), 200),
            Decision::InvalidWatch(_)
        ));
        let mut w = watch();
        w.target = Some(Money {
            minor: 100,
            currency: *b"usd",
        });
        assert!(matches!(
            evaluate(&w, &[obs(100, 100)], &AlertState::default(), 200),
            Decision::InvalidWatch(_)
        ));
    }

    #[test]
    fn invalid_prior_state_fails_closed() {
        let deal = [obs(7_500, 100)];
        for state in [
            AlertState {
                last_alert_at: Some(0),
                last_alert_price: Some(Money {
                    minor: -1,
                    currency: *b"USD",
                }),
            },
            AlertState {
                last_alert_at: None,
                last_alert_price: Some(usd(7_500)),
            },
            AlertState {
                last_alert_at: Some(0),
                last_alert_price: None,
            },
            AlertState {
                last_alert_at: Some(999_999),
                last_alert_price: Some(usd(7_500)),
            },
            AlertState {
                last_alert_at: Some(0),
                last_alert_price: Some(Money::new(7_500, b"EUR").unwrap()),
            },
        ] {
            assert!(
                matches!(
                    evaluate(&watch(), &deal, &state, 200),
                    Decision::InvalidState(_)
                ),
                "{state:?}"
            );
        }
    }

    #[test]
    fn conflicting_latest_observations_fail_closed_both_orders() {
        let a = obs(7_500, 100);
        let b = obs(9_500, 100);
        for input in [[a, b], [b, a]] {
            assert_eq!(
                evaluate(&watch(), &input, &AlertState::default(), 200),
                Decision::ConflictingObservations { observed_at: 100 }
            );
        }
        // Identical duplicates at the latest timestamp still alert.
        assert!(matches!(
            evaluate(&watch(), &[a, a], &AlertState::default(), 200),
            Decision::Alert { .. }
        ));
    }

    #[test]
    fn extreme_timestamps_never_panic() {
        let mut w = watch();
        w.max_staleness_secs = 60;
        let old = obs(7_500, i64::MIN);
        assert_eq!(
            evaluate(&w, &[old], &AlertState::default(), i64::MAX),
            Decision::UnknownStale {
                observed_at: i64::MIN
            }
        );
        // Fresh at the extreme end of the range still evaluates.
        let fresh = obs(7_500, i64::MAX - 10);
        assert!(matches!(
            evaluate(&w, &[fresh], &AlertState::default(), i64::MAX),
            Decision::Alert { .. }
        ));
        // Cooldown retry_after saturates instead of overflowing.
        let state = AlertState {
            last_alert_at: Some(i64::MAX - 10),
            last_alert_price: Some(usd(7_000)),
        };
        assert!(matches!(
            evaluate(&watch(), &[obs(7_500, i64::MAX - 5)], &state, i64::MAX - 5),
            Decision::SuppressedCooldown {
                retry_after: i64::MAX,
                ..
            }
        ));
    }

    #[test]
    fn dot_cooldown_elapsed_widened_at_max_clock() {
        // SR192-DOT-COOLDOWN-MAX: retry_after saturates to i64::MAX, but
        // suppression must compare actual elapsed time, not now < retry.
        let state = AlertState {
            last_alert_at: Some(i64::MAX - 1),
            last_alert_price: Some(usd(7_000)),
        };
        assert_eq!(
            evaluate(&watch(), &[obs(7_500, i64::MAX)], &state, i64::MAX),
            Decision::SuppressedCooldown {
                price: usd(7_500),
                retry_after: i64::MAX,
            }
        );
        // A truly lower price still bypasses cooldown at the max clock.
        assert!(matches!(
            evaluate(&watch(), &[obs(6_900, i64::MAX)], &state, i64::MAX),
            Decision::Alert { .. }
        ));
        // Exact cooldown boundary releases, even at the max clock.
        let boundary = AlertState {
            last_alert_at: Some(i64::MAX - 3_600),
            last_alert_price: Some(usd(7_000)),
        };
        assert!(matches!(
            evaluate(&watch(), &[obs(7_500, i64::MAX)], &boundary, i64::MAX),
            Decision::Alert { .. }
        ));
        let inside = AlertState {
            last_alert_at: Some(i64::MAX - 3_599),
            last_alert_price: Some(usd(7_000)),
        };
        assert!(matches!(
            evaluate(&watch(), &[obs(7_500, i64::MAX)], &inside, i64::MAX),
            Decision::SuppressedCooldown { .. }
        ));
    }
}
