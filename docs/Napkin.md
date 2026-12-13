# Napkin — curated engineering runbook

Read and curate at session start. Keep recurring high-value rules, maximum ten per category. Record chronological milestones in [[Progress]], not here.

## Execution and validation
1. **[2026-12-11] Renders do not prove interactions.**  
   Do instead: exercise actual pointer/keyboard and semantic actions; report each evidence type separately.
2. **[2026-12-11] Inspector revision races during animation.**  
   Do instead: wait for idle, refresh the tree, retry only revision races and assert the actual destination.
3. **[2026-12-11] Rune Kit internal input keys repeat.**  
   Do instead: identify controls by public component paths.
4. **[2026-12-11] Theme flags can disagree with state.**  
   Do instead: assert rendered canvas pixels and explicit CLI appearance.
5. **[2026-12-11] Mutation survivors reveal weak tests.**  
   Do instead: add targeted assertions for startup storage errors and provider model persistence, then rerun the same sample.

6. **[2026-12-11] Filtered lists can shift during pointer selection.**
   Do instead: avoid animating result positions, settle frames for regression tests and assert the exact selected stable template before confirming import.

## State and persistence
1. **[2026-12-11] Concurrent migration edits conflicted.**  
   Do instead: assign one migration owner, back up the database and test upgrade/restart.
2. **[2026-12-11] Reply text is not reply state.**  
   Do instead: use structured references, test send/cancel/restart.
3. **[2026-12-11] Uncertain submissions are not known failures.**  
   Do instead: reconcile authoritative receipts; do not blindly retry.
4. **[2026-12-11] Regranting identical content is a new authorization.**
   Do instead: bind approvals and plans to immutable grant IDs and content revisions; never revive revoked approvals.
5. **[2026-12-11] Terminal events can replay.**
   Do instead: verify the current run and durable terminal status before proposing the next step.

## User directives and safety
1. **[2026-12-11] One native cohesive application.**  
   Do instead: share service boundaries; do not introduce React/Electron/WebViews or standalone clones.
2. **[2026-12-11] Agent templates do not grant privileges.**  
   Do instead: review imported data, use explicit permissions and approvals.
3. **[2026-12-11] Documentation and code move together.**  
   Do instead: update relevant vault notes and Git in the same milestone; never claim untested functionality.

## Persistent intelligence boundaries
1. **[2026-12-11] Snapshot writers delete/reinsert parent rows.** Use stable IDs without cascading memory/Soul/grant foreign keys to those parents; seed legacy identity versions before the first edit.
2. **[2026-12-11] A changed transcript hash is not a forget barrier.** Track source aliases and suppress them transactionally, including in-flight extraction; pending suggestions never auto-promote.
3. **[2026-12-11] Raw text size differs from serialized context size.** Measure JSON/POLICY output and apply the same limits in persistent and temporary sessions.
4. **[2026-12-11] Background results must preserve unrelated drafts.** Refresh suggestion records without resetting a user's current edit.

## Independent review lessons

- Required archive entries are not validated just because they exist: verify bounded package metadata and relationships before accepting import.
- Accessibility tree text is not proof of a visually reviewable approval. Use character wrap for exact data and inspect settled desktop/mobile screenshots, including the terminal character.

- Add new foreign keys referencing agent_runs only after the legacy tool migration has renamed/recreated that table, including in synthetic fixtures.

- When reopening a Store for an integration write test, initialize its optimistic revision through the normal State load path.
- A completed delegation receipt is not a completed specialist task; dependency readiness follows the recipient run.

- Separate bounded frame data from session status messages so slow rendering cannot discard takeover acknowledgements.
- Treat agent-to-agent result sharing and AI synthesis as separate explicit data transfers; only selected shared text enters the synthesis prompt.
- Label user-scored skill comparisons separately from controlled empirical evaluation.

- A range paste preview must bind the entire table draft, not only destination indices; changed data requires review again.
- Dashboard source revisions are explicit; suppress values from a changed source until reviewed refresh.
- Skill preference and promotion eligibility are not execution authorization or scientific validation.

