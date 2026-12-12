# Codex backend integration handoff — 2026-12-12

All implementation was done in isolated SSD worktrees. No lead/contributor
worktree was edited; no push or merge. Integrated base 37237bd. During work the
lead advanced to 9063671 on feat/structured-artifacts-formulas with uncommitted
artifact changes. Its committed local MCP policy runtime checks were selectively
ported unchanged/preserved; no claim that the entire lead UI branch is integrated.
Release remains HOLD pending native and independently reviewed live acceptance.

## Cumulative local checkpoints

Apply all five in order to a separate review checkout from the lead's chosen
clean committed base. Do not apply the old standalone worker/benchmark checkpoints
again: their implementations are already ported here. The final checkpoint has
required upgrade/uncertainty/reconciliation fixes; earlier commits alone are not
sufficient for an existing-v11 workspace.

### 34f1428c386acb93455b3d629c26b3c640129d94 — Integrate dedicated authenticated native fixture viewer

Changed files:

- `docs/Native Viewer Integration.md`
- `docs/Progress.md`
- `src/desktop_live.rs`
- `src/lib.rs`
- `src/native_session_auth.rs`
- `tools/browser/native-auth.mjs`
- `tools/browser/native-auth.test.mjs`
- `tools/browser/native-transport.mjs`
- `tools/browser/native-transport.test.mjs`
- `tools/browser/server.mjs`
- `tools/browser/sessions.mjs`
- `tools/browser/sessions.test.mjs`

### f22fe5bafa6536d7a54cdeb7e9206c27a3de8351 — Integrate worker leases with approved runtime and pause fences

Changed files:

- `docs/Progress.md`
- `docs/Worker Runtime Integration.md`
- `src/app.rs`
- `src/backend_worker.rs`
- `src/lib.rs`
- `src/runs.rs`
- `src/storage.rs`

### 78ab8e0053ef41f8f74541711ba01d9f31757a19 — Bind controlled benchmarks to durable reviewed runtime pairs

Changed files:

- `docs/Controlled Benchmark Integration.md`
- `docs/Progress.md`
- `src/benchmark_store.rs`
- `src/lib.rs`
- `src/runs.rs`
- `src/skill_benchmark.rs`
- `src/storage.rs`

### 991f33ff09e66858d8efcd6cc0f0e5f76aa2fc67 — Integrate grounded synthetic ATS review and original byte proofs

Changed files:

- `docs/ATS Backend Integration.md`
- `docs/Progress.md`
- `src/ats_backend.rs`
- `src/lib.rs`
- `src/storage.rs`

### ad43187ad15a34089baabda39bbd568c2c8e8da2 — Integrate read-only OAuth reviews and stabilize backend fences

Changed files:

- `docs/Native Viewer Integration.md`
- `docs/Progress.md`
- `docs/Read-only Connector Integration.md`
- `docs/Worker Runtime Integration.md`
- `src/backend_worker.rs`
- `src/connector_backend.rs`
- `src/connector_oauth.rs`
- `src/connector_policy.rs`
- `src/lib.rs`
- `src/runs.rs`
- `src/storage.rs`

## Worktrees

All under `/run/media/gypsy/frr/tara-build/`:

- codex-integrated-native-auth — feat/integrated-native-auth
- codex-integrated-worker-runtime — feat/integrated-worker-runtime
- codex-integrated-benchmark-runtime — feat/integrated-benchmark-runtime
- codex-integrated-ats-review — feat/integrated-ats-review
- codex-integrated-readonly-connectors — feat/integrated-readonly-connectors (cumulative)

Each prior checkpoint worktree is clean at its own checkpoint. The final worktree
contains all code changes. The prior browser/worker/benchmark contributor branches
were read only, not modified.

## Review and integration ownership

Use a new review branch/worktree. Resolve these overlaps explicitly with lead:

- lib.rs: module registrations and dedicated auth setup CLI; keep already present
  connector_policy/capability/scope declarations once each.
- app.rs: only owned stream heartbeat/cancellation hooks. Preserve lead UI and app
  state additions. Browser Viewer continues existing native Rune Computer flow.
- storage.rs: keep lead's expanded core schema catalog. Add the separate
  backend_ready check, migrations after parent tables and additive Store methods.
  Nine backend tables plus the ported local MCP policy are required. Preserve
  all lead project/document/dashboard methods and optimistic revision handling.
- runs.rs: keep both exact approval/context/pause/local MCP policy fences and
  transactional worker reservation, unknown-aware serialization and completion.
