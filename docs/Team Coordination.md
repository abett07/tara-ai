# Team coordination, procedures and Computer still preview

Base 4ab19ee. Branch feat/team-coordination. Owner requested specialist
selection, parallel execution, dependencies, aggregation, responsibility
management, reusable workflows/skills and Computer viewer.

## Contributors

All ten Dot and ten Muse Batch 02 files existed staged in their isolated
worktrees; lead recorded them without overwriting author files (6067bb7 /
e88bf80, integrated 0160392 / d7f39db). Standalone logs show 28 Dot and 30
Muse passing tests. Only responsibility_summary and skill_metadata are wired
in this slice; other eighteen primitives are retained, not user-facing
features. Dot-01 rename ea2f1ec remains a separate integration task.
Codex's Workable 0e72f9b and schedule contract 29a7d68 were previously
integrated. New Codex task generated team_dependencies.rs, seven passing
standalone tests, local commit a76fac8. Lead adapts agent ID zero to existing
primary identity and integrates the graph. No new live provider requests.

## Native Goals and Activity

- Explainable specialist ranking uses exact overlapping words in task and
  local agent name/instructions. No claim of semantic capability or model
  accuracy. User selects recipient; no automatic permission grant.
- Explicit owner-authored JSON dependency batches: 1–12 tasks, up to 32
  batches per agent, validated recipient and acyclic graph. Queue up to four
  ready source delegation proposals at a time. Each source and recipient
  approval stays independent. Persist task-to-parent and parent-to-child
  links. Only actual completed recipient runs satisfy dependencies, not
  completed handoff receipts; denial/failure/unknown blocks dependents.
  No automatic retries. Owner manually queues subsequent ready work.
- Responsibility counts use Dot's grouping helper over latest 200 handoffs,
  and batch UI shows per-task status. Existing handoffs are tracked by
  immutable source/recipient links, not inferred from response prose.
- Parallel runtime supports at most two live durable claims for Reason
  operations on distinct agents; external/local tools wait while any run
  is active. Claim limit checked transactionally. In-memory streams are
  independently drained and stopped by run ID. Existing exact approval,
  provider context, claims and unknown outcome rules apply. Normal chat
  still serializes against durable work. This is bounded foreground
  concurrency, not always-on/hosted execution. No live concurrency test.
- Recipient explicitly shares a completed result of <=2000 bytes to its
  originating coordinator; no hidden automatic result transfer. Stored
  one-use local shared copy with parent/child provenance; no automatic
  model context or history deletion. Goals lists shared results, and
  an explicit aggregate command creates a local table draft with latest
  20 shared results, marking >1000-byte cell excerpts. No automatic save,
  external send or model synthesis.

## Reusable procedures

Completed local note/checklist/reason plans can be saved as workflow
references. From a completed approved reasoning run, owner writes a
bounded procedural skill name and 1–12 instruction lines, validated using
Dot's skill_metadata. Version records scoped to agent, source ID and kind;
up to 100 records per agent. Reuse copies inert text to empty chat draft,
does not execute, grant capabilities or inject automatically. Manual
authoring and version lineage, not evaluated SkillLens extraction,
promotion, rollback UI or autonomous learning. No grant of other agent data.

## Computer viewer

Add separate fixed preview_fixture_page MCP definition and /browser preview.
Owner approves capture of 640x360 still from fresh synthetic isolated
Playwright context; all network requests blocked; context closed. PNG
bounded to 96 KiB, result size bounded and decoder limits dimensions and
allocation; native Rune Pixels render selected agent's latest exact
completed preview in existing Computer dialog. No credential in result,
arbitrary URL, real form, existing desktop capture, live streaming,
input forwarding, takeover or per-agent persistent desktop. Existing
noVNC manual handoff unchanged. Browser bridge must be explicitly restarted
by owner to expose new tool definition; no daemon/service change performed.
Actual screenshot generation and settled visual QA deferred.

## Verification

All-target offline check, formatting, diff check and Node syntax passed.
22/22 selected Nextest tests passed, 178 not selected. Tests include
dependency cycles, diamond, unknown, capacity, strict graph parsing,
source/recipient scope and restart, stale snapshot, share isolation,
skill save, concurrent independent claims, existing adaptive coordinator,
and bounded synthetic PNG decoding. Initial fixture reopen used uninitialized
Store revision; corrected to normal State::from_store. No full suite,
native visual acceptance, actual live provider concurrency, actual bridge
capture, or independent audit. Existing provider source and dependencies
unchanged; no infrastructure or owner data touched. Release HOLD.

## Next contributor batch

See [[assignments/Dot-Batch-03]] and [[assignments/Muse-Batch-03]]. Codex dependency implementation completed; next larger work packet should focus on isolated per-agent browser sessions and native streaming transport, without broadening egress or copying credentials. Not dispatched in this checkpoint.

Follow-up: [[Reviewed Team Assistance]] supersedes manual-only dependency queueing and text-only skill authoring for new reviewed requests. [[Live Fixture Viewer and Native Tables]] extends the still preview to temporary live synthetic contexts, exact result excerpts and owner-scored skill evidence. Full real-site/browser and independent acceptance remain open.
