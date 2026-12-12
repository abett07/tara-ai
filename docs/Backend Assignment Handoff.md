# Backend assignment handoff — 2026-12-12

These are local implementation checkpoints in isolated secondary-SSD worktrees.
No push, merge, service installation, live website navigation or paid inference was
performed. Lead app/UI/Store/provider files and Dot/Muse worktrees were not edited.
The main checkout was already on feat/skill-promotion-grid with active changes when
inspection began, later advancing to f8ea8d5. New Rust branches use the requested
84b48b4 base. Browser work resumes the existing cd1dd52-based worktree.

## Checkpoints and owned files

| Work | Branch / checkpoint | Owned implementation |
| --- | --- | --- |
| Browser boundary | feat/browser-local-auth / cfb27e7 | tools/browser/native-auth.mjs, native-auth.test.mjs, native-transport.mjs, native-transport.test.mjs, server.mjs, sessions.mjs, sessions.test.mjs |
| Worker infrastructure | feat/backend-worker-leases / 363de49 | src/backend_worker.rs, tests/backend_worker.rs |
| Ashby source | feat/backend-ashby-public / f6a4943 | src/records.rs, src/search.rs |
| Controlled benchmarks | feat/backend-skill-benchmarks / a2e26f9 | src/skill_benchmark.rs, tests/skill_benchmark.rs |

Each branch also owns its named contract note and an appended docs/Progress.md
checkpoint. Those append-only progress edits will need combining by the lead.

Browser implementation commits in order are e70ce04, 655fdbc, 2f0cd96 and cfb27e7. Review all four
together. The latter commits retain uncertain request IDs through the bridge lifetime,
add shutdown acceptance and reject native/Playwright credential reuse.

## Focused verification

Evidence directory:
 /run/media/gypsy/frr/tara-build/evidence/backend-20261212/

- browser-tests.log — 17/17 synthetic Node behavioral tests. server.mjs syntax passed.
- worker-tests.log — 5/5 tests, including competing SQLite connections and restart fencing.
- schedule-tests.log — 9/9 existing proposal-schedule tests.
- worker-check.log — all-target locked offline Rust compilation passed.
- ashby-tests.log — 3/3 tests, including native reviewed command to saved records.
- ashby-check.log — all-target locked offline Rust compilation passed.
- benchmark-tests.log — 3/3 evidence/provenance/review tests.
- benchmark-check.log — all-target locked offline Rust compilation passed.
- upstream/ — read-only pinned source, license, interface and security assessment evidence.

Build artifacts are under /run/media/gypsy/frr/tara-build/target-backend. Focused Rust
commands use CARGO_TARGET_DIR at that path, CARGO_PROFILE_DEV_DEBUG=0, --locked --offline.
Run the named integration target backend_worker or skill_benchmark in its own worktree.
Ashby tests run with --lib ashby. Scheduling uses --lib schedule::. Rustfmt checks on
owned modules and git diff --check pass. Broad independent QA remains deferred.

## Integration ownership and unresolved boundaries

The earlier safety-blocked lead command remains unresolved. Do not bypass it by running
a combined integration command. Review each backend checkpoint and coordinate ownership
before applying it to the current lead branch.

Browser: lead owns src/desktop_live.rs credential loading, per-action request IDs and
receipt validation. Until that client contract is wired, the old marker-header viewer
is deliberately refused. Provision a dedicated private native credential through an
owner-reviewed setup action. Review [[Native Fixture Authentication]] before integration.
Existing infrastructure source requests sandboxing and an internal network, but
Docker denied access to /var/run/docker.sock during read-only runtime inspection.
Actual browser sandbox launch, OS egress, redirects and subresource isolation remain
unverified; all real-site navigation stays disabled. Synthetic tests do not close that gate.

Workers: lead owns module registration, additive migration placement after existing run
migrations, exact approved claim acquisition, cancellation propagation and terminal
history/plan reconciliation. The backend is callable and tested, but no application
worker/daemon is wired or installed. Cooperative callbacks cannot be forcibly killed;
unknown work consumes a quarantined slot and cannot auto-replay. See [[Backend Worker Leases]].

Ashby: existing /jobs ashby BOARD reaches the shared approved fetch and record contracts.
Lead can update help text separately. External search bridge filters were not changed;
cache semantics remain pinned to the existing approved search definition.
Only synthetic board responses were used. See [[Ashby Public Adapter]] and
[[Upstream Job Extraction Assessment]].

Benchmarks: lead owns registry/manifest persistence, authenticated independent reviewers,
approved inference orchestration and UI. The library validates identical inputs and
immutable run/review evidence but cannot authenticate a reviewer from a supplied string.
It never generates real scores or promotes a procedure. See [[Controlled Skill Benchmark Backend]].

Git author identity was absent. These local checkpoints use Codex <codex@localhost> via
per-command configuration; repository/global Git configuration was not changed.