- connector_policy.rs is the lead's 9063671 version, not a competing policy.
- Dot Batch 06 files were inspected without edits. No overlapping Dot filenames
  were created. Their generic nonempty-scope grant representation still needs
  an agreed no-scope OAuth representation; do not invent a provider scope.

Run focused approval/pause/worker/benchmark/ATS/connector/upgrade tests after
conflict resolution and compile against the actual lead tree. Do not overwrite
whole lead app/storage/lib files with this older application snapshot. No lead
integration command was executed and no overlap agreement is claimed.

## Verified evidence

Evidence directory: `/run/media/gypsy/frr/tara-build/evidence/integration-20261212`.
Build artifacts: `/run/media/gypsy/frr/tara-build/target-integration`.
Temporary fixtures use the SSD evidence/tmp directory via TMPDIR. No Cargo pins,
provider auth code or dependency manifests were changed.

- final-tests.log: 332 Rust library tests passed, 2 pre-existing ignored. Includes
  existing native control tests, original worker/benchmark tests, real approved
  Store/run integration, old-v11 upgrade, cancellation, unknown quarantine,
  owner reconciliation, scope/revocation and synthetic ATS original-byte tests.
- final-check.log: cargo check --all-targets --locked --offline passed.
- cargo fmt --check and git diff --check passed.
- browser-tests.log: 17 Node native auth/transport/session tests passed.
- native-tests.log, viewer-tests.log: credential and receipt/frame behavior tests.
- native-setup.log: actual cumulative binary setup command succeeded, without
  secret output. Private parent 0700 and credential regular file 0600, owner gypsy.

No real Chromium acceptance, screenshot evidence, provider inference, live OAuth,
personal-account read, external submission, file transfer, installed service or
comprehensive independent review is represented by these results. All test scores
and job/candidate data are synthetic test fixtures only, not evaluation results.

## Native viewer setup and genuine blocker

Dedicated credential exists outside source at
`/run/media/gypsy/frr/tara-build/private-native-viewer-20261212/credential`.
Use this absolute TARA_NATIVE_AUTH_FILE in both foreground app and bridge launches.
No browser or provider credential is reused; the bridge checks key inequality.
Do not print/copy the credential into notes, Git, run history or model context.

Docker socket access remains denied: this process lacks the active Docker group,
although the account is registered. sg/newgrp are unavailable and normal sudo is
denied by no-new-privileges. This flag/socket/group/approval settings were not
changed. A normal authorized host login with Docker access must run the existing
`./smoke --desktop` from tara-local-infra, then the bridge/native synthetic flow.
Actual sandbox/egress/redirect/subresource acceptance remains required before any
real-site enablement. Real-site access remains disabled.

## Backend coverage and remaining gaps

Worker claims/heartbeats/cancel/recovery/terminal state are integrated in the
existing application runtime. Quarantine holds capacity and agent/tool exclusion;
explicit owner stop confirmation plus evidence can reconcile capacity, retaining
unknown run history and requiring fresh approval for new work. Native owner
reconciliation UI remains lead-owned. No unattended executor was installed.

Benchmark Store APIs create separately approved baseline/skill proposals with
identical cases and exact skill revision/body/config lineage, resolve actual run
outputs, and accept explicit evidence-bound independent scores. Native case/score
UI remains lead-owned. No scores inferred or promotions performed.

ATS Store APIs use completed approved bundled synthetic form evidence, existing
source observations/drafts/candidate versions and exact original PDF/DOCX bytes.
Separate manifests and one-use local validation receipts are durable. The fixed
synthetic form has no upload field. No real submission receipt or transferred
resume is claimed. Broader ATS detection/submission remains unavailable until
separate execution review and verified browser boundary. Ashby was not duplicated.
Wellfound official terms/robots were assessed; no public automated access grant
was established and no Wellfound adapter was enabled. See ATS Backend Integration.

Connector Store APIs support owned exact reviews and one-use foreground official
GitHub public identity reads through separately consented no-scope OAuth. Tokens
are transient and cannot enter Store/log serialization. Local revocation is
durable; remote revocation is performed by the owner in GitHub's normal settings.
Native consent/review UI, registered client configuration and consented live
acceptance remain outstanding. No live account was accessed to satisfy testing.

See Native Viewer Integration, Worker Runtime Integration, Controlled Benchmark
Integration, ATS Backend Integration and Read-only Connector Integration for the
exact integration contracts and public source links.
