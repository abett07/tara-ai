# SR-192 Price Monitoring and Deal Alerts — Closure Evidence

Status: Partial (unchanged). Local supplied-observation decision logic only.

## What was added

`src/price_watch_alert.rs` (registered `#[cfg(test)]` in `src/lib.rs`,
appended mod line only): a deterministic, pure evaluator for a
user-reviewed price watch against explicitly supplied, timestamped price
observations.

- Watch triggers: target price (alert at or below) and/or percentage
  drop from a supplied baseline, in basis points with checked integer
  arithmetic.
- Only the latest observation at or before `now` is considered; future
  observations are ignored, stale observations and currency mismatches
  yield explicit `Unknown*` decisions instead of guessed alerts.
- Expired watches never alert. Duplicate-price alerts are suppressed;
  a cooldown suppresses non-improving prices while a strictly lower
  price still alerts immediately.
- Inputs are bounded (label ≤128 bytes, ≤512 observations, positive
  amounts, uppercase three-letter currency) and invalid watches are
  rejected with a reason.

## What is NOT claimed

No live price fetching, merchant contact, scheduling, notification
delivery, cart preparation, purchasing, UI wiring, or independent
acceptance. Observations are supplied facts whose source is not
verified by this module. Requirement counts unchanged; release HOLD.

## Evidence

`evidence/muse2-sr192-price-watch/` — report.md, fail-first.log,
check.log, focused.log, full.log, commit.txt.
