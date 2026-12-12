# Worker runtime integration

Port of 363de49 onto integrated 37237bd plus native auth 34f1428.
Existing run claim, exact approval verification, ownership, context, workspace
pause and worker lease reservation now occur in one IMMEDIATE transaction.
The native app pulses its own process-bound leases while polling streams.
The original five-minute run deadline is never extended. Cancellation,
pause or lost lease stops local streams cooperatively; cancellation is not
proof that a remote action stopped. Completion updates the worker lease and
existing authoritative run/history/plan terminal state in one transaction.

Expiry recovery quarantines the worker and marks the run unknown. Unknown
leases retain capacity because work may still exist. No automatic retries,
scheduler behavior changes, installed service or daemon. Existing local and
cached operations keep their existing transactional paths. Two occupied
worker slots bound dispatch globally; external tools retain existing serial
constraints. DB failure conservatively stops a local stream.

Verification: 316 library tests passed, 2 pre-existing ignored. Includes
original worker concurrency/restart/dispatch tests and new real-run expiry
and cancellation tests, plus existing pause/exact approval/schedule/native
control tests. First focused run caught a missing legacy-fixture migration;
fixed before successful regression. Evidence: secondary SSD
`evidence/integration-20261212/runtime-regression.log`.

Remaining: no user-facing reconciliation action to release quarantined worker
capacity; no claim of verified remote cancellation or multi-host execution.
Existing standalone callback executor remains available for registered local
executors; providers continue through existing approved stream dispatch.
No synthetic provider score or live external action was run.

Overlaps requiring lead review: src/runs.rs, src/storage.rs, src/app.rs,
src/lib.rs. New backend_worker.rs owns additive tables only. Base remains
37237bd; lead's concurrent uncommitted dashboard/document changes untouched.

## Cumulative stabilization update
The final connector integration checkpoint adds an explicit owner-only backend
quarantine reconciliation API with exact run/owner/last-observation snapshot,
confirmed stop acknowledgement and supplied bounded evidence. It records a
separate immutable reconciliation row/event, releases capacity, and preserves the
original unknown outcome forever. Only a new separately approved proposal may
run. Native reconciliation UI remains lead-owned. Quarantined workers also count
for existing agent/tool serial exclusion until reconciliation, not just total
capacity. Tests cover blocked same-agent work, wrong-owner/unconfirmed rejection
and fresh dispatch only after exact acknowledgement. No stop evidence is invented.
