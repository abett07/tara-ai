# Independent Dot handoff — UI and release HOLD

The owner's latest report says the pinned remediation build passed its prescribed native retest and the cancellation/exchange race had one winner in all 8192 trials. Separate tests confirmed three release-blocking gaps:

1. An unfinished provider reply can be saved as completed.
2. Brief SQLite contention at startup can leave the app in temporary mode.
3. Deleting a chat can leave an approval that cannot be dismissed.

The report also identifies source gaps in first-time OAuth recovery and provider completion handling. Treat these as open until independently reproduced and corrected. Live OAuth is untouched. Do not conflate frontend tests with release approval.

Frontend branch: feat/muse-recording-parity. Worktree: ~/Documents/Projects/tara-muse-parity. Read the exact committed tip SHA before testing. Base 3913cdb. Codex is paused at the owner's request; do not invoke Codex or use its quota. Use available independent security/testing specialists from Agency Agents, Rune Inspector/Runtime, Rust QA, property/fault/race tests, SQLite checks and any other suitable verified frameworks. Record tools actually used and distinguish independent agents from applied specialist methodologies.

Please reproduce the three confirmed regressions, investigate the source findings, and report exact fixes or retest criteria with evidence. In a separate isolated checkout, verify the new mobile/desktop navigation, appearance modes and persistence, archive/restore, per-agent library isolation, text/image limits, explicit draft attachment, removal confirmation, startup/migration integrity, and connector truthfulness. Challenge the frontend with stale callbacks, multiple agents, invalid files, cancellation, storage contention and restart. Review actual visual layouts at 390x900 and 1440x900 in both themes, including scroll/keyboard accessibility and touch targets. Use synthetic fixtures only.

Do not access private recordings, real credentials, original user workspace, or live OAuth. Do not push, merge main, modify another worktree or mark full parity/release accepted based on current tests. If asked to fix defects, make an isolated branch and record the exact patch/commit. Maintain HOLD until all independent and live acceptance gates close. Return a PASS/HOLD verdict and reproducible evidence for each tested scope.

## Native 3D avatar follow-up
Review the committed tip of feat/native-3d-avatars (base 0111e03) in ~/Documents/Projects/tara-muse-parity. Read [[Native 3D Avatars]]. Independently verify GLB generation and structure, clip/morph contract, single render ticker, actual preview frame change versus static thumbnail grid, pause/resume, per-agent ID/color persistence, legacy static images, cancel/reset, stale file callbacks, CPU/frame cost and native responsive rendering. Run scripts/qa-avatars.py on a disposable workspace; report measured performance rather than assuming a target FPS. Sharing is explicitly deferred. No live audio, external generation, CDN fetch or arbitrary GLB load is claimed. Keep all previously reported release blockers open. Codex remains paused; use independent available tools and specialists.
