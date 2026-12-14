# Composio direct-tool safety repair

Status: **Partial — synthetic catalog, tested local MCP backend, and mocked-fixture Composio REST read wiring (M3-WIRE-0825); no live account/credit.** Owner requested the M3 safety repair after the M1/M2/M4/G1/G2 checkpoint. This branch starts at `4f5e641`; it does not alter a contributor checkout, the selected workspace, services, credentials or network policy. Requirements SR-217 and SR-234–241 remain partial/open; counts and release HOLD are unchanged.

## Evidence and source attribution

The original uncommitted `lead-m3-composio` candidate was copied with SHA-256 inventory and its library/UI patch into `/run/media/gypsy/frr/tara-build/evidence/codex-m3-safety-20261213`. Its five independent failure cases were executed against the actual application crate: **0 passed, 5 failed** (`fail-first.log`), reproducing unknown-name classification, cloned approval replay, malformed-result success, foreign receipt acceptance and unrelated response-ID acceptance. These were not DTO stand-ins or network tests. The earlier prototype-only test result is superseded by these actual-crate results.

The repair removes the candidate's separate in-memory `Review`, `Claim`, `CallState` and generic OAuth `bind_grant`. A fixture catalog is never evidence of a connected account, and a generic GitHub/Gmail grant cannot authorize Composio. The retained native card is explicitly synthetic/discovery-only, has no connect or execute action, and says live Composio is disabled.

## Backend contract

- `parse_tools_list(value, selected, request_id)` requires the exact JSON-RPC v2 ID and a bounded, complete direct-tool result. Meta-tools, invented names containing GET/LIST tokens, duplicates, pagination, malformed definitions and unsupported schema constraints are denied. The exact ten-name allowlist is a reviewed **synthetic fixture subset**, not verified current upstream discovery.
- Catalog/definition fields are private with read-only accessors. Digests bind the complete raw definition, including descriptions and extension metadata, rather than a lossy typed projection. Discovery is bounded to 200 tools/1 MiB; the existing shared MCP definition and run-payload bounds remain stricter at proposal time.
- Supported input schemas contain object/string properties, required names and optional `additionalProperties: false`. Unsupported constraints and unknown argument fields fail closed. This is deliberately a small supported subset, not general JSON Schema validation.
- `propose` uses an IMMEDIATE transaction and the existing `runs::insert_proposal`; `approve` uses `runs::decide` with an exact stored snapshot. Writes require explicit `Access::Write`. Only the existing shared runtime claims the approved run. There is no second approval table, claim ledger, scheduler or execution engine.
- A cloned snapshot cannot copy database authority. Shared SQLite claims, worker leases, pause, cancellation, revocation, recovery and unknown-outcome reconciliation remain authoritative across connections and restart. Every distinct run still requires its own exact approval. Proposal rejects a foreign/archived chat; receipt scope also checks the live owner/chat, lease, cancellation and workspace pause.
- `CallScope::from_running` verifies the exact current shared run, approval, nonce and worker lease. Its private fields and compile-time non-Clone contract prevent treating a caller-created DTO as authority. Scope construction performs no dispatch. The dispatcher continues to own bounded execution and claim consumption.
- `CallScope::request_id()` is the required ID for a future adapter-owned wire request. Responses must match that exact integer ID and JSON-RPC v2 envelope. Current shared SDK transport is not rewired to this adapter, and must not be assumed to use this ID until explicitly integrated.
- Supported results contain a bounded non-empty `content` array of text objects and an explicit boolean `isError`; a missing `isError` or empty content is malformed and never becomes success (M3 dd00254 fail-closed fence, reconciled onto this superset). Null, missing content, wrong types/IDs, mixed error/result envelopes, unsupported content and oversized output never become success. `isError: true` remains outcome unknown: an error does not prove absence of side effects.
- Receipts bind run, owner, chat, claim-nonce digest, request ID, full definition, exact arguments, output digest and observation time. Summaries are generated locally and never echo returned text. Verified success stores the complete redacted receipt JSON in the existing shared run result, preserving its digests across restart; unknown outcomes retain the existing quarantine/history rather than manufacturing a success receipt. They attest protocol response validation, **not independent verification of an external effect**.
- `finish` consumes the scope and uses the existing nonce/lease-fenced terminal transaction. Unverified or error replies become durable outcome unknown. Late, revoked, cancelled or expired completions cannot overwrite a terminal result or authorize automatic replay. Unknown output is not resubmitted.
- `CredentialRef` accepts only a short lowercase label; it is not an authentication mechanism. No key file, provider token, OAuth secret or account was read.