- A description belongs to one source observation, not the stable listing identity; do not carry old text into newer missing observations.
- A pause fence must be checked within the claim transaction; expiry reconciliation must still run while paused.

- A local profile suggestion must not overwrite a recorded answer or become confirmed by copying. Revalidate the exact pinned profile value and all draft inputs.

- Project records and private goals have different ownership; never silently migrate or share private goal data. Project completion is explicit, not inferred from milestone counts.

- Local MCP access restoration is not approval: blocking must terminalize old queued work and claim must recheck policy before cache/dispatch.
- Inbox records are historical source snapshots, not proof the deadline is still open.

- Formula preview must bind exact input text and full table draft; validate all local references and dependencies before evaluating, then reject the entire batch on any invalid result.

- Persist formula definitions with the same table revision and verify numeric results transactionally; explicit removal retains values.
- PDF/ODP file validity and native editor/office-suite visual acceptance are separate gates.
- Fixed-offset calendar date review must not imply DST or external calendar synchronization.

- Do not weaken forbid(unsafe_code) to integrate a PDF renderer. Verify safe binding availability and glyph coverage before claiming Unicode support.
- XLSX only exports validated arithmetic ASTs as formulas; ordinary input remains inline string. Header-row offset must be applied to references.
- Scheduled local dashboard refresh binds widget revision and exact table/column; manual edit disables prior policy.

- Authenticated fixture acceptance through the existing approved loopback worker does not establish real-site egress isolation. Do not enable external navigation from a successful synthetic smoke.
- ATS validation receipt and submission confirmation are distinct. Exact original-byte proof is not an upload.
- Heartbeat cadence should be bounded independently of rendering and final result must recheck lease authority.

- Use installed Pango/Cairo GI through bounded fixed local renderer; keep unsafe Rust prohibition and reject missing glyphs.
- Named-zone calendar preview must resolve each occurrence independently across DST, then bind exact reviewed UTC instants before save.
- MCP paginated catalog must reject duplicates and incomplete/cyclic pagination before matching exact reviewed tool.

- An additive column migration needs a readiness check, not only table presence; test upgrade from existing v11.
- Headless proposal maintenance must never consume an existing approval. Test both awaiting and already approved rows under actual supervisor.
- Local OAuth grant presence is not live verification; failed/expired callback never establishes connection.

- Headless worker must not silently create or migrate a legacy workspace. Require explicit existing private v11 target and separate owner activation.
- A recent heartbeat is recorded evidence, not proof a worker is alive now.
- rmcp defaults can recover expired sessions by retrying POSTs; disable reinitialization and retry, keep exact raw review and one-shot call.
- Stagehand attachment does not establish browser sandbox acceptance; retain Playwright until verified.

- Early schema v10 may still have the nine-column local-only run table. Normalize exact known layout before receipt migration; cancel unreceipted legacy approvals. Rehearse on private backup first.
- Preserve interrupted contributor work as a checkpoint, port only nonoverlapping reviewed changes. Do not duplicate production schedulers or widen worker authority.
- Gmail header preview is temporary; persist only scoped count/digest and never equate standalone grant with agent permission.

- Select existing workspace explicitly, verify private backup and row preservation before activation. A running proposal worker is not autonomous provider dispatch.
- One-time Gmail grant move must share standalone lock, bind exact source revision and selected owner, avoid duplicate tokens; cross-store crash gaps fail closed.
- Offline marker restoration is not real website login. Quarantine downloads by exact bytes/hash; export only after user chooses new file. Pause revision changes invalidate pending receipts.

- Playwright routing is not an independent external egress firewall; redirect handling can bypass a first-request route callback. Keep internal-only until separately verified external network enforcement.
- Unknown context creation or close must retain capacity/quarantine. Never free it just because close was requested.
- Connector receipts must match stored review and pause revision, including pause/resume cycles; expired approvals cannot dispatch.
- Employer name is owner-asserted, not proven by ATS board identifier. Local application review is not transfer/submission authority.

