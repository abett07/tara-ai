# Reviewed AI-generated team dependency plans

Base cd1dd52, feat/reviewed-team-planning. Advances SR-018, SR-022,
SR-027, SR-028, SR-029 and SR-206 without claiming full closure.

Goals now offers Suggest a team dependency plan from the explicit task
entry. Uses existing reviewed team assistance Reason operation with new
Plan input. Outgoing prompt includes only the explicit task and at most
20 eligible specialist conversation pairs and display names in addition
to existing exact reasoning context. No other agent's private instructions
or memory is included. Current candidate list and prompt are revalidated
at approval, claim, draft review and acceptance. Model output is inert JSON
of 1–12 tasks; existing strict parser and dependency graph reject invalid
shape, IDs, cycles, missing dependencies, reserved prompts and invalid
task text. Only candidate pairs in the current reviewed list may be used.

Activity renders an editable JSON draft and wrapped per-task review text.
Owner explicitly saves the edited proposal. Transaction revalidates
the completed exact approved run, scope, current candidate list and edited
graph, then creates an ordinary dependency batch in manual mode.
Additive team_assist_accepted records the source run and batch atomically
and prevents duplicate acceptance, including after restart. No tasks are
queued automatically on acceptance; existing queue controls, opt-in auto
progression, two-slot reasoning, per-handoff and per-recipient approvals
remain authoritative. No new provider call outside the reviewed pipeline.

All-target offline check, formatting and diff checks passed. Five focused
Nextest tests passed (238 not selected), including new lifecycle test with
synthetic model completion: cross-agent rejection, invalid recipient and
cycle rejection, edited task persistence, no run creation at save, replay
rejection before and after restart, explicit queue creates awaiting
approval. Actual live inference, native settled visual acceptance, full
regressions and independent review not performed. No release PASS.

## Parallel Codex checkpoint

Lead dispatched Codex GPT-6.1-Sol on feat/browser-local-auth, worktree
/run/media/gypsy/frr/tara-build/codex-browser-local-auth at cd1dd52.
Codex produced tools/browser/native-auth.mjs before bounded session
timeout. The file passes node --check, but planned test file was not
created. A subsequent combined lead authentication integration command
was blocked by tool safety checks; no integration command was executed.
No bypass attempted. Draft remains uncommitted in its isolated worktree.
Existing browser transport is unchanged; no authentication upgrade,
real-site egress, credentials, or new service setup is claimed. Evidence:
 /run/media/gypsy/frr/tara-build/evidence/codex-browser-local-auth.log.
Browser auth integration and targeted behavioral tests remain open.
