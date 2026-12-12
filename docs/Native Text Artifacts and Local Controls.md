# Native text artifacts, local dashboard controls, inbox and MCP policy

Base 73f63c6; feat/native-documents-dashboard. Advances SR-133–136,
141,144,079–082,086,074–076 and 239; no full closure claim.

## Native text artifacts
Spaces > Documents provides agent-owned editable plain-text documents,
report drafts and presentation outlines. Separate additive local_documents
table, stable ID/revision, max 32 per agent/256 total, body 64 KiB UTF-8,
title 160 bytes. Report and outline starter headings contain no findings.
Exact snapshot, owner and conversation revalidation for save/removal.
Explicit native picker export of UTF-8 text through guarded create-new
export. No overwrites, external service, provider context, DOCX/PDF/PPTX
generation, block editing or formatted slide rendering yet. Batch 06
structured models will be integrated separately. Removal is logical,
not guaranteed secure erasure.

## Dashboard
Persistent full-width vertical card ordering, explicit move earlier/later,
exact current ordered widget snapshots, fixed abstract 12-column layout
validation from Muse. Existing size presets and reviewed source revision
refresh remain. Append-only local mutation history for create, edit,
refresh, duplicate, move and remove (duplicate also records creation).
Max 2000 events/agent, latest 100 loaded/20 shown. At capacity writes
fail closed rather than silently discard history. No drag/drop, arbitrary
2D placement, view telemetry, automatic/scheduled refresh or retention job.
Old cards without an order row retain ID order until first change.

## Local deadline inbox
Agent-scoped immutable source snapshots of due active projects, open
milestones and open commitments, exact source ID/revision/deadline
deduplication. Scan manually or opt into minute polling for selected
agent while app open; monitoring choice is session-local, not a daemon.
Read/dismiss explicit with exact snapshot check; dismissed record retained
and not replayed. Up to 200 records/agent including dismissed; capacity
failure surfaced, no silent deletion. Historical snapshots may differ
from current source. No private personal goal sharing, actual email,
OS push or scheduled briefing generation. The live Inbox replaces
the old email placeholder; demo unchanged.

## Local MCP
Typed read discovery and potentially side-effecting invocation metadata,
scope-delta preview and explicit local agent-level block/restore.
Preserve preexisting eligibility with per-call approvals by default.
Blocking transaction revokes approved and cancels awaiting MCP runs,
preserves immutable approvals/history and updates plan terminal state.
Proposal, approval and claim gates check current policy; before cache
lookup. Restoration never revives old runs or grants tools; fresh review
required. Already dispatched external actions may continue. No service
credentials, third-party OAuth, external account connection, remote
revocation or changes to trust/allowlist. Other agent permissions
unchanged. Policy applies to shared local MCP including job search bridge.

## Evidence
Final all-target locked offline compile clean. 18/18 focused Nextest
tests pass, 310 not selected. Earlier document selection 5/5,
dashboard 6/6, inbox 6/6 overlap. One initial test compile failed
because runs::find takes a transaction; corrected to list lookup.
Unused test import removed. No full regression or native visual QA,
no live provider or external tool call. No push/merge; release HOLD.