## Current integration limit

The existing MCP endpoint validator still permits only explicit loopback HTTP `/mcp` endpoints. A hosted Composio URL is rejected in a tested proposal path. No credentials, OAuth/session setup, remote discovery, account scopes or live tool execution are implemented or enabled. No current upstream interface or live access-rule acceptance is claimed by this repair. The allowlist and schema subset require separate upstream/interface/security review before any live adoption.

The native Connectors card uses a fixture catalog only. The backend proposal/approval/receipt helpers are available to trusted native callers and exercised through the actual shared store; the card does not expose their execution flow. Future wiring must retain the shared exact-review UI, approved endpoint configuration, official authentication, dispatch admission and verified receipt boundaries. Do not add a second dispatcher or infer approval from a catalog/grant.

## Verification

Final results against this repair source:

| Gate | Result | Evidence |
| --- | --- | --- |
| Original five independent failure cases | Reproduced: 0 pass / 5 fail | `fail-first.log` |
| Repaired M3 invariants | 19/19 pass, zero skipped | `final-receipts.log` |
| Existing shared run/worker/tool regressions | 19 + 4 + 6 = 29/29 pass | `final-{runs__tests,backend_worker__tests,tools__tests}.log` |
| Locked offline all-target compilation | Pass, 12.47 seconds | `check-final.log` |
| Native app build | Pass, 9.34 seconds | `build-final.log` |
| Formatting and whitespace checks | Pass | `cargo fmt --check`, `git diff --check` |
| Native headless Runtime composition | Pass at 390x900 and 1440x900 | `native-catalog-{390,1440}.json` |
| Running native app / pinned inspector | Pass, v2 exact Rune revision; confirmed quit | `inspector-{hello,result,catalog}.json`, `native-catalog-settled.png` |

There are 48 distinct focused passing tests; the 19 M3 cases were rerun after adding durable redacted receipt JSON. The shared source was not changed. A zero-match `connector_policy::tests` filter is recorded but is not counted as coverage; policy restrictions are exercised by the real shared run tests. Existing dead-code warnings remain. The early private-test-helper compile error is retained in `first-compile.log`; production proposal now uses the existing transactional `insert_proposal` API. An initially failed persistence edit made no source change; its earlier cached gate result is not used as JSON-persistence proof. The corrected-source final test verifies receipt digests after reopening SQLite and absence of raw returned body/claim nonce.

The original prototype API was replaced rather than preserved as a second approval system. Failure-to-regression mapping:

| Original safety failure | Repaired actual-store regression |
| --- | --- |
| GET token admits invented tool | `exact_registry_never_infers_unknown_names_from_tokens` |
| Cloned Review issues another claim | `shared_snapshot_clone_cannot_approve_or_claim_twice_even_after_restart`, `simultaneous_workers_share_one_transactional_claim` |
| Malformed result becomes success | `malformed_results_and_foreign_response_ids_never_complete`, `malformed_finish_persists_unknown_without_replay` |
| Receipt accepts another owner/agent/nonce | `scope_requires_exact_shared_running_claim_owner_chat_and_nonce`, `receipt_binds_owner_chat_run_nonce_request_and_digests` |
| Unrelated JSON-RPC ID becomes success | `malformed_results_and_foreign_response_ids_never_complete` |

Native inspection opened only new empty disposable SQLite workspaces, navigated through existing Settings/Connectors, scrolled the fixture card into view, captured a settled screenshot/tree, and closed each test app. Inspector hello verified `rune-inspect` v2 and revision `a62f7a4f63b86546a8995bb592b8581bbe18a95e`. The screenshot was visually inspected; all five toolkit rows, fixture digest and live-disabled disclosure are present. The existing Connectors page remains dense and scrollable; this is no reference-fidelity, physical accessibility or independent acceptance claim. No personal workspace/account/token was accessed; no tool invocation or authorization control was clicked.

 Focused tests use disposable SQLite files under the secondary SSD temp directory and actual Store/run/worker contracts. No live connection, network request, paid fallback or unattended service is part of the tests. One heavy build at a time, shared `.heavy-build.lock`, one compiler job, locked offline dependencies, SSD `target-integration`; test-only 64 MiB thread stack follows the existing native State test requirement. Broad independent stabilization and physical acceptance remain deferred.

