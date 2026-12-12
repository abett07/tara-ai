# Persistent intelligence verification

Base checkpoint: 174ffd49ff80e3d5bd651cb898f08cac26bca0ad. Isolated branch
feat/persistent-intelligence; worktree ../tara-persistent-intelligence. No push or
merge into main. Test fixtures use disposable SQLite files or memory databases;
the owner's actual database, OAuth sessions and credentials were not read or changed.

## Implemented acceptance surfaces

| Capability | Implementation and evidence |
|---|---|
| Editable Soul | Existing Identity and Bot detail routes; seven independently saved fields, native preview/save/cancel/reset, baseline migration and version history. Native Rune input test and Inspector process save/restart. Existing profile rename and bot edits synchronize versions; immediate-send regressions. |
| Scoped persistence | SQLite component v1; immutable user/agent ownership, stable autoincrement memory IDs, timestamps, confidence, source digest/chat, revisions. User management is separate from default-deny agent retrieval. Unit tests cover foreign/nonexistent agent, owner/source mismatch, grants, revision invalidation and revoke/regrant. |
| Lifecycle | Explicit /remember and native form; configured-provider extraction, strict bounded parse, pending review, accept/reject, correction, normalized dedup/topic conflict, redacted forget and source alias suppression. In-flight forget and unrelated draft preservation regressions. Real local HTTP extraction journey, not a fabricated live integration. |
| Context | Shared assembler for both provider formats; selected conversation owner, versioned Soul, permitted accepted relevant facts only, bounded JSON data, trace IDs/revisions/grants/provenance/relevance. Unit payload assertions cover OpenAI-compatible and ChatGPT Responses. Normal preparations retain metadata only; durable approved context is revalidated before a one-time claim. |
| Upgrade/recovery | Core schema remains 10. Component migration preserves legacy identities before first edit and rejects unknown future versions. v10 fixture plus shared permission/personal marker upgrade and restart tests; no destructive migration. Chat IDs retained in memory provenance are not reused on reopen. |

## Independent review

Read-only reviewer `/root/intelligence_review` reviewed code, contracts and integration.
It identified and prompted fixes for: legacy validation blocking imports, preserving
pre-upgrade identities, identity projection before dispatch, serialized budgets in
persistent and temporary sessions, stale durable approval, source alias suppression,
background draft loss, future-schema handling and trace accuracy/revalidation.
Independent targeted runs: 19/19 passed initially; 20/20 after the temporary-session
regression. Final source re-review and expanded evidence are appended below. No
reviewer claims of live-account testing or complete system security proof.

## Recorded runs

- `cargo test --locked --all-targets`: 90 library tests passed at the pre-trace checkpoint;
  executable and both example targets passed. New metadata/revalidation tests are in
  the final run, to be recorded below.
- `cargo llvm-cov --lib --lcov --output-path target/intelligence-coverage.lcov`:
  90/90 tests passed with instrumentation at that checkpoint. Final refreshed coverage
  and percentages are pending below; no threshold or percentage claim yet.
- Inspector native process journey `target/intelligence-native-01/result.json`: passed,
  two actual HTTP requests to a local synthetic server (normal scoped response,
  extraction). Native Soul save/restart, explicit private memory, context preview,
  cross-conversation retrieval, review/accept keeping inference provenance, redacted
  forget, blocked re-extraction, and another restart. Binary SHA256
  `5728aea168f4493c57bf13f936a73ea476f5be52287d37aa3d64476c63167edc`.
  The initial screenshots were transition frames; final stable captures supersede them.
- Strict Clippy passed after initial fixes; final run and complete standalone smoke
  are pending below. Rune pin check passed. No new dependencies or Rune pin changes.

## Exact limits and external gates

This is local, single-user persistent intelligence, not cross-device sync, a hosted
worker, a shared tenant database, ChatGPT Memory import, or the other branch's goals
planner. Goal/preference/plan integration still requires an explicit merge and combined
acceptance run described in [[Persistent Intelligence Contract]]. No real ChatGPT plan
login/inference or other live paid provider was invoked; compatibility is supported
by both payload tests and the existing adapter suite, with actual local HTTP streaming.

Relevance is deterministic lexical overlap, not semantic embeddings. Memory byte
budgets conservatively bound tokens, without model-specific tokenization. Secret
checks reject common credential syntax and opaque values; arbitrary unlabeled secrets
are not universally detectable. Never enter credentials. Exact bundled reviewed
public templates are allowed as instruction data and grant no capabilities.

