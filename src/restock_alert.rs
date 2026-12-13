//! SR-193: local product-availability and restock-alert decisions from
//! explicitly supplied observations.
//!
//! Given a user-reviewed availability watch and a bounded list of
//! supplied, timestamped availability observations, this module
//! deterministically decides whether a restock/availability alert is
//! warranted, suppressed (cooldown / duplicate), stale, expired, or
//! unknown for lack of usable facts. A transition from a supplied
//! out-of-stock observation to in-stock is reported as a restock; a
//! first-seen in-stock observation is reported as available, never
//! dressed up as a verified restock.
//!
//! It never fetches live availability, contacts a merchant, sends a
//! notification, prepares a cart, or purchases anything. Unknown,
//! stale, or future-dated facts yield an explicit non-alert decision
//! instead of a guessed alert. SR-193 remains Partial: no live stock
//! source, notification delivery, scheduling, UI wiring, or
//! independent acceptance is claimed.

/// Maximum observations accepted in one evaluation.
pub const MAX_OBSERVATIONS: usize = 512;
/// Maximum watch label length in bytes.
pub const MAX_LABEL_BYTES: usize = 128;
/// Maximum quantity accepted in one observation.
pub const MAX_QUANTITY: u32 = 1_000_000;

/// Supplied availability status for one observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    /// In stock; quantity may be unknown (`None`).
    InStock {
        quantity: Option<u32>,
    },
    /// In stock but flagged low by the supplied source.
    LowStock {
        quantity: Option<u32>,
    },
    OutOfStock,
    /// Supplied source could not determine availability.
    Unknown,
}

impl Availability {
    fn quantity(self) -> Option<u32> {
        match self {
            Availability::InStock { quantity } | Availability::LowStock { quantity } => quantity,
            Availability::OutOfStock | Availability::Unknown => None,
        }
    }
    fn is_available(self) -> bool {
        matches!(
            self,
            Availability::InStock { .. } | Availability::LowStock { .. }
        )
    }
}

/// A user-reviewed availability watch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestockWatch {
    pub label: String,
    /// Minimum known quantity required to alert. `1` alerts on any
    /// in-stock observation, including unknown quantity; values above
    /// `1` require a supplied quantity at or above the threshold.
    pub min_quantity: u32,
    /// Alert on supplied low-stock observations too.
    pub alert_on_low_stock: bool,
    /// Minimum seconds between alerts without a quantity increase.
    pub cooldown_secs: i64,
    /// Observations older than this many seconds are stale.
    pub max_staleness_secs: i64,
    /// Optional expiry (unix seconds); at/after it the watch is expired.
    pub expires_at: Option<i64>,
}

impl RestockWatch {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.label.is_empty() || self.label.len() > MAX_LABEL_BYTES {
            return Err("label must be 1..=128 bytes");
        }
        if self.min_quantity == 0 || self.min_quantity > MAX_QUANTITY {
            return Err("min quantity must be 1..=1000000");
        }
        if self.cooldown_secs < 0 {
            return Err("cooldown must not be negative");
        }
        if self.max_staleness_secs <= 0 {
            return Err("max staleness must be positive");
        }
        Ok(())
    }
}

/// One supplied availability observation. `observed_at` is unix seconds
/// as supplied by the caller; the module does not verify the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub availability: Availability,
    pub observed_at: i64,
}

/// Prior alert bookkeeping supplied by the caller for dedup/cooldown.
/// `last_alert_at` + `last_alert_observed_at` identify the prior event;
/// `last_alert_quantity` may be `None` for an unknown-quantity alert.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlertState {
    pub last_alert_at: Option<i64>,
    pub last_alert_quantity: Option<u32>,
    pub last_alert_observed_at: Option<i64>,
}

/// Why an alert fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertReason {
    /// Latest usable observation is in stock after a supplied
    /// out-of-stock observation.
    Restocked,
    /// Latest usable observation is in stock with no supplied prior
    /// out-of-stock observation to prove a restock transition.
    Available,
    /// Latest usable observation is supplied low stock.
    LowStockAvailable,
}