## Integration instructions

Review/cherry-pick this repair commit into an isolated coordinator branch. Base is the cumulative `4f5e641` repair checkpoint; application ancestor is `018dede`. The M3 source is confined to `src/composio_adapter.rs`, its module registration in `src/lib.rs`, and the fixture section of `src/ui/library.rs`; docs/Progress/Napkin accompany it. No shared run, worker, schema, transport or security-policy source was modified. Resolve later library/module/docs overlaps explicitly; preserve all newer code and both documentation entries. Re-run focused M3/shared-runtime tests and locked offline all-target compilation on the final combined tree. No push, merge, deployment or service action is authorized by this handoff.

## M3-WIRE-0825 REST read wiring (mocked fixtures only)

- `src/composio_rest.rs`: fixed production base `https://backend.composio.dev/api/v3.1`, `x-api-key` header only, no proxy/redirect/retry, bounded JSON. Key + connected-account/user/auth-config ids come only from a local config file (default `~/.config/tara/composio.env`, override path via `TARA_COMPOSIO_ENV_FILE`) that must be mode 0600; the key is never logged, put in a payload, or returned in a receipt. No key was provisioned to the laptop for this slice.
- Exactly one read is admitted: `SLACK_LIST_CHANNELS` with `{}` and the exact reviewed definition, proposed/approved/claimed through the existing shared run queue (`storage::propose_composio_rest_read`); the hosted `connect.composio.dev/mcp` route and every write/non-empty-argument variant remain rejected. The native card remains synthetic/discovery-only.
- Before executing, the client re-checks `GET /connected_accounts/{id}` for the exact id with status `ACTIVE` (and slack toolkit when reported); otherwise it refuses without an execute request. Success requires HTTP 200, `successful:true`, no error and present `data`; the stored receipt is a redacted digest/count/log-id only.
- `delete_connected_account` issues `DELETE /connected_accounts/{id}?revoke_on_delete=true`; the same read afterwards fails closed at the ACTIVE check (mocked-fixture verified, including no second execute POST).
- Remaining live steps, in order: create a slack auth config (record its id), user completes OAuth consent when safe/not driving (never approve scopes for him), verify the connected account is ACTIVE, provision the project key into the laptop mode-0600 config through an approved secret path (never chat/logs), run one exact read through the shared queue on the qualified pin, then revoke/delete and re-run the same read to record the fail-closed receipt. Credit stays 0 until that ACTIVE + live read + revoke receipt exists.

## M3/I2 in-app resume (integration/m3i2-inapp-resume, credit 0)
- Exact live read admitted through shared queue: `GOOGLECALENDAR_EVENTS_LIST`
  `{calendar_id:"primary",max_results:1}` (Connectors button
  `composio-calendar-read`), ACTIVE + googlecalendar toolkit re-checked
  before execute, receipt carries http_status/executed_at_unix/item_count/
  output_digest/log_id. Slack exact read retained. Write tools denied.
- I2: Groq route in provider requires exact `openai/gpt-oss-20b` at
  `https://api.groq.com/openai/v1`, non-stream body reasoning_effort=low
  max_completion_tokens=128 temperature=0, key from mode-0600
  `~/.config/tara/groq.env` (`GROQ_API_KEY=`, TARA_GROQ_ENV_FILE override)
  or STILLROOM_API_KEY bound to that base. 429 remains terminal (existing
  spawn error, no retry/fallback). Optional TARA_I2_RECEIPT_FILE receives
  redacted provider receipt (model/request_id/usage/content digest).
- Harness: `scripts/m3i2-inapp-harness.py --binary <bin> --out <dir>`.
  Live PASS still requires provisioned mode-0600 keys on laptop + dual QA.
