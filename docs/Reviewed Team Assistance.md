# Reviewed team assistance and automatic progression

Base a6c2817, feat/coordinator-next. Adds opt-in automatic queueing per
dependency batch, using a persisted flag and foreground scheduler tick.
Existing batches default manual. Ready slots account for awaiting/approved
or running nodes (four per batch maximum outstanding). A completed child
run, not a parent handoff, satisfies a dependency. A failed, denied, cancelled
or unknown node pauses automatic mode. Invalid recipients or unreadable
batch pause rather than dispatch. Queueing creates awaiting-approval source
handoffs only; source and recipient approvals remain independent. Turning
off auto mode does not cancel existing proposals. No always-on daemon.

Reviewed team assistance stores an immutable request type and reconstructs
its exact prompt against current data at approval/claim. AI recommendation
uses explicit task and at most 20 eligible specialist conversation IDs and
names (not other agents' instructions); strict output references a listed
pair or no match. User prepares the existing reviewed handoff command.
Synthesis uses latest bounded subset of explicitly shared results, with
source IDs visible in the prompt. It is text inference, not automatic
sharing or downstream execution. Skill extraction uses an approved completed
same-agent reasoning source (bounded task/result), strict JSON name and
instruction lines; user reviews and explicitly saves a local version.
Existing reasoning context rules apply; exact outbound context is reviewed.
No new provider credentials or fallback. No automatic skill execution.
Model extraction is not empirical evaluation or automatic promotion.

All-target offline compile, formatting/diff check and four focused tests
passed; no live provider requests, full regression or native visual QA.
Existing provider, tools and infrastructure retained. Release HOLD.
