# P0 lanes 1–6 — focused CI intake, 2026-12-13

Owner requested continued M1/M2/M3/M4/G1/G2 work and one heavy build at a time. This is verification/intake on isolated `feat/codex-p0-lanes-ci`, base `018dede`. No contributor worktree, production source, account, service or production database was modified. Current VM-only source-coding ownership is retained; Desktop Commander reports both known devices offline, so new remote handoff delivery cannot be confirmed. Release HOLD; no completion credit.

Evidence: `/run/media/gypsy/frr/tara-build/evidence/codex-p0-lanes1-6-20261213/`.

| Lane | Actual result | Required next step |
|---|---|---|
| M1 chat/SideChats | Retained original SHA-256 `9146f7191f491e6c6605153841bda1b7e29ee681b66c82d47a4e63041e3bc1cf` located in earlier intake. Fresh std-only compilation succeeds; 10 original tests pass, both independent streaming guards fail. `/tmp` original is absent; retained source is available. | VM source owner must reject parallel streams on the same scoped thread and late terminal overwrite, then deliver current-base native integration and clean commit. |
| M2 browser | Integration `018dede`; fresh Node 26/26 pass. No new Chromium, egress, takeover, desktop or real-site acceptance performed. | Native keyboard issue and independently enforced external boundary remain open per retained QA. Do not enable live navigation from these tests. |
| M3 Composio | Uncommitted owner snapshot on `a5cf91a`; 9 original policy tests pass, 5 independent safety tests fail. | Exact deny-by-default operation registry; durable claim consumption; owner/agent/nonce and response-identity binding; strict malformed-result rejection. No remote execution integration until fixed and reviewed. |
| M4 schedules | Uncommitted owner cron snapshot on `a5cf91a`; 7/8 original parser tests pass. | Fix test/contract mismatch: `Rule::parse("0 0 30 2 *", ...)` already returns Err, but the test unwraps it before asserting `next_after` rejection. This is fail-closed behavior, not evidence of a fabricated scheduled date. Deliver migration/native worker gates separately. |
| G1 workspace | Uncommitted owner edits inspected; no full/native gate claimed. Migration readiness omission found by source audit. | Include `workspace_items.bot_id` readiness before v11 early return; rehearse latest-db upgrade. Add per-agent duplicate Space-name test: `finish_space` still searches all agents' item names. Audit every Item constructor/reader and deliver clean handoff. |
| G2 routines | Uncommitted owner edit adds schema version/default decoding and bounded slot preview to existing routine store; not a delivered implementation of the complete lane. | Current-base compile and legacy-row/hash tests; native builder/dry-run/replace/stop/restart receipt acceptance. Preserve M4 shared scheduler ownership; obtain original fragment manifest if still required. |

## Reproducible tests and limits

- `m2-node.log`: `node --test tools/browser/*.test.mjs`, 26 pass, zero failed/skipped, actual integrated source.
- `m1-compile.log`, `m1-tests.log`, `m1-tests.exit`: fresh `rustc --edition=2024 --test` of retained source plus two existing independent guard tests; 10 pass/2 fail.
- `snapshot-tests.log`, `snapshot-tests.exit`, `harness/`: locked offline minimal Cargo harness with exact source snapshots and pinned cached serde/serde_json/ring/Jiff dependencies, one build job and one test thread. 16 pass/6 fail: M3 original 9 pass, independent 5 fail; M4 original 7 pass/1 fail. Grant/Occurrence DTO stand-ins and SHA-256 helper are explicitly test-only. This is not actual connector storage, transport or native acceptance.
- Initial harness used a 32-character nonce while the candidate requires 64. That fixture error was corrected without modifying contributor source; the initial log is retained. The final five M3 failures now occur at the intended unsafe behaviors, not fixture setup.
- `intake.json`, per-lane status/diff snapshots, `post-test-source-check.json`, `g1-migration-source-check.json` bind observations to exact inputs. Tests apply to the captured files; they do not certify later edits.
- One heavy build at a time: observed Muse2 Cargo tree first, waited for quiescence, recorded single-slot claim in STATE, held `.heavy-build.lock`, checked process guard and ran only the minimal Cargo harness, then the std-only M1 compiler sequentially. No Rune/full parallel build or inference started. Slot released after evidence capture.

## M3 failed invariants

1. Unknown `GMAIL_GET_UNREVIEWED_OPERATION` is admitted by verb-token inference.
2. Cloning an approved Review permits a second claim.
3. Null/missing/mistyped result envelopes can become completion.
4. A receipt validates against a claim with a changed owner, agent and nonce.
5. A foreign JSON-RPC response ID is accepted without correlation.

These are failures of the isolated policy candidate, which explicitly performs no network execution. Do not misreport a live account exploit or accepted Composio integration. Preserve original evidence and return exact failures to its source owner.

Current official Composio documentation supports session-bound MCP and an exact direct-tool list; generic Connect meta-tools and description/name hints cannot substitute for T.A.R.A.'s reviewed execution boundary. No SDK install, connection setup, subscription or remote call was performed. Sources consulted: [sessions via MCP](https://docs.composio.dev/docs/sessions-via-mcp), [restrict tool access](https://docs.composio.dev/docs/sessions/tool-access), [per-action permissions](https://docs.composio.dev/docs/governance/action-permissions).

## Integration boundary

M3/M4/G1/G2 remain dirty contributor worktrees, not clean deliveries. Do not self-commit their work or port snapshots as production source. Existing laptop verify/integrate-only protocol remains in effect; obtain source-owner repair commits on current integration before gated integration. No push, merge, deployment, live provider/connector call or requirement-count change occurred in this slice.
