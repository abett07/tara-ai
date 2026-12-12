# Release HOLD — independent acceptance remediation

Base: 174ffd49ff80e3d5bd651cb898f08cac26bca0ad. Original independent evidence remains untouched in ~/Documents/Projects/tara-acceptance-174ffd4/target/independent-174ffd4. The independent report was supplied by the owner. The original 69-test green suite was insufficient for release.

## Retest contract

1. Native explicit demo with synthetic keys and loopback endpoint: live controls disabled, normal Send and Retry use mock, zero wire requests, no persistent workspace/vault. A forged live config in a demo/temporary state is covered by regression tests.
2. Synthetic nonnetworking browser launcher: assert minimal desktop environment, no arbitrary application/API keys/proxy, valid official URL/PKCE, cancel before exchange, no account file. Usage link opens only the fixed official destination.
3. Synthetic held provider response: confirm dispatch, press Stop, durable unknown and no result; after reopen no replay. Explicit HTTP 503 remains failed; before-request rejection remains failed.
4. Race between cancellation and exchange: single atomic winner. Synthetic protected-vault write-failure fixture leaves a pending marker and blocks stored credential reuse after reopen. Real rotating refresh, revocation, new registration and persistence-failure reconciliation against the official service require separate authorized acceptance. Do not claim live success.
5. Alter an approved run after approval: receipt mismatch cancels before claim. Legacy missing receipt cancels. Malformed run record is isolated and saved chats remain accessible; show count, retain original record. Receipt does not defend a fully compromised database.
6. Native ordinary sidebar no synthetic Garden club channel or fake dates; usage entry present. Existing user-created named chats preserved.

Run cargo fmt --check; cargo nextest run --locked --offline --lib; cargo clippy --locked --offline --all-targets -- -D warnings; rune check --pins-only. Build alternate or isolated executable. Run scripts/qa-release-hold.py --binary /path/to/build --out target/qa-release-hold-new. No real credentials, external provider calls, or user workspace data. The script is adapted from the independently supplied native harness; the adaptation is not itself independent acceptance.

## Merge coordination

Fix branch is separate from feat/persistent-goals-planning and feat/persistent-intelligence. Merge deliberately after both are committed; reconcile shared app.rs, storage.rs, runs.rs, provider and UI. In the combined version approval receipts MUST include the entire canonical Soul, memory, goal, preference and grant snapshot and plan context. Terminal unknown transitions must block plan progression. Preserve separate component migration hooks and full regression tests. No push or merge to main without owner approval.

**Release remains HOLD pending independent Dot retest of the final integrated commit and explicitly user-authorized live OAuth acceptance.**

## Implementation-agent verification result

75/75 library tests, strict all-target Clippy, formatting, Rune pins and locked offline isolated native build passed. Native retest on SHA256 40a8ec46923cd913908fe2f1d2442269a32fa645d9e5815e2c851533d57c45fd passed zero-request demo isolation, explicit disabled live control, sanitized synthetic browser launch (no synthetic application/API keys, proxy or arbitrary secret variables), PKCE shape/cancel before exchange, usage control presence, absent sample channel, native post-dispatch Stop as unknown, HTTP 503 as failed, and reopen without replay. The first harness run incorrectly expected a disabled button to dispatch; updated assertion requires Inspector to reject the click. Evidence: target/acceptance-fixes/{tests-v3.log,clippy-v3.log,native-build.log,native-retest-2.log}. These are implementation-agent retests, not the independent Dot's acceptance. Phase and credential write-failure tests are synthetic; no real OAuth exchange or live provider inference was performed.
