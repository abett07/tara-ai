# Batch 07 final handoff

Cumulative branch: `feat/codex-batch07-integration`.
Worktree: `/run/media/gypsy/frr/tara-build/codex-batch07-integration`.
Requested base: `ac6f6a232cf63bbec122c68dc324802f6c7bdf41`.
New implementation checkpoint: `952616680f6869bc9eb6fd030a3576529372be47`.
The branch is cumulative; no push or merge, and no lead/contributor worktree edits.
Do not reapply old standalone backend branches or replace newer app files wholesale.

## Exact reconciled checkpoints

| Requested checkpoint | Port on ac6f6a2 |
| --- | --- |
| `34f1428c386acb93455b3d629c26b3c640129d94` | `54d843af487fc85ff356e8a1eb8ab97cdb72199a` |
| `f22fe5bafa6536d7a54cdeb7e9206c27a3de8351` | `65c384795bdf0437288a008c7541fc622826d5df` |
| `78ab8e0053ef41f8f74541711ba01d9f31757a19` | `123474c2062da45400522e5834496cf4ff2ab654` |
| `991f33ff09e66858d8efcd6cc0f0e5f76aa2fc67` | `bfcd82a7a806c40d4829c4cb808c660dc7c2e5a0` |
| `ad43187ad15a34089baabda39bbd568c2c8e8da2` | `e4e974492c590a99cb315ffa834d8e0f8c90d1d2` |
| `b2cf7df311907e216ea4c27de5fa477fda8e30dd` | `fd53af7f38a9addb2b08c9457a012e8c6ade9313` |

Runtime concurrency correction: `bdf7c411264df21dab23f14ff7147b715f5cd72b`.
Changed files: src/storage.rs, src/timezone_schedule.rs, docs/Progress.md and
Batch 07 Backend Integration.md. Timezone and local briefing producers now use
independent IMMEDIATE transactions, preserving UI snapshot revisions. A two-connection
regression verifies exclusive creation/publication and no invalidation of native edits.

The final implementation adds bounded named-timezone recurrence, foreground runtime,
native quarantine/case-pair/scoring/activation/OAuth/ATS reviews and migration fixes.
Full behavioral contracts, conflict resolution and limitations are in
[[Batch 07 Backend Integration]]. Source AGENTS/native Rust architecture and official
ChatGPT authorization are preserved. Rune pins are unchanged; only cached pinned
Jiff 0.2.24 was added to Cargo and the lockfile.

## Changed files in the implementation checkpoint

- `Cargo.lock`
- `Cargo.toml`
- `docs/Batch 07 Backend Integration.md`
- `docs/Home.md`
- `docs/Progress.md`
- `docs/Requirements.md`
- `src/app.rs`
- `src/backend_app.rs`
- `src/backend_ui.rs`
- `src/backend_worker.rs`
- `src/benchmark_store.rs`
- `src/connector_backend.rs`
- `src/connector_contracts.rs`
- `src/foreground_worker.rs`
- `src/lib.rs`
- `src/runs.rs`
- `src/skill_benchmark.rs`
- `src/storage.rs`
- `src/timezone_schedule.rs`
- `src/ui/activity.rs`
- `src/ui/library.rs`
- `src/ui/product.rs`

Previous port file lists are in the historical cumulative handoff and exact Git
commits above. Browser auth/session/transport files are included by the port.
New source ownership: backend_app.rs/backend_ui.rs, timezone_schedule.rs,
foreground_worker.rs and connector_contracts.rs. Existing app/storage/lib/runs/UI
changes are confined to integration hooks, additive APIs, readiness and native
review controls. No office-export, formula or dashboard-layout implementation
was replaced. The core 66-component schema catalog is unchanged.

## Conflict map

- Progress: retained lead's later milestones and backend entries.
- runs.rs: combined both test groups and retained local MCP proposal/approval/claim
  fences. Deduplicated the policy regression. Worker reservation and recovery remain
  in the authoritative transaction; paused dispatch still reconciles expiry.
- storage.rs: retained all lead APIs/catalog; added a separate backend readiness
  query and migrations after parent schemas. Never replaced the file with old code.
- lib.rs: removed duplicate connector module declarations, retained current scenes
  and CLI behavior, added dedicated setup and bounded foreground mode.
- app.rs: added ephemeral review state and bounded polling hooks; retained artifacts,
  fixed-offset calendar, formulas, geometry and provider behavior.
- connector grant schema: removed inherited immediate FK to snapshot-replaced bot
  parents with a row-preserving parent/child migration. Foreign keys remain enabled;
  authorization verifies owner existence. Existing grants and receipts survive.

## Test evidence

Evidence root: `/run/media/gypsy/frr/tara-build/evidence/batch07-20261212`.
Build: `/run/media/gypsy/frr/tara-build/target-integration`.
TMPDIR and all new captures/databases are on SSD. Nothing private is committed.

- `final-tests.log`: 387 passed, 3 ignored. Two ignores pre-existed. The third is
  the explicit baseline database test, separately executed successfully below.
