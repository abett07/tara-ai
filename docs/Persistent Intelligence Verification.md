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
