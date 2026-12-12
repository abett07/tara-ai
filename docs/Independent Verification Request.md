# Independent Dot acceptance request

**Branch:** feat/verified-identity-and-execution
**Source:** local repository ~/Documents/Projects/muse-inspired-agent-platform. Review the exact committed branch tip containing this document; record its full SHA. Do not modify main, push, reuse private session credentials, or inspect personal workspace data. Use a separate worktree/clone and disposable SQLite/vault paths. This is a request, not a completed Dot report.

## Required verification

1. Identity and protected credentials: independently inspect the official ChatGPT OAuth contracts, issuer/JWKS and claim verification, registration/subject binding, refresh/revoke, file mode/ownership/no-follow/descriptor-relative operations, atomic persistence/locking, account selection and cancellation. Run synthetic signing and vault tests. Look for token leakage and unintended API-key fallback. Confirm owner-only plaintext is not represented as encrypted storage. Browser sign-in/live exchange and inference only after the owner explicitly authorizes their own account; if not performed, mark live acceptance blocked.
2. Permissions: independently try denied/stale/altered/revoked approval snapshots, wrong bot/chat, changed provider or instructions, model-output injection, unregistered operation and duplicate submit. Confirm only native explicit command actions create proposals; approval records are not arbitrary permissions.
3. Durable execution: exercise checklist, note and reason; atomic draft consumption, exactly one local result, loopback one request, stop/failure, interrupted/expired claim and late result rejection, restart, SQLite contention. Do not equate unknown remote outcome with exactly-once remote effects. Confirm no automatic replay and no execution while app is closed.
4. Demo separation: verify normal new DB has one empty chat, no seeded messages or sample artifacts/feed/activity; existing DB preserves saved user data; explicit demo stays synthetic. Verify native Settings and Activity UI.
5. Run tests and review independently. Report pass/fail for each gate, commit SHA, reproduction, test count, evidence paths, severity and open blockers. Do not mark acceptance complete based solely on implementation-agent logs.

## Reproduction commands

From a separate checkout of the exact committed branch:

```sh
cargo fmt --check
cargo nextest run --locked --offline --lib
cargo clippy --locked --offline --all-targets -- -D warnings
rune check --pins-only
git diff --check
cargo build --locked --offline
python3 scripts/qa-execution.py --binary target/debug/muse-inspired --out target/dot-execution-qa-new
```

The native script uses a fresh synthetic database, synthetic loopback key/endpoint, isolated credential directory and Rune Inspector. It does not open a real sign-in browser or use an existing credential vault. Output paths are untracked. Review the live-account gate separately.

Current implementation-agent evidence: 69/69 library tests, strict Clippy and native synthetic journey passed. Independent intermediate Codex review found five issues which have been addressed; final independent Dot result is pending. See [[Progress]], [[ChatGPT Provider]] and [[Independent Verification]].

## Latest development handoff: authorized tools

Use the committed tip of feat/authorized-tools, based on 351b727, and [[Authorized Tools and Scheduling]]. Independently rebuild in an isolated disposable workspace. Reproduce the earlier 3913cdb/0111e03 findings on the new schema, validate migration, approval binding, DNS restrictions, exact MCP arguments/session/framing, denial/no network, unknown/no replay, cross-agent isolation, recurring and concurrent schedule workers, export non-overwrite, native keyboard and contrast. Verify workflow starters as local plans only. Review desktop and actual OS picker separately with explicit consent. No private workspace, credential copying, account actions, arbitrary external effects, push or main changes. Distinguish source findings from observed failures. Return PASS/HOLD with exact commit and evidence, including unresolved capability boundaries. This is a handoff note, not an independent agent run.

## Reviewed model actions handoff
Verify the committed tip of feat/reviewed-model-actions in a separate fixture, with [[Reviewed Model Actions]]. Test request/child ownership and context revocation, malformed output, rollback, repeated review and restart, no inference without parent approval, no tool call without child approval, selected catalog/endpoint and exact definition mismatch, and the browser runtime fail-closed probe. Do not bypass sandboxing or use real account data. Independent acceptance remains outstanding.

## Integrity repair retest handoff
Use the committed tip of fix/schedule-and-mcp-integrity, descended from c765f08. Rebuild independently and reproduce Dot AT-01/02/03 using scripts/qa-integrity.py and scripts/qa-schedule-gui.py as references, not substitutes for independent tests. Check row quarantine and preservation, wrong types, GUI-only and headless contention, unique healthy occurrence, result shape JSON/SSE and valid controls, plan blocking and no replay, keyboard Tab/Enter at both widths. Resume interrupted populated v10 migration/concurrency, lease recovery, accessibility, coverage/mutations and Rust gates. Reconcile Muse source-only orphan claim with actual deletion regression; archive semantics separately. No real account actions required. No push/merge.

## Source records checkpoint

Independently review committed tip of feat/source-records including AT-04 from feb8a54. Check source owner/approval boundary, invalid batch rollback, exact URL and hash, repeated import prevention, completion-sequence ties, restart, agent switching and native Library. scripts/qa-records.py optionally uses actual public board GETs; no ATS write or private account. Include outstanding prior independent repair/migration/lease checks. See [[Public Source Records]]. Codex advisory P2 addressed; do not count as Dot acceptance.

## Local job preparation follow-up

Review the committed feat/job-preparation tip based on 21e86f4. Check profile revision/stale write handling, exact owner/source/resume binding, removed file, duplicate draft/cancel replay, additive migration, no provider/worker dispatch and native accessibility. scripts/qa-job-preparation.py uses a disposable copy of the synthetic qa-records database; do not use the owner workspace. Preserve HOLD until all earlier and new independent gates have actual evidence. See [[Job Preparation]].

## Manual application field review

Review the feat/job-field-review tip for bounded field validation, stale snapshots, scope, missing/optional unconfirmed answers, revision/confirmation invalidation, changed pinned inputs, restart, migration, and no dispatch. Run scripts/qa-job-preparation.py --field-review against disposable synthetic QA data. Native browser/ATS and all prior independent gates remain HOLD. See [[Job Field Review]].

## Shared search and desktop milestone

Review feat/shared-search-desktop exact committed tip. Check approval/definition binding, search input/output bounds, public query disclosure, denied calls, untrusted board handoff, document extraction failures/limits, title-only matching, fixed noVNC launch and Playwright fixture-only scope with no real user data. Reproduce scripts/qa-shared-tools.py --live-search with isolated data and owner desktop. Provider source/lock unchanged; no live account retest. All prior gates and independent HOLD remain.

## Intelligent resume processing

Independently test feat/intelligent-resume on its committed tip using disposable data, the new native QA script and [[Intelligent Resume]]. Exercise old schema/profile compatibility, original bytes/hash/ownership/export/removal, quota, denial and stale inputs, exact outgoing resume-only context, invalid output, explicit profile save/provenance, restart and UI accessibility. No owner vault, real resume, provider call or ATS action without explicit authorization. Preserve HOLD.

## ST-01/ST-02 repair retest

Dot report fc09129 confirms two product gates failed on af29ce4. Independently rerun original native harnesses on the repaired commit plus malformed/mismatched metadata variants, 512-byte Unicode and long URLs, keyboard copy/review, and resume extraction preview. Lead-engineer retest is not independent closure. See [[Shared Tools Acceptance Repairs]].

## Job cache independent acceptance

Review feat/smart-job-discovery pinned tip: cache key, exact receipt, denial/revocation, origin ownership, expiry and clock rollback, refresh, incomplete/forged results, restart, eviction and no MCP call on local reuse. Verify old unmarked runs remain compatible. See [[Smart Job Discovery]].
