# P0 M1, M2, M4, G1 and G2 repairs

Owner-directed continuation on isolated `feat/codex-p0-lanes-repairs`, based on intake `8bd397f` and application `018dede`. No production or contributor checkout changes, deployment, live account requests, new service or release acceptance. Existing requirement counts and release HOLD remain.

## Source attribution and conflict resolution

Retained candidates were imported in this checkout only, in order G1, M4, G2 using three-way patches against their common `a5cf91a` base. All applied cleanly; both additions to shared application/storage files were preserved. Exact patches, original cron module and SHA-256 inventory are outside Git at `/run/media/gypsy/frr/tara-build/evidence/codex-p0-lanes-repairs-20261213/source-intake.json` and adjacent files. These are attributed contributor candidates, not independently accepted implementations. M3 was excluded from this requested repair slice.

M1's retained standalone ChatStore is not registered or used: production remains the existing native State/SQLite chat store. Its prior 10-pass/2-failure result motivated guards in the actual dispatch/completion path. Existing M2 transport is inherited from `018dede`.

## Repair boundaries

- M1: streaming completion binds the originating conversation ID, agent, transcript, instructions and effective provider configuration. Selection changes do not redirect a result. Draft/reaction changes do not invalidate a result. Cancelled/invalidated partial results are discarded; terminal callbacks consume the pending stream once. Selected-chat Stop cannot stop a different chat; workspace pause still stops all local streams. Native dispatch retains conservative single-stream serialization.
- M2: the existing Computer card participates in native keyboard traversal and Return activation; opening and Back restore focus with the actual pinned Rune API. Transport tests use synthetic local fixtures. No new real-site access is authorized by this change.
- M4: integrates strict five-field cron with an IANA zone, explicit earlier/later fold, skipped DST gaps, bounded search and durable future occurrences through the existing approval queue. Impossible-date creation rejects immediately and persisted malformed rules remain bounded. Native lifecycle review must include exact cron bytes and resume to a future slot; changing a rule invalidates a pending review.
- G1: legacy complete-schema databases must pass ownership-column readiness before taking the migration shortcut. Legacy global items migrate to primary agent 0. Spaces with equal names in different agents are independent. Save rejects nonexistent/negative owners and duplicate/invalid item IDs; views and mutations remain scoped.
- G2: version 1 specs accept legacy documents missing the version, reject unsupported versions/unknown fields, and preview at most ten deterministic local slots without writes. Stored legacy raw bytes/digest are preserved across restart and execution; unsupported persisted versions cannot generate output or erase historical occurrences.

## Verification

Evidence directory: `/run/media/gypsy/frr/tara-build/evidence/codex-p0-lanes-repairs-20261213`.

All final gates passed against this checkout:

| Gate | Result | Evidence |
| --- | --- | --- |
| `cargo fmt --check`, `git diff --check` | Pass | Final worktree checks |
| `cargo check --locked --offline --all-targets` | Pass, 10.56 s | `check-final.log` |
| `cargo build --locked --offline --bin muse-inspired` | Pass, 39.05 s | `build-final.log` |
| Native P0 guards | 8/8 | `focused-p0_.log` |
| Scheduling integration | 27/27 | `focused-schedule__tests.log` |
| Cron parsing, DST, bounds | 8/8 | `focused-schedule_cron__tests.log` |
| Local routines, versioning, legacy restart | 18/18 | `focused-local_routine__tests.log` |
| Agent workspace scope | 1/1 | `focused-workspace__tests.log` |
| Storage and provider context | 17/17 + 10/10 | `focused-storage__tests.log`, `focused-provider_context_tests.log` |
| Browser agent contracts | 9/9 | `focused-browser_agent.log` |
| `node --test tools/browser/*.test.mjs` | 26/26 | `m2-node.log` |
| Headless screenshots and element trees | 4/4 at 390x900 and 1440x900 | `capture-manifest.json`, `bot-{details,computer}-{390,1440}.{png,json}` |
| Actual native Rune inspector | Pass | `inspector-result.json`, adjacent trees/screenshots |

Focused Rust total: 98 passed, zero failed or ignored. Gates used one shared heavy-build lock, one compiler job, the SSD `target-integration`, and SSD temp files. Test-only `RUST_MIN_STACK=67108864` follows the previously documented native State test stack requirement. No security settings changed. Existing dead-code warnings remain. Broad full-suite and independent stabilization review are deferred by the owner-directed build-phase instructions; this is not a release verdict.

The first check was interrupted (exit 130) when a contributor started a separate heavy build after the idle scan; Codex stopped its own check and resumed after yielding. No overlapping builds were kept running. The resumed and final checks passed. Retained failures: `m4-native-fail-first.log` proves the real native cron lifecycle omitted its rule; `m4-fixture-failure.log` records an unrelated one-shot firing in a candidate cron fixture. The latter was corrected by cancelling the seeded one-shot before testing cron, preserving the assertion that cron cannot fire early. The impossible-calendar test now separately checks creation rejection and bounded resolution of malformed persisted data.

Native inspector hello independently reports protocol `rune-inspect` v2, Unix transport, exact revision `a62f7a4f63b86546a8995bb592b8581bbe18a95e`. The project-specific socket was in the evidence directory. Revision-fenced focus, actual Return input, Computer navigation, Back focus, Return and card-focus restoration passed in a synthetic demo; the test app then closed using confirmed inspector quit. It did not open the personal workspace, attach a live browser or contact a website. Runtime tests also prove Tab and Space activation at both viewport widths.

Screenshots were inspected locally: mobile card text wraps within its bounds; the live native desktop screenshot shows a visible blue focus ring. Computer retains a vertically scrolling informational page with controls below the mobile fold. This repair does not claim reference visual fidelity, physical assistive-technology acceptance, real browser attachment, sandbox/egress certification or real-site authority. No credentials, personal database or authenticated captures are committed. Evidence hashes are in `evidence-sha256.json` outside Git.

## Integration contract and remaining gates

Integrate the repair commit through the coordinator's isolated review branch. Base application is `018dede`; parent `8bd397f` contains the earlier intake documentation. The repair changes `src/{app,lib,local_routine,schedule,schedule_cron,storage,view,workspace}.rs`, `src/ui/{activity,bots,product,workspace}.rs`, and this report/Progress/Napkin. Resolve later overlapping source edits explicitly; never replace newer application files. The original G1/M4/G2 contributor worktrees are unchanged.

Apply application and worker source updates together; no older worker should share newly versioned routine or recurrence state. Run the documented offline check and focused gates against the coordinator's final combined schema before deployment. This branch neither changes the selected workspace nor installs/restarts a service. Legacy workspace ownership upgrades are additive at schema version 11 and tested on a disposable complete-schema database, with preserved item bytes and clean foreign-key checks. Existing approved runs/history remain; schedules only create new individually reviewable proposals. Unknown outcomes pause and require explicit reconciliation.

M3 remains outside this owner-requested repair slice. Independent stabilization, physical keyboard/a11y review and actual browser sandbox/egress acceptance remain open. Existing requirement counts and release HOLD are unchanged.
