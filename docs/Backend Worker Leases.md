# Backend worker leases

Owned files are src/backend_worker.rs and tests/backend_worker.rs. This additive service
is intentionally independent of lead app/storage/run integration. Base is 84b48b4.
Requirement slices are SR-003, SR-061–064 and the no-replay security boundary.
The existing schedule::tick remains proposal-only. No background service is installed.

## Integration order and authority

1. Lead adds the module declaration, then calls migrate on its already migrated SQLite
   connection with foreign keys enabled. Existing tables, user_version, approvals,
   events and run history are preserved.
2. Scheduling uses the existing schedule::tick. It creates proposals; it must not start
   callbacks. Exact individual approval still flows through runs::decide.
3. Lead calls runs::execute_with_capacity with its current authority/context checks.
   Only a returned Reason/Tool claim may be attached with attach(run, exact claim,
   worker instance ID, now). Attach verifies the durable running row and claim in an
   IMMEDIATE transaction. Unique run_id prevents double dispatch even by another process.
4. Only after attach succeeds may the selected registered executor be passed to dispatch. Its transactional one-use dispatch event fences a second callback.
   Heartbeat every <=10 seconds with an independent connection, honor a false heartbeat
   or cancel_requested immediately, and poll the bounded one-result channel. No generic
   provider authorization or external tool authority is created by this API.
5. Call finish to fence the worker result, then the existing runs::finish_reason with the
   original run claim. The authoritative history and plan transition remain in the lead
   run service. A crash in between leaves the original run to expire as unknown.
6. Cancellation sets the shared stop flag. request_cancel checks bot ownership and stops
   lease renewal/completion. recover returns expired run IDs once and quarantines their
   worker slots. Lead must apply its existing unknown/plan transition. Neither method
   requeues or renews expired work.

## Bounds and remaining integration gates

At most two active or quarantined claims; each lease is 30 seconds, cannot exceed the
original run deadline, and cannot renew backwards in time. An original deadline over one
hour away is refused. Tokens and worker IDs are 128-bit hex. Terminal or uncertain run IDs
cannot attach again. Each callback gets a 1-channel output and <=300-second wall budget,
with <=2 MiB successful output. Cancellation is cooperative; the service cannot kill an
arbitrary thread. A timed-out or dropped callback may still be executing, so it remains
unknown and consumes a slot. Clearing quarantine requires explicit owner reconciliation;
no automatic replay or unattended daemon exists.

Native Store integration and plan-terminal reconciliation are lead-owned pending work,
not claimed end-to-end background operation. Actual provider/tool callbacks are intentionally
absent. Tests use synthetic SQLite runs and registered local closures. Full independent
review is deferred. Use CARGO_TARGET_DIR on the secondary SSD.

## Verified checkpoint evidence

Five focused worker tests pass, including competing independent SQLite connections
attaching the same run, restart/no-replay, one-use dispatch, cancellation, heartbeat
fencing and cooperative callback exit. All-target offline compilation passes. Nine
existing schedule tests also pass, including competing proposal workers and durable
occurrence/restart rules. Log paths share the evidence directory above:
worker-tests.log, worker-check.log and schedule-tests.log. This validates backend APIs
and compatibility with the existing proposal schedule logic; it does not certify a
live application worker or externally acting service.
