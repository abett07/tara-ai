# Calendar offline reference adapter
Executable stdlib-only fake-transport reference, not the Rust/native connector.
No OAuth, credentials, network client, UI hook, actual account or durable ledger.
Implements the stricter current UI contract (14 days, 20 events, exact primary GET,
calendar.events.readonly only, no auto pagination), exact local owner/chat/grant/
revision/pause/approval/expiry matching, exact registered review binding, process-local one-use consumption and
response recheck/projection. It does not establish trusted clock, durable atomic
admission, independent authority, concurrency with real revocation or live
transport. The injected context and transport are fixtures, not trusted services.
The date/time projection rejects out-of-window events rather than silently clipping.
Test run under separate network namespace with read-only source mount.

Identity and clock fields require exact integer types: bool and float aliases are rejected.

Response framing requires UTF-8, exact integer HTTP 200, valid Unicode scalar text, and matching all-day or timed endpoint kinds.

Fixture response context must not move backward relative to admission. Timed event strings use a bounded RFC3339 subset (T separator, minute-resolution offsets and up to six fractional digits). Non-Response objects fail closed. This is not trusted clock or network enforcement.

Optional disposable SQLite ledger: consumes an approved review before the fake send, rejects replay across reopened adapters and concurrent connections, and retains consumption on a failed response. The default remains process-local. This does not protect against deletion, database rollback, forged registrations, or an external effect/revocation race; no production authority or trusted witness is implemented.

Fixture ledger creation uses owner-only mode0600; existing nonregular, symlink, hardlink and unsafe-mode files are rejected. Open-existing mode refuses automatic recreation during consumption. This metadata precheck is not race-resistant path resolution, external custody or rollback protection.

A failed policy-context read or unrecognized context object is denied before dispatch or response publication. Failure after fake dispatch retains the consumed review. This is fixture behavior, not an actual policy authority.

Explicit restart mode ledger_create=False requires an existing ledger and exact expected consumed-table schema. No implicit recreation on reopen. Initialization mode is fixture-only and still cannot prove continuity against deletion or rollback of the entire store.

The disposable ledger requires the exact known schema and no extra schema objects. Validation repeats inside the consumption write transaction; a trigger that deletes consumed rows is rejected before fake dispatch. This does not establish protection against whole-store rollback, host tampering or trusted authority.

Selected native Plan parity constraints: reject pre-1970 reviewed windows, count UTF-8 bytes (summary <=512), and accept only confirmed/tentative status when supplied. Other fixture constraints may intentionally be stricter; this is not complete native equivalence.