- Treat contributor evidence contracts as test-only until mapped to trusted runtime evidence. Do not substitute an evidence classifier for enforcement or self-certify independently.

- SDK typed parsing is additive; never use a lossy typed projection instead of exact raw MCP review.
- A controlled benchmark must distinguish actual observed client execution from proposed provider configuration and synthetic scoring; missing live evidence blocks activation.
- Cross-agent status sharing should read current exact revision, not persist a second copy of project contents.
- Persistent local monitoring is opt-in and bounded; quota exhaustion disables the monitor instead of deleting evidence.

- SDK-managed lifecycle does not replace exact raw argument/schema checks; reject unrequested messages and forbid implicit retries and session recovery.
- Desktop notification submission is not human receipt. Claim before I/O and never replay unknown delivery; send only generic text.
- Calendar and Gmail tokens have separate exact scopes and local grants; no cross-use or live connection claim without verified consent/read.

- Memory-derived skills need durable source revision and exact selection binding through approval, dispatch and completion; block manual promotion bypass and unsupported recursive extraction. Historical retention is not erasure.

- Existing foreground proposal progression consent does not grant unattended worker progression. Require a distinct expiring policy; unknown outcomes never qualify for retry. Synthesis requires exact shared excerpts and isolated context.

- A completed provider event may expose usage; capture only bounded model/count fields. Missing counts are unknown, not estimates. A rubric tie is not evidence of improvement; no activation.

- Named AppArmor profile can be unconfined; verify actual process label and enforcement. Offline compilation is not attach/runtime proof. Do not fall back to unconfined or shared browser.
- A synthetic fixed-origin read mediator is not general HTTPS egress enforcement. Keep fixture IP exceptions isolated, pin per connection, deny all redirects until reviewed, and distinguish credential exclusion from actual authenticated session isolation.

- Socket inactivity timeout is not a wall deadline; bound the entire request/handshake/body and test a synthetic drip stream. Verify SNI/hostname, explicit trust and exact certificate pin separately from numeric destination pin. A process-local revocation latch is not a durable transactional credential authority.

- Additional restriction eligibility must be checked at proposal, approval and claim; restoring eligibility cannot restore a revoked approval. Older worker versions cannot enforce a new policy table: never mix versions on deployment.

- Event-triggered proposals must be atomically linked to the exact event, owner and scope. Recheck grant/revision/pause/expiry at approval and execution; no automatic external dispatch or replay after stop. Matching app and worker versions mandatory.

- A local deterministic preflight receipt is a restriction, not a security certification or approval. Bind it to exact canonical run identity, policy and pause revisions; changing policy cancels old queued tool decisions in both directions.

- A save-dialog selection is not an export approval. Recheck source digest and destination directory identity; use descriptor-relative exclusive creation and no-follow path traversal. Never claim rollback if a newly created file may be incomplete.

- Commit a refresh attempt before token-endpoint I/O. Pending and unknown both deny new reads even if the local token looks valid; remote exchange and local vault save are not transactional with SQLite.

- A local registered grant and historical completed read are not present connectivity. Local eligibility changes must invalidate old read reviews, preserve unknown refresh quarantine and never claim remote effects were recalled.

- Additive migration shortcuts must check new columns as well as table counts; test upgrading an otherwise complete latest-schema database. Scope duplicate-name checks and writes to the same owner as reads.
- A new recurrence kind must bind its exact raw rule into lifecycle review digests and resume resolution, not only tick/create paths. Conflicting rule kinds fail closed; unknown outcomes never authorize backfill.

- Never classify connector authority from a GET/LIST token or mint a second in-memory approval state. Reuse shared durable run claims; bind the full raw definition, arguments, owner/chat, nonce and response ID. Strictly reject unsupported response shapes, persist redacted verified metadata, and quarantine uncertain outcomes without replay. A fixture catalog or generic OAuth grant is not a live connection.
