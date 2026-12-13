# SR-193 Product Availability and Restock Monitoring — Closure Evidence

Status: Partial (unchanged). Local supplied-observation decision logic only.

## What was added

`src/restock_alert.rs` (registered `#[cfg(test)]` in `src/lib.rs`,
appended mod line only): a deterministic, pure evaluator for a
user-reviewed availability watch against explicitly supplied,
timestamped availability observations.

- Latest usable observation (at or before `now`) decides; future
  observations are ignored, stale or unknown-status observations yield
  explicit `Unknown*` decisions instead of guessed alerts.
- A supplied out-of-stock → in-stock transition alerts as `Restocked`;
  first-seen in-stock alerts honestly as `Available`; supplied
  low-stock alerts only when the watch opts in.
- Minimum-quantity threshold: values above 1 require a supplied
  quantity at or above it; a known zero quantity never alerts.
- Expired watches never alert. Duplicate observations are suppressed;
  a cooldown suppresses repeats unless the supplied quantity increased.
- Inputs are bounded (label ≤128 bytes, ≤512 observations, quantity
  ≤1,000,000) and invalid watches are rejected with a reason.

## What is NOT claimed

No live availability fetching, merchant contact, scheduling,
notification delivery, cart preparation, purchasing, UI wiring, or
independent acceptance. Observations are supplied facts whose source
is not verified by this module. Requirement counts unchanged;
release HOLD.

## Evidence

`evidence/muse2-sr193-restock-alert/` — report.md, fail-first.log,
check.log, focused.log, full.log, commit.txt.