/// Deterministic decision for one evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Alert {
        reason: AlertReason,
        quantity: Option<u32>,
        observed_at: i64,
    },
    NoAlertOutOfStock {
        observed_at: i64,
    },
    NoAlertBelowMinQuantity {
        quantity: Option<u32>,
        observed_at: i64,
    },
    NoAlertLowStockNotWatched {
        observed_at: i64,
    },
    SuppressedDuplicate {
        observed_at: i64,
    },
    SuppressedCooldown {
        observed_at: i64,
    },
    UnknownNoObservation,
    UnknownStale {
        observed_at: i64,
    },
    UnknownStatus {
        observed_at: i64,
    },
    Expired,
    Invalid(&'static str),
    /// Same-timestamp observations contradict each other; fail closed
    /// rather than letting input order invent a restock transition.
    ConflictingObservations {
        observed_at: i64,
    },
}

/// Evaluate `watch` against supplied `observations` at `now` (unix
/// seconds). Only observations at or before `now` are usable; the
/// latest usable one decides, with the previous usable one used only
/// to distinguish a restock transition from first-seen availability.
pub fn evaluate(
    watch: &RestockWatch,
    observations: &[Observation],
    state: &AlertState,
    now: i64,
) -> Decision {
    if let Err(e) = watch.validate() {
        return Decision::Invalid(e);
    }
    if observations.len() > MAX_OBSERVATIONS {
        return Decision::Invalid("too many observations");
    }
    if observations
        .iter()
        .any(|o| o.availability.quantity().is_some_and(|q| q > MAX_QUANTITY))
    {
        return Decision::Invalid("quantity exceeds maximum");
    }
    // Prior event identity is (last_alert_at, last_alert_observed_at);
    // quantity is a fact about that event and may legitimately be
    // unknown (`None`) when the alert fired on an unknown-quantity
    // observation. Partial identity (only one time, or a quantity with
    // no complete event) is malformed and fails closed.
    match (state.last_alert_at, state.last_alert_observed_at) {
        (None, None) => {
            if state.last_alert_quantity.is_some() {
                return Decision::Invalid("last alert quantity without a prior alert event");
            }
        }
        (Some(last_at), Some(last_obs)) => {
            if state
                .last_alert_quantity
                .is_some_and(|q| q == 0 || q > MAX_QUANTITY)
            {
                return Decision::Invalid("last alert quantity is invalid");
            }
            if last_at > now || last_obs > now {
                return Decision::Invalid("last alert state is in the future");
            }
            if last_obs > last_at {
                return Decision::Invalid("last alert observed after it fired");
            }
        }
        _ => {
            return Decision::Invalid(
                "last alert time and observed time must be supplied together",
            );
        }
    }
    if watch.expires_at.is_some_and(|exp| now >= exp) {
        return Decision::Expired;
    }
    let mut usable: Vec<&Observation> = observations
        .iter()
        .filter(|o| o.observed_at <= now)
        .collect();
    if usable.is_empty() {
        return Decision::UnknownNoObservation;
    }
    usable.sort_by_key(|o| o.observed_at);
    let latest = usable[usable.len() - 1];
    if usable
        .iter()
        .filter(|o| o.observed_at == latest.observed_at)
        .any(|o| o.availability != latest.availability)
    {
        return Decision::ConflictingObservations {
            observed_at: latest.observed_at,
        };
    }
    // Widened arithmetic: saturating subtraction would cap a true
    // elapsed span beyond i64::MAX at the bound itself and fake
    // freshness when max_staleness_secs is i64::MAX.
    if (now as i128) - (latest.observed_at as i128) > (watch.max_staleness_secs as i128) {
        return Decision::UnknownStale {
            observed_at: latest.observed_at,
        };
    }
    match latest.availability {
        Availability::Unknown => {
            return Decision::UnknownStatus {
                observed_at: latest.observed_at,
            };
        }
        Availability::OutOfStock => {
            return Decision::NoAlertOutOfStock {
                observed_at: latest.observed_at,
            };
        }
        Availability::LowStock { .. } if !watch.alert_on_low_stock => {
            return Decision::NoAlertLowStockNotWatched {
                observed_at: latest.observed_at,
            };
        }
        _ => {}
    }
    debug_assert!(latest.availability.is_available());
    let quantity = latest.availability.quantity();
    // A known zero quantity contradicts an in-stock flag; treat the
    // supplied facts as below any positive threshold.
    let meets = match quantity {
        Some(q) => q >= watch.min_quantity,
        None => watch.min_quantity <= 1,
    };
    if !meets {
        return Decision::NoAlertBelowMinQuantity {
            quantity,
            observed_at: latest.observed_at,
        };
    }
    if state.last_alert_observed_at == Some(latest.observed_at)
        && state.last_alert_quantity == quantity
    {
        return Decision::SuppressedDuplicate {
            observed_at: latest.observed_at,
        };
    }
    if let Some(last_at) = state.last_alert_at {
        let quantity_increased = match (quantity, state.last_alert_quantity) {
            (Some(q), Some(prev)) => q > prev,
            _ => false,
        };
        if (now as i128) - (last_at as i128) < (watch.cooldown_secs as i128) && !quantity_increased
        {
            return Decision::SuppressedCooldown {
                observed_at: latest.observed_at,
            };
        }
    }
    let reason = match latest.availability {
        Availability::LowStock { .. } => AlertReason::LowStockAvailable,
        _ => {
            // Only strictly earlier facts can prove a transition, and
            // the most recent strictly-earlier non-Unknown timestamp
            // group must agree with itself.
            let prior: Vec<&&Observation> = usable
                .iter()
                .filter(|o| {
                    o.observed_at < latest.observed_at && o.availability != Availability::Unknown
                })
                .collect();
            match prior.iter().map(|o| o.observed_at).max() {
                None => AlertReason::Available,
                Some(prior_at) => {
                    let group: Vec<Availability> = prior
                        .iter()
                        .filter(|o| o.observed_at == prior_at)
                        .map(|o| o.availability)
                        .collect();
                    if group.iter().any(|a| *a != group[0]) {
                        return Decision::ConflictingObservations {
                            observed_at: prior_at,
                        };
                    }
                    if group[0] == Availability::OutOfStock {
                        AlertReason::Restocked
                    } else {
                        AlertReason::Available
                    }
                }
            }
        }
    };
    Decision::Alert {
        reason,
        quantity,
        observed_at: latest.observed_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch() -> RestockWatch {
        RestockWatch {
            label: "widget".into(),
            min_quantity: 1,
            alert_on_low_stock: true,
            cooldown_secs: 3600,
            max_staleness_secs: 900,
            expires_at: None,
        }
    }
    fn obs(a: Availability, at: i64) -> Observation {
        Observation {
            availability: a,
            observed_at: at,
        }
    }
    const NOW: i64 = 1_000_000;

    #[test]
    fn restock_transition_alerts() {
        let d = evaluate(
            &watch(),
            &[
                obs(Availability::OutOfStock, NOW - 600),
                obs(Availability::InStock { quantity: Some(5) }, NOW - 60),
            ],
            &AlertState::default(),
            NOW,
        );
        assert_eq!(
            d,
            Decision::Alert {
                reason: AlertReason::Restocked,
                quantity: Some(5),
                observed_at: NOW - 60
            }
        );
    }

    #[test]
    fn first_seen_in_stock_is_available_not_restocked() {
        let d = evaluate(
            &watch(),
            &[obs(Availability::InStock { quantity: None }, NOW - 10)],
            &AlertState::default(),
            NOW,
        );
        assert!(matches!(
            d,
            Decision::Alert {
                reason: AlertReason::Available,
                quantity: None,
                ..
            }
        ));
    }

    #[test]
    fn out_of_stock_and_unknown_never_alert() {
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::OutOfStock, NOW - 10)],
                &AlertState::default(),
                NOW
            ),
            Decision::NoAlertOutOfStock { .. }
        ));
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::Unknown, NOW - 10)],
                &AlertState::default(),
                NOW
            ),
            Decision::UnknownStatus { .. }
        ));
    }

    #[test]
    fn future_ignored_and_stale_unknown() {
        assert_eq!(
            evaluate(
                &watch(),
                &[obs(Availability::InStock { quantity: Some(9) }, NOW + 60)],
                &AlertState::default(),
                NOW
            ),
            Decision::UnknownNoObservation
        );
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::InStock { quantity: Some(9) }, NOW - 901)],
                &AlertState::default(),
                NOW
            ),
            Decision::UnknownStale { .. }
        ));
    }

    #[test]
    fn latest_usable_decides_regardless_of_input_order() {
        let d = evaluate(
            &watch(),
            &[
                obs(Availability::InStock { quantity: Some(3) }, NOW - 60),
                obs(Availability::OutOfStock, NOW - 600),
            ],
            &AlertState::default(),
            NOW,
        );
        assert!(matches!(
            d,
            Decision::Alert {
                reason: AlertReason::Restocked,
                ..
            }
        ));
    }

    #[test]
    fn min_quantity_requires_known_sufficient_quantity() {
        let mut w = watch();
        w.min_quantity = 4;
        assert!(matches!(
            evaluate(
                &w,
                &[obs(Availability::InStock { quantity: Some(3) }, NOW - 10)],
                &AlertState::default(),
                NOW
            ),
            Decision::NoAlertBelowMinQuantity { .. }
        ));
        assert!(matches!(
            evaluate(
                &w,
                &[obs(Availability::InStock { quantity: None }, NOW - 10)],
                &AlertState::default(),
                NOW
            ),
            Decision::NoAlertBelowMinQuantity { quantity: None, .. }
        ));
        assert!(matches!(
            evaluate(
                &w,
                &[obs(Availability::InStock { quantity: Some(4) }, NOW - 10)],
                &AlertState::default(),
                NOW
            ),
            Decision::Alert { .. }
        ));
    }

    #[test]
    fn zero_quantity_in_stock_does_not_alert() {
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::InStock { quantity: Some(0) }, NOW - 10)],
                &AlertState::default(),
                NOW
            ),
            Decision::NoAlertBelowMinQuantity { .. }
        ));
    }

    #[test]
    fn low_stock_respects_watch_flag() {
        let o = [obs(Availability::LowStock { quantity: Some(2) }, NOW - 10)];
        assert!(matches!(
            evaluate(&watch(), &o, &AlertState::default(), NOW),
            Decision::Alert {
                reason: AlertReason::LowStockAvailable,
                ..
            }
        ));
        let mut w = watch();
        w.alert_on_low_stock = false;
        assert!(matches!(
            evaluate(&w, &o, &AlertState::default(), NOW),
            Decision::NoAlertLowStockNotWatched { .. }
        ));
    }

    #[test]
    fn expired_watch_never_alerts() {
        let mut w = watch();
        w.expires_at = Some(NOW);
        assert_eq!(
            evaluate(
                &w,
                &[obs(Availability::InStock { quantity: Some(5) }, NOW - 10)],
                &AlertState::default(),
                NOW
            ),
            Decision::Expired
        );
    }

    #[test]
    fn duplicate_suppressed() {
        let state = AlertState {
            last_alert_at: Some(NOW - 30),
            last_alert_quantity: Some(5),
            last_alert_observed_at: Some(NOW - 60),
        };
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::InStock { quantity: Some(5) }, NOW - 60)],
                &state,
                NOW
            ),
            Decision::SuppressedDuplicate { .. }
        ));
    }

    #[test]
    fn cooldown_suppresses_unless_quantity_increased() {
        let state = AlertState {
            last_alert_at: Some(NOW - 30),
            last_alert_quantity: Some(5),
            last_alert_observed_at: Some(NOW - 120),
        };
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::InStock { quantity: Some(5) }, NOW - 60)],
                &state,
                NOW
            ),
            Decision::SuppressedCooldown { .. }
        ));
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::InStock { quantity: Some(8) }, NOW - 60)],
                &state,
                NOW
            ),
            Decision::Alert { .. }
        ));
    }

    #[test]
    fn cooldown_elapsed_alerts_again() {
        let state = AlertState {
            last_alert_at: Some(NOW - 3600),
            last_alert_quantity: Some(5),
            last_alert_observed_at: Some(NOW - 3700),
        };
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(Availability::InStock { quantity: Some(5) }, NOW - 60)],
                &state,
                NOW
            ),
            Decision::Alert { .. }
        ));
    }

    #[test]
    fn invalid_inputs_rejected() {
        let mut w = watch();
        w.label = String::new();
        assert!(matches!(
            evaluate(&w, &[], &AlertState::default(), NOW),
            Decision::Invalid(_)
        ));
        let mut w = watch();
        w.min_quantity = 0;
        assert!(matches!(
            evaluate(&w, &[], &AlertState::default(), NOW),
            Decision::Invalid(_)
        ));
        let many: Vec<Observation> = (0..=MAX_OBSERVATIONS)
            .map(|i| obs(Availability::OutOfStock, NOW - i as i64))
            .collect();
        assert!(matches!(
            evaluate(&watch(), &many, &AlertState::default(), NOW),
            Decision::Invalid(_)
        ));
        assert!(matches!(
            evaluate(
                &watch(),
                &[obs(
                    Availability::InStock {
                        quantity: Some(MAX_QUANTITY + 1)
                    },
                    NOW - 10
                )],
                &AlertState::default(),
                NOW
            ),
            Decision::Invalid(_)
        ));
    }

    #[test]
    fn unknown_prior_does_not_prove_restock() {
        let d = evaluate(
            &watch(),
            &[
                obs(Availability::Unknown, NOW - 600),
                obs(Availability::InStock { quantity: Some(2) }, NOW - 60),
            ],
            &AlertState::default(),
            NOW,
        );
        assert!(matches!(
            d,
            Decision::Alert {
                reason: AlertReason::Available,
                ..
            }
        ));
    }

    #[test]
    fn conflicting_same_time_fails_closed_both_orders() {
        let a = obs(Availability::OutOfStock, NOW - 10);
        let b = obs(Availability::InStock { quantity: Some(2) }, NOW - 10);
        for input in [[a, b], [b, a]] {
            assert_eq!(
                evaluate(&watch(), &input, &AlertState::default(), NOW),
                Decision::ConflictingObservations {
                    observed_at: NOW - 10
                }
            );
        }
        // Identical duplicates agree and still alert (Available, since
        // no strictly earlier out-of-stock fact exists).
        assert!(matches!(
            evaluate(&watch(), &[b, b], &AlertState::default(), NOW),
            Decision::Alert {
                reason: AlertReason::Available,
                ..
            }
        ));
        // Differing quantities at one timestamp also conflict.
        let c = obs(Availability::InStock { quantity: Some(5) }, NOW - 10);
        assert!(matches!(
            evaluate(&watch(), &[b, c], &AlertState::default(), NOW),
            Decision::ConflictingObservations { .. }
        ));
    }

    #[test]
    fn conflicting_prior_group_cannot_prove_restock() {
        let d = evaluate(
            &watch(),
            &[
                obs(Availability::OutOfStock, NOW - 600),
                obs(Availability::InStock { quantity: Some(3) }, NOW - 600),
                obs(Availability::InStock { quantity: Some(5) }, NOW - 60),
            ],
            &AlertState::default(),
            NOW,
        );
        assert_eq!(
            d,
            Decision::ConflictingObservations {
                observed_at: NOW - 600
            }
        );
        // A later agreeing strictly-earlier group supersedes an older
        // conflict: out-of-stock at -300 proves the restock.
        let d = evaluate(
            &watch(),
            &[
                obs(Availability::OutOfStock, NOW - 600),
                obs(Availability::InStock { quantity: Some(3) }, NOW - 600),
                obs(Availability::OutOfStock, NOW - 300),
                obs(Availability::InStock { quantity: Some(5) }, NOW - 60),
            ],
            &AlertState::default(),
            NOW,
        );
        assert!(matches!(
            d,
            Decision::Alert {
                reason: AlertReason::Restocked,
                ..
            }
        ));
    }

    #[test]
    fn invalid_prior_state_fails_closed() {
        let input = [obs(Availability::InStock { quantity: Some(5) }, NOW - 60)];
        // Unknown quantity with a complete event identity is valid
        // (see dot_unknown_quantity_prior_event_dedups_and_partials_reject);
        // partial identity remains invalid.
        for state in [
            AlertState {
                last_alert_at: Some(NOW - 30),
                last_alert_quantity: Some(5),
                last_alert_observed_at: None,
            },
            AlertState {
                last_alert_at: Some(NOW - 30),
                last_alert_quantity: Some(0),
                last_alert_observed_at: Some(NOW - 60),
            },
            AlertState {
                last_alert_at: Some(NOW - 30),
                last_alert_quantity: Some(MAX_QUANTITY + 1),
                last_alert_observed_at: Some(NOW - 60),
            },
            AlertState {
                last_alert_at: Some(NOW + 30),
                last_alert_quantity: Some(5),
                last_alert_observed_at: Some(NOW - 60),
            },
            AlertState {
                last_alert_at: Some(NOW - 90),
                last_alert_quantity: Some(5),
                last_alert_observed_at: Some(NOW - 60),
            },
        ] {
            assert!(
                matches!(
                    evaluate(&watch(), &input, &state, NOW),
                    Decision::Invalid(_)
                ),
                "{state:?}"
            );
        }
    }

    #[test]
    fn extreme_timestamps_never_panic() {
        let mut w = watch();
        w.max_staleness_secs = 60;
        assert_eq!(
            evaluate(
                &w,
                &[obs(Availability::InStock { quantity: Some(2) }, i64::MIN)],
                &AlertState::default(),
                i64::MAX,
            ),
            Decision::UnknownStale {
                observed_at: i64::MIN
            }
        );
        assert!(matches!(
            evaluate(
                &w,
                &[obs(
                    Availability::InStock { quantity: Some(2) },
                    i64::MAX - 10
                )],
                &AlertState::default(),
                i64::MAX,
            ),
            Decision::Alert { .. }
        ));
    }

    #[test]
    fn dot_unknown_quantity_prior_event_dedups_and_partials_reject() {
        // SR193-DOT-UNKNOWN-QTY-DEDUP: quantity None is a valid prior
        // event identity (alert time + observed time), not absent state.
        let unknown = obs(Availability::InStock { quantity: None }, NOW);
        assert_eq!(
            evaluate(&watch(), &[unknown], &AlertState::default(), NOW),
            Decision::Alert {
                reason: AlertReason::Available,
                quantity: None,
                observed_at: NOW,
            }
        );
        let prior = AlertState {
            last_alert_at: Some(NOW),
            last_alert_quantity: None,
            last_alert_observed_at: Some(NOW),
        };
        assert_eq!(
            evaluate(&watch(), &[unknown], &prior, NOW + 10),
            Decision::SuppressedDuplicate { observed_at: NOW }
        );
        // A later unknown-quantity event after cooldown alerts again.
        let old_prior = AlertState {
            last_alert_at: Some(NOW - 7_200),
            last_alert_quantity: None,
            last_alert_observed_at: Some(NOW - 7_200),
        };
        assert!(matches!(
            evaluate(&watch(), &[unknown], &old_prior, NOW),
            Decision::Alert { quantity: None, .. }
        ));
        // Partial malformed prior state still fails closed.
        for partial in [
            AlertState {
                last_alert_at: Some(NOW),
                last_alert_quantity: None,
                last_alert_observed_at: None,
            },
            AlertState {
                last_alert_at: None,
                last_alert_quantity: None,
                last_alert_observed_at: Some(NOW),
            },
            AlertState {
                last_alert_at: None,
                last_alert_quantity: Some(2),
                last_alert_observed_at: None,
            },
            AlertState {
                last_alert_at: Some(NOW),
                last_alert_quantity: Some(2),
                last_alert_observed_at: None,
            },
            AlertState {
                last_alert_at: None,
                last_alert_quantity: Some(2),
                last_alert_observed_at: Some(NOW),
            },
            AlertState {
                last_alert_at: Some(NOW),
                last_alert_quantity: Some(0),
                last_alert_observed_at: Some(NOW),
            },
        ] {
            assert!(
                matches!(
                    evaluate(&watch(), &[unknown], &partial, NOW),
                    Decision::Invalid(_)
                ),
                "partial state must reject: {partial:?}"
            );
        }
    }

    #[test]
    fn dot_staleness_elapsed_widened_beyond_max_bound() {
        // SR193-DOT-STALE-MAX: true elapsed (MAX - MIN) exceeds even a
        // maximum staleness bound; saturation must not fake freshness.
        let mut w = watch();
        w.max_staleness_secs = i64::MAX;
        assert_eq!(
            evaluate(
                &w,
                &[obs(Availability::InStock { quantity: Some(1) }, i64::MIN)],
                &AlertState::default(),
                i64::MAX,
            ),
            Decision::UnknownStale {
                observed_at: i64::MIN
            }
        );
        // Exact boundary at the maximum bound stays fresh.
        assert!(matches!(
            evaluate(
                &w,
                &[obs(Availability::InStock { quantity: Some(1) }, 0)],
                &AlertState::default(),
                i64::MAX,
            ),
            Decision::Alert { .. }
        ));
        // Ordinary exact boundary at the max clock stays fresh; +1 stale.
        let mut w = watch();
        w.max_staleness_secs = 60;
        assert!(matches!(
            evaluate(
                &w,
                &[obs(
                    Availability::InStock { quantity: Some(1) },
                    i64::MAX - 60
                )],
                &AlertState::default(),
                i64::MAX,
            ),
            Decision::Alert { .. }
        ));
        assert_eq!(
            evaluate(
                &w,
                &[obs(
                    Availability::InStock { quantity: Some(1) },
                    i64::MAX - 61
                )],
                &AlertState::default(),
                i64::MAX,
            ),
            Decision::UnknownStale {
                observed_at: i64::MAX - 61
            }
        );
    }
}
