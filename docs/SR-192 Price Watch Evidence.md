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

## Boundary repair (rev330, base ca4ffa9)

Independent boundary harness found 28 pass / 3 fail across SR-192+SR-193.
This repair, on top of cherry-picked 105fe11, fails closed on directly
constructed invalid public `Money` amounts (negative/zero/malformed
currency) in target, baseline, observations and prior alert state;
validates prior state consistency (time+price together, not future,
currency matches watch); uses widened i128 timestamp arithmetic so
extreme supplied timestamps cannot overflow; and rejects contradictory
latest-timestamp observations instead of letting input order pick a
price. Adversarial tests cover each case in both input orders.
Evidence: `evidence/muse2-sr192-sr193-repair/`. Still Partial, counts
unchanged, no live fetch/notify/purchase.

## Dot remainder repair (base e6d0c26)

Dot independent QA on 859edb9 (23 pass / 1 fail) found
SR192-DOT-COOLDOWN-MAX: at `now=i64::MAX`, a non-improving price one
second after the prior alert escaped a 30s cooldown because
`retry_after` saturated to `i64::MAX` and `now < retry_after` was
false. Cooldown suppression now compares actual elapsed time in
widened i128 arithmetic; the saturated `retry_after` is display only.
Exact-boundary release and the strictly-lower-price cooldown bypass
are preserved and tested at the max clock. Evidence:
`evidence/muse2-sr192-sr193-dot-remainder/`. Still Partial, counts
unchanged, no live fetch/notify/purchase, independent Dot rerun
pending.