- `ac6-fixture-build.log`, `ac6-fixture-producer.patch`, `ac6f6a2-source.sqlite`:
  populated synthetic v11 database created by actual ac6f6a2 application APIs in
  a temporary detached checkout. That checkout has been removed. No personal
  workspace database was accessed or copied.
- `ac6-upgrade-test.log`: separately passing migration comparing every existing
  table row before/after, restart equality, foreign keys, documents, structured
  content, formulas, layout geometry, calendar and local MCP policy.
- `timezone-concurrency-tests.log`: one producer per occurrence across two connections,
  unchanged snapshot revision for both timezone proposals and local briefings.
- `all-target-check.log`: locked offline all-target compilation passed.
- `node-tests.log`: 17 auth/transport/session tests passed.
- `native-credential-check.log`: existing dedicated private file validated, value
  never emitted. Credential was neither replaced nor committed.
- `native-cases-test.log`, `native-controls.log`: Rune Runtime pointer controls
  create paired real Store proposals, approve only one arm, and save an explicit
  evidence-bound synthetic test score; consent controls do not trigger account access.
- `connector-snapshot-test.log`: inherited grant history survives migration and
  bot replacement with foreign keys enabled. Full suite additionally tests actual
  State snapshot saving after grant creation.
- `foreground-cli.json`: actual proposal-only once exits 0; invalid duration exits 2.
- `inspect-hello.json`, connector tree/action files: native GPU headless inspector
  on a project-specific private socket. A revision-fenced consent click was observed
  and cleared; no authorization/account request was initiated. Failed capture-path/
  overwrite/unsupported action requests were corrected using documented APIs;
  stale revision was refreshed. No runtime guard was relaxed.
- `provider-contract-tests.log`: official minimal scopes and expiry/revocation
  contract failures are tested. Calendar contract is narrowed to owned/primary
  calendar event read access. No provider configuration or account proof invented.
- fmt and diff checks passed.

Final native capture/tree are under the worktree's ignored SSD `target/captures/`:
`batch07-connectors-final.png`, `batch07-connectors-final-tree.json`.
This is synthetic native evidence, not sandbox/real browser, OAuth account,
upload/submission, office-suite acceptance or independent release review.

## Foreground operation

Use an existing absolute database path. Default supervisor proposes only:

```
STILLROOM_DB_PATH=/absolute/workspace.sqlite \
  cargo run --locked --offline -- --foreground-worker --seconds 60
```

`--execute-approved` explicitly permits the existing engine to claim individually
approved work; it never approves a task. `--once` is one bounded pass. Budgets are
1–3600 seconds. No system service is installed. Heartbeats retain a thirty-second
lease within the original five-minute hard deadline; stop/expiry uncertainty
quarantines the run without replay. Existing selected-agent local briefings retain
the calendar's app behavior. Native Approvals exposes exact owner reconciliation.

## Remaining gates

1. Actual isolated Chromium/native Computer acceptance is blocked by the current
   Docker socket group/no-new-privileges boundary. Do not bypass it. An authorized
   normal host session must run the existing infrastructure smoke/desktop check,
   then verify sandbox/egress/redirect/subresources and the native fixture flow.
   Existing credential path is in Native Viewer Integration; set TARA_NATIVE_AUTH_FILE
   for both foreground app and bridge without displaying the value.
2. No registered connector configuration was available. GitHub native consent/read
   flow is implemented but needs owner registration and separately consented live
   acceptance. Google Gmail/Calendar/Drive and Slack have official minimal auth,
   expiry/revocation and vault contracts, not enabled connections or concrete
   provider-specific secret storage/token exchange. Google verification/PKCE and
   Slack confidential broker/OIDC setup remain required. No live personal account
   was touched. GitHub tokens remain transient; remote revoke is owner-managed.
3. Real sites, arbitrary Computer input, ATS uploads and real submission remain
   disabled. ATS receipts prove local fixture validation only. Broader ATS and
   Wellfound access require separately authorized execution and reliable receipts.
4. Recurrence is a finite daily/weekly-style reviewed window, not monthly/cron or
   an installed daemon. Every generated task is awaiting approval; prior noncomplete
   outcomes block progression. Unknown recovery never creates a retry.
5. Skill activation changes an existing preferred reference with an explicit
   evidence/policy review, not tool authority or automatic prompt injection. Scores
   are human-entered; reviewer identity is locally owner-attested, not independently
   authenticated by an external evaluation service. No automatic promotion occurs.
6. Full independent/native/live acceptance and release certification remain open.

## Integration instructions

Return/use this one clean cumulative branch from ac6f6a2. If the lead has advanced,
create a separate review worktree and port the cumulative series there; preserve
its later core catalog and app/artifact additions. Resolve overlapping hooks/APIs
explicitly rather than restoring entire files. Do not reapply older standalone
worker/benchmark branches. Repeat locked all-target and focused approval/pause,
worker/recurrence/benchmark/connector/ATS/upgrade tests after resolving newer
conflicts. No push or merge has been executed as part of this assignment.
