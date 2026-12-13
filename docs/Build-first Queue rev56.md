# Build-first queue — STATE rev56 reconciliation

Baseline integration/build-first 536afd8, Rust 698/698 (seven opt-in skipped). Reopened Master Spec, Requirements relevant IDs, JOB_BUDDY_PARITY, Development Process, Progress, prior queue, registered MCP policies/cache, coordination, shortlist/data rights, memory grants and routine contracts. These are bounded local increments, not full requirement closure. Prior Muse C22/P125/M108/D7 ledger unchanged; no new independent per-ID acceptance available locally. All 262 SR and overlapping JB01–34 retained.

| # | Slice | Acceptance boundary |
|---|---|---|
| 36 | Exact local MCP tool restrictions (SR-074/234–235/238–241) | Selected-agent canonical endpoint plus exact tool name, separate reviewed restrict/restore, matching queued cancellation/revocation, proposal/approval/preflight/claim including cache wrappers. Test fresh cache denial and restoration only through new approval. No network contact or new grants. |
| 37 | Reviewed delegation recipient restrictions (SR-022/027–030/235/247) | Exact source agent and recipient identity restriction on registered handoff eligibility, check proposal/approval/claim and queued coordinator paths; invalidate matching unclaimed decisions without broadening recipient scope or reviving old approvals. No automatic cross-agent access. |
| 38 | Reviewed shortlist data rights (SR-214/242; JB12/33) | Exact owned local shortlist artifact revision and creation receipt, separately reviewed logical removal where dependencies permit. Preserve original job observations, candidate source and historical run evidence; block ambiguous dependencies. No file/backup erasure or employer interaction. |
| 39 | Reviewed explicit memory sharing (SR-006/024–025/234/243) | Separate exact memory revision and selected recipient review for new explicit local read grant; stale revision and replay denial, no implicit sharing or historical context recall. Preserve existing expiry/revoke fences. |
| 40 | Reviewed local routine history and next-slot inspection (SR-061–064/069/079/087–088) | Existing finite local-output routines: exact bounded occurrence history, next eligible slot or terminal/paused reason, distinguish missed/coalesced/unknown and explicit stop. No automatic retry, external dispatch or new always-on service. |

## Gates

Core ordering follows Master Spec: permissions, native agent teams, Jobs, memory, computer boundary then scheduling. #35 already provided a narrow synthetic local computer lease; actual enforcing P0 external browser/credential/takeover remains gated, no unconfined fallback or privileged profile loading. Further connector/domain/hosted capabilities remain open. Independent security, visual/native, migration, performance, accessibility and matched app/worker acceptance remain pending; no full parity claim, no live permissions/deploy. Release HOLD.
