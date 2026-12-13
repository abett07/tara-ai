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

## Boundary repair (rev330, base ca4ffa9)

Independent boundary harness found 28 pass / 3 fail across SR-192+SR-193.
This repair, on top of cherry-picked 29737a7, rejects contradictory
same-timestamp availability facts in either input order instead of
inventing an order-dependent restock; only strictly earlier agreeing
facts prove a `Restocked` transition, and a conflicting most-recent
prior group fails closed; prior alert state is validated for
consistency (all fields together, quantity in range, not future,
observed not after firing). Adversarial tests cover each case.
Evidence: `evidence/muse2-sr192-sr193-repair/`. Still Partial, counts
unchanged, no live fetch/notify/purchase.

## Dot remainder repair (base e6d0c26)

Dot independent QA on 859edb9 (21 pass / 2 fail) found
SR193-DOT-UNKNOWN-QTY-DEDUP and SR193-DOT-STALE-MAX. Prior event
identity is now (`last_alert_at`, `last_alert_observed_at`) with
quantity legitimately unknown (`None`), so repeating a valid
unknown-quantity alert suppresses as duplicate, while partial
malformed prior state (one time only, or quantity without a complete
event, or zero/out-of-range quantity) still fails closed. Freshness
and cooldown elapsed times use widened i128 subtraction, so an
observation at `i64::MIN` evaluated at `i64::MAX` is stale even with
`max_staleness_secs=i64::MAX`; exact-boundary freshness is preserved.
Evidence: `evidence/muse2-sr192-sr193-dot-remainder/`. Still Partial,
counts unchanged, no live fetch/notify/purchase, independent Dot
rerun pending.
