# Adaptive coordinator — first implementation slice

Base bc47707, branch feat/adaptive-coordinator. Advances historical
SR-002, SR-017, SR-018, SR-019, SR-022, SR-027, SR-143, SR-206.
No claim of full requirement closure. Owner-directed build phase; focused
invariants now, broad/native/independent acceptance during stabilization.

## Reviewed planning

From an explicitly shared, incomplete goal, Suggest plan with AI creates
a durable reasoning proposal in the current agent/conversation. The
existing selected provider and exact scoped reasoning context are used;
no provider/auth source changes, no new API fallback. The prompt includes
the exact goal revision and grant identity. Before approval and claim,
revalidate the goal, grant, owner and reconstructed prompt. No private
context is transferred to a different bot. Existing permitted memory and
personal context remain governed by the existing reviewed reasoning
snapshot. The planning request is not itself authorization to run steps.

A completed planning response is strictly decoded as one JSON object
with 1–6 note/checklist/reason steps, each <=500 bytes. Reject extra or
duplicate JSON keys, unregistered operations, control characters,
delimiter injection, reserved internal prompts and duplicate suggested
steps. User opens an editable ordered text draft in Activity, then
explicitly creates a plan; edited steps remain restricted to the same
local drafting/reasoning subset. The save transaction revalidates the exact
completed approved run, current goal/grant/context, active plan conflict
and one-use acceptance. A new ordered plan creates only its first
awaiting-approval run. Existing step approval/claim/recovery applies.
Dismissal consumes only the suggestion, not historical run results.

## Adaptive revision

A blocked plan in its original conversation can request a replacement
using bounded prior step statuses, task excerpts and result excerpts.
Only known terminal outcomes qualify. Running or uncertain outcomes,
delegated prior work, revoked/reissued grants or changed goals reject
revision; no automatic retries. Only one accepted successor per predecessor.
Previous plan and run history are unchanged. Prompt size is capped at
4096 bytes; large prior histories may be rejected instead of silently
sending an unbounded context. The owner reviews and approves reasoning,
then edits and accepts the replacement. This is human-supervised
replanning, not continuous autonomous or parallel planning.

## Specialist coordination and artifacts

Goals offers explicit recipient selection from up to 20 existing
nonarchived conversations of other agents. The user writes the exact
handoff task; no implicit goal or memory copy. Preparing it populates
the existing /delegate composer without overwriting an existing draft.
The source delegation requires approval; creates exactly one recipient
reasoning proposal that independently requires approval. Additive durable
coordinator_handoffs links source and recipient IDs atomically.
Activity reports recipient status without copying private result text.
Source completion signifies successful handoff, not completion of recipient
work. Old historical delegations have no backfilled links. Automatic agent
selection, specialist teams, cross-agent result aggregation, dependencies
and parallel execution remain open.

Goals also shows completed step counts and Prepare plan tracker in Spaces.
This creates an editable local table draft of the selected agent's plan
step numbers, operation, bounded task excerpts and recorded status, with
no automatic save or live synchronization. Reuses MUSE-01 table editor,
revisioned storage and guarded CSV export. No new standalone dashboard.

## Verification

All-target offline cargo check, formatting and diff checks passed. Focused
Nextest: 5/5 selected tests passed, 177 not selected. Synthetic completed
reasoning tests cover strict parsing, explicit approval, inert completed
output, wrong-agent rejection, invalid operation, one-use acceptance,
ordered progression, denied-step replacement, preserved history/restart,
tracker status, revoke/regrant and unknown-outcome blocking. Existing
delegation regression checks persisted parent-child link and recipient
denial status. Initial fixture failure traced to creating the handoff FK
before legacy run table migration; fixture order corrected. No actual
provider inference, native Inspector visual/runtime acceptance, full
regression suite, Codex review or independent verdict in this slice.
No changes to PostgreSQL/Redis/browser services, no live credentials
or ATS actions. Release HOLD; no push/merge.
