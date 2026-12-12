# T.A.R.A. independent verification — 2026-12-11

Status: first development and acceptance slice, not a release qualification. See [[Master Spec]], [[Requirements]], [[Progress]], [[ChatGPT Provider]], [[JOB_BUDDY_PARITY]], and [QA methodology](../QA.md).

## Scope and provenance

- Published checkpoint: [GitHub main](https://github.com/abett07/tara-ai/tree/e0ae41b26b815c8beda608abb01a1d9babd55bea) at `e0ae41b26b815c8beda608abb01a1d9babd55bea`, verified through the connected GitHub repository and matching local `origin/main`.
- Independently tested baseline: `1cd33f78a599fed56b2aa77408025a4e6fc04382` (three commits beyond published main), Linux x86_64, Rust 1.100.1, Rune revision `a62f7a4f63b86546a8995bb592b8581bbe18a95e`, Cargo.lock SHA-256 `fd590878118a1e5732d8de46b308f7e8ff44e3c0b071dbb904af99559bd8aa03`.
- Baseline executable SHA-256: `b4b9346431b5b1a55a98174b5b323960373bca5b02581fd8238a97882da04f6f`. Built locally from clean Git sources, not inferred from a preexisting executable. Local QA branch `qa/tara-independent-20261211`; no push, merge or release.
- Codex CLI 0.177.1 performed the read-only review of the master spec, source requirements, progress, development process, provider boundaries, Job Buddy matrix, and native QA methodology. Its source findings were reviewed separately against application behavior. Source analysis is not a security exploit demonstration or live qualification.

The original development checkout advanced separately to `2c6dfee919aa8b498aa2cdf7b84ef8a3146486c2` (callback and token transport) during this pass. That commit was not built, retested, or incorporated into this patch. Claims about authentication in this report apply only to the pinned baseline and its tested reply-transport patch.

## Actionable findings

| ID | Priority and state | Requirements | Evidence at baseline and acceptance to close |
|---|---|---|---|
| TARA-QA-001 | High; source-reviewed, open | SR-230, SR-232, SR-234; adjacent to AUTH-04 | [API-key transport](../src/services/provider.rs#L102) takes a single process key and a configurable endpoint. HTTPS enforcement, disabled redirects and no key in SQLite do not bind the key to an approved destination. Before real credentials are used, select an origin-bound credential or require an explicit binding. Settings → save → Send → change provider → restart must not reuse the previous provider's key. Verify the guard at the resolver with synthetic credentials, without exposing them to storage, logs or model context. The official ChatGPT OAuth path remains disconnected. |
| TARA-QA-002 | High; native reproduction, open | SR-006, SR-242 (local durability slices) | [Checkpoint](../src/app.rs#L439) consumes the dirty flag before the transaction; [SQLite revision check](../src/storage.rs#L274) blocks stale overwrites. Independently held and released a temporary write lock on the fixture: the warning was visible, the turn was not saved without another change, and it was absent after restart. Keep an unsaved change recoverable, distinguish a temporary lock from a newer revision, and never overwrite the current revision during recovery. Verify a native edit, visible saving error, recovery without re-entering the edit and restart. Exercise concurrent-writer conflict separately. |
| TARA-QA-003 | Medium; repaired and independently retested | SR-241 (provider error/Retry slice); analogous to AUTH-05; not the future OAuth transport | A normal loopback response ended with `finish_reason=length` then `[DONE]`. The native transcript showed it as an ordinary reply; SQLite stored it and reopened it as complete. [OpenAI's streaming reference](https://developers.openai.com/api/reference/resources/chat/subresources/completions/streaming-events) distinguishes a normal stop from length and filtering. Acceptance verified on the isolated patch: retain one user turn; do not checkpoint length, filtered or unsupported results as completed replies; make Retry reachable; retry a successful response once and verify one saved reply after restart. Retain legacy marker-only compatibility. |
| TARA-QA-004 | High; open implementation gate, not evidence of unauthorized effects | SR-234, SR-235, SR-239, JB19, JB21 | [Activity Approvals](../src/ui/activity.rs#L157) is a preview. [Jobs core](../src/jobs.rs#L214) checks exact review content and consumes approval once, but no shared dispatcher enforces or audits grants. Before enabling external execution, bind typed authorization to owner, agent, operation, target and immutable payload; preserve denial and revocation under reload, concurrent consumption, and stale proposals. Catalog import must continue granting no tools or credentials. |
| TARA-QA-005 | Medium; open implementation gap | JB14, JB19, JB22–24, JB32 | [Jobs core](../src/jobs.rs#L59) is in-memory with no durable application/owner ID or native workflow entry. It correctly blocks blind retry on uncertain outcome at the state-machine level. Add transactional application identity and events, rehearse restart across review/submission/reconciliation, and keep dispatch disabled until signed-off. Use contextual chat and Activity, not a cloned Jobs workspace. |
| TARA-QA-006 | Medium; native fresh-workspace observation, open | Master Spec: truthful local experience; SR-006/SR-087 local UX context | Opening a new persistent fixture database, without `--demo`, saved 14 starter chats and 19 messages before input. [Default fixture construction](../src/app.rs#L148) is reused by [production-style storage initialization](../src/app.rs#L336). Keep demo and real history distinct. Verify a fresh workspace starts empty or clearly separates opt-in examples, demo retains the sample data, and an existing workspace is unchanged. |

Security review was defensive and source-first. No credentials, owner data, private targets, live provider traffic, externally submitted applications, OAuth login or deployment were used.

## Requirement evidence (not a parity score)

The source register contains 262 unique SR IDs; only SR-032 is checked in that register. The Job Buddy register has 34 overlapping points, so it is not added to 262. Authentication has a separate AUTH-01–07 acceptance contract. Do not promote a foundation or isolated test to full product acceptance.

| Contract | Evidence in this pass | Disposition |
|---|---|---|
| SR-032 | Existing catalog inventory, native discovery/review/import Runtime regression rerun. | Local discovery evidence supports the existing checked item; not a new full parity claim. |
| SR-010/011/012, SR-021/023/024/031 | Native Runtime profile and bot switching, SQLite reload and import, scoped request construction. | Partial: local workflows and selected bot instructions only; cross-device identity, separate durable agent memory, orchestration, live semantic following, and template sharing not verified. |
| SR-006/087/241 | Native offscreen Rune input, actual SQLite inspection and process restart; offline mock and synthetic loopback only. | Scoped verification only; not long-term memory, full activity auditing, or cancellation across tools. |
| AUTH-01–07 | Local PKCE, callback, deadline and related contract tests from local tip; no provider identity exchanges. | Foundation only; no live OAuth, token vault, plan consent, native settings or official inference acceptance. |
| SR-230/232/234/235/239, JB14/19/21–24/32 | Source-level review plus local lifecycle tests. | Authorization, credential isolation and durable side effects remain open. No ATS or hosted acceptance. |
| Other SR/JB rows | Not assessed by this slice. | No verdict change. |

## Independent reproduction and evidence

1. From the pinned isolated checkout: `cargo fmt --check`, `cargo test --locked --offline --all-targets -- --test-threads 2`, `cargo build --locked --offline --bin muse-inspired`, `sha256sum Cargo.lock target/debug/muse-inspired`. Build environment had two jobs, incremental disabled and debug information disabled for dev and test profiles. Baseline all-target suite: 46 tests passed, zero failed.
2. Run the binary with `STILLROOM_DB_PATH` pointing to a disposable SQLite file, an isolated Rune Inspector Unix socket, `--max-duration 60 --size 1024x900 --scale 1`, and no `--demo` or `--realtime` so storage is exercised. The Inspector is offscreen, not an OS/accessibility conformance test.
3. In mock mode create a new chat, submit synthetic text through Rune Inspector, read the visible reply, query that chat's rows read-only, and reopen without changing the DB. Do not count a scripted reply as actual model inference.
4. For stream cases use a synthetic token and a dedicated loopback Chat Completions fixture. In a new chat use native Send; verify the request contains only that synthetic turn and no tools. Return one text delta, an output-limit stop marker and `[DONE]`; compare visible status and stored rows before and after restart. The repaired test takes the native Retry path, returns a normal stop and checks exactly one user row and one final reply. No network beyond the loopback provider is needed.
5. For storage, hold a brief `BEGIN IMMEDIATE` lock from a second connection to the disposable DB, make a native mock send, observe the save warning and release the lock. Check for automatic persistence with no intervening state mutation, then restart and inspect that turn. This deliberately models ordinary transient SQLite contention.
6. Local ignored evidence: `target/independent-qa/` includes the script, baseline test log, executable, synthetic screenshots, native logs and test DBs. None is committed.

## Fixed build and independent result

- Tested provider source blob: `6a31b13b33221ae846f576a66c883f5fa01839ba`. Patched executable SHA-256: `6c300ada4a0d55c4566a99fb3a23c6d22e1785fc8be42c523f3deed0d590121d`. The locked dependencies and all Rust/Rune UI files are unchanged.
- All-target offline suite: **50 passed, zero failed**, including all six provider loopback tests that could not bind sockets inside Codex's read-only verification environment. The four new tests cover explicit reasons, normal SSE close vs missing completion, incomplete SSE/JSON responses and legacy JSON compatibility. Existing marker-only SSE, timeout and cancellation tests still pass.
- Native test: the length cutoff showed an error and Retry; no assistant row was stored. Retry caused exactly one additional local request and persisted exactly one normal assistant reply. Reopening the app preserved the same turn and did not send any request. The local mock journey still passed.
- `cargo fmt --check`, `git diff --check` and `rune check --pins-only` passed. Strict Clippy did **not** pass: `if_same_then_else` in `src/app.rs:1031` and `needless_borrows_for_generic_args` in `src/services/chatgpt.rs:67` are in source files unchanged by this patch. No claim of a clean strict lint gate or release readiness.
- Evidence log digests: `fixed.log` SHA-256 `0f08dbbad4f0318c3c563fe6e5ef6bbe38a44256e7a334fc94685edf0545ccb7`; `native-baseline-expanded.log` SHA-256 `5065f745745fe75c6323114bd6397d69ca8e4ee5f8d20b5043546102bf9e259b`. The fixed native screenshot is `native-fixed/truncation-retry.png` SHA-256 `472c56cb2b9f7f9b77bde01ecee0565f003dbed803610a3698cc02241db20ac3`.

## Implementation sequence

1. Completed for this branch: handle explicitly incomplete provider replies through the existing native error and Retry path, without adding dependencies, provider routes or storage schema.
2. Bind credentials to explicitly approved provider destinations in existing settings. Keep test credentials synthetic and establish no silent API-key or paid fallback. Treat OAuth token transport, verification, storage and consent as separately gated.
3. Make persistence failures visible and recoverable without loosening revision checks. Then add the smallest durable default-deny command/approval/event boundary with one offline capability. Keep Job Buddy submission, browser use and automation off until their own permission, cancellation and restart evidence is qualified.

## Integration follow-up
The development branch incorporated this patch as 7436cf8 and implemented the two prioritized mitigations described in [[Progress]]. TARA-QA-001 and TARA-QA-002 now have resolver and SQLite state-level regression evidence, including a real delayed wake and restart. Full native-window re-verification of these new mitigations remains open. The two strict Clippy failures were corrected; the integrated suite passes 57 library tests and strict all-target Clippy. Findings QA-004, QA-005 and QA-006 remain open. This follow-up does not change the original independent baseline or claim live service acceptance.

## 2026-12-11 follow-up
Implemented and locally tested identity/vault, shared registered operations, durable approvals/claims and demo separation. Independent Codex review findings were addressed. The current final checkpoint has not yet been independently accepted by the Dot. See [[Independent Verification Request]] for the exact acceptance procedure and [[Progress]] for local evidence.

## Independent acceptance HOLD and remediation
The independent acceptance report for 174ffd49ff80e3d5bd651cb898f08cac26bca0ad was received on 2026-12-11. Its pinned binary SHA256 b07a49ca25d1c36bc8dba1a9b6034f46c0af9f3ac3079869a3fb929cdbda4035 passed all 69 library tests, strict Clippy and the repository native script, but independent native tests showed demo live transport and post-dispatch Stop incorrectly recorded as failed. Static review found browser environment inheritance, account cancellation/persistence reconciliation, missing approval receipts, unreadable run recovery and ordinary-mode sample/usage UI gaps. Release remains HOLD.

The remediation branch fix/independent-acceptance (separate worktree tara-acceptance-fixes) implements:
- Demo and storage-failure temporary sessions disable live mode at UI, settings and ordinary chat Send/Retry dispatch boundaries. Offline mock only, no real vault/provider access. Removed ordinary-mode sample channel and fabricated date decorations; existing named chats remain visible.
- Browser launch clears environment, permits a limited desktop allowlist and uses fixed official authorization/usage destinations. The ChatGPT plan usage link is in provider Settings. Does not claim the OS or already-running browser itself is secret-free.
- Durable Stop is conservatively unknown; stream workers track preflight, possible send and explicit HTTP failure. Ambiguous transport errors do not become a known remote failure. No automatic resend.
- Atomic cancellation/exchange phase boundary. Existing-registration reauthorization, token refresh and sign-out write an owner-protected nonsecret pending marker before possible remote credential rotation/revocation. An interrupted or failed write blocks inference until reauthorization or explicit local sign-out; UI reports reconciliation. Brand-new registration save failure reports uncertainty; no real remote reconciliation was exercised.
- SHA256 approval receipt binds canonical run owner, operation, target, payload and context; stored atomically with approval, checked before execution. Existing queued approvals without receipts cancel rather than inheriting authority. Receipts use a component migration without changing core v10. Invalid run rows are omitted from actionable list, retained with visible count; valid chats stay available. This does not protect against an attacker who can rewrite the entire DB and schema.
- 75/75 library tests, strict all-target Clippy. Actual live account authorization, refresh/revocation interoperability and independent final acceptance are not yet verified. See [[Release Hold Retest]].

## Persistent intelligence independent review

Feature implementation 28b5bbe, based on 174ffd4. Independent read-only agent reviewed
Soul/memory/storage/provider/native integration, then reran targeted tests (19 and 20
passed). Final direct current compiled test-binary execution: 22 passed, 0 failed;
the parallel Cargo wrapper was terminated while waiting on shared locks. Report these
as distinct evidence, not a final successful Cargo invocation by that reviewer.

Review findings drove regressions for baseline history, new-input validation,
profile/identity projection, serialized budgets including temporary sessions, source
aliases/in-flight suppression, unrelated draft preservation, future-schema rejection,
durable context binding and exact revalidation inside normal preparation transactions.
Final source review found no remaining blocker. Review did not test an actual live
ChatGPT account and does not assert complete application security or feature parity.
See [[Persistent Intelligence Verification]] for primary-agent full/native/coverage/
mutation/starter results and explicit external limitations.