Forget logically redacts memory/version bodies and invalidates grants, leaving digest
and provenance tombstones. It cannot erase prior chats, approved run snapshots,
backups/free disk pages or provider data. Claim/verified normal preparation is the
request authorization boundary: later revocation cannot recall claimed/sent prompts.
Synchronous SQLite operations can stall under contention; earlier native logs during
heavy instrumentation builds showed subsecond save callbacks. No latency benchmark
or production load claim is made.

## Final local gates — implementation commit 28b5bbe

| Gate | Actual result |
|---|---|
| Formatting and locked compile | `cargo fmt --check`, `cargo check --locked --all-targets`, Rune pins and `git diff --check` passed |
| Full tests | `cargo test --locked --all-targets`: 92 library tests passed, plus main and both example targets |
| Strict lint | `cargo clippy --locked --all-targets -- -D warnings`: passed |
| Independent review | No remaining source blocker. Final direct compiled test-binary execution: 22 intelligence tests passed, 70 filtered. A separate Cargo wrapper was terminated while waiting on shared locks; it is not reported as a passed Cargo invocation. |
| Coverage | Refreshed LLVM-instrumented 92/92 tests passed. LCOV: 10,329/12,490 project lines (82.70%); 854/1,127 functions (75.78%). Core intelligence service 926/952 lines (97.27%); state handlers 356/482 (73.86%); intelligence UI 187/220 (85.00%). Runtime process QA is not included in these unit-test coverage counts. |
| Targeted mutation | `cargo-mutants`: six selected true/false replacements in key syntax, safe text and source-suppression guards; unmutated baseline passed; 6/6 caught, zero survivors. Evidence under target/intelligence-mutants-final/mutants.out. Initial resource-heavy attempt was interrupted; a second invocation had a duplicated --lib baseline argument and tested no mutants. Only the successful final run is counted. |
| Standalone starter | target/tara-intelligence-starter: locked offline all-target check and all 92 tests passed; native dark gallery PNG/tree and mobile empty-chat tree passed. All 31 Rust source-file checksums match the implementation. Smoke evidence target/starter-smoke.HeMBZ3. |
| Native Inspector | Stable process run 02 passed with two actual loopback requests and restart persistence. Screenshots memory.png, soul-restart.png, extraction-review.png and forgotten-restart.png reviewed. SQLite confirms one metadata preparation with memory refs and no memory bodies; versions 0/1/2; both forgotten rows have empty bodies. |
| Headless Rune | Reviewed 1440×900 Soul and 390×900 synthetic Memory PNGs and JSON trees under target/intelligence-renders; no tree warnings. No visual/product-parity claim. |

Build artifacts and synthetic databases are ignored by Git. Final native executable
SHA256 `8eac42d5813093103af2e3b68e51911106d79b480ae3dd5ef3c315699740e0c2`.
Stable run 02 used the immediately preceding native build SHA256
`98c1f69c3f0b3cafb5e371093d4549a36355971af602c1ca69184204a7da36e1`.
The final executable's repeated process journey is recorded next.

## Integration instructions

1. Review contract-first f524c2f and implementation 28b5bbe on feat/persistent-intelligence.
2. Cherry-pick/reconcile in the integration worktree, retaining the other agent's
   goals/preferences/planning work. Keep one context_access.rs (verified identical
   to the goals/planning worktree when checked). Core v10 and separate component
   migrations avoid version-number collisions; combine both migration hooks.
3. Merge app.rs, lib.rs, storage.rs, runs.rs, shared UI routes and export lists by
   function. Combine memory and personal context in one bounded assembler; preserve
   both exact snapshots and revalidate all grants before preparation/claim. Do not
   replace the other branch's ReasonContext or dispatch logic wholesale.
4. Back up the owner DB before an integrated upgrade. Repeat both branches' tests,
   native journeys, restart/migration and revoke-after-approval checks. This branch
   was neither pushed nor merged into main, and its tested starter is independent
   of uncommitted work in the other worktrees.

Final-binary process journey (`target/intelligence-native-final/result.json`) passed
with SHA256 `8eac42d5813093103af2e3b68e51911106d79b480ae3dd5ef3c315699740e0c2`:
Soul save, private remembering, context trace, native restart, actual scoped HTTP
payload, opt-in extraction, accept retaining inference provenance, redacted forget,
source suppression and final restart. Exactly two synthetic loopback requests.
No live account or owner data was used. Final stable PNGs and tree are in that directory.
