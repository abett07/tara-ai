# Reviewed skill selection, cell ranges and local dashboards

Base 84b48b4; feat/skill-promotion-grid. User takes direct control of
Codex's backend assignments; lead did not launch or change Codex's
browser-auth worktree during this slice. Browser transport unchanged.
Requirements advanced: SR-007, SR-070, SR-071, SR-136, SR-139–141,
SR-143–144. No full parity claim.

## Batch 04
All ten Dot modules and all ten Muse modules were present staged in
their isolated worktrees. Preserved their code in local commits
304863f / c81a958, integrated as 5408e1c / 5c0a67b. Standalone
assignment summary logs show 25 Dot and 21 Muse passing tests (do not
double-count individual rerun logs). This slice wires Dot's
skill_promotion_check, and Muse's grid_cell_reference, grid_selection,
grid_range_summary, grid_paste_preview, dashboard_widget_meta and
tracker_completion. Other thirteen retained modules not yet wired;
they are not complete user-facing features. No changes to contributor
files, provider/auth source, browser worker or dependencies.

## Preferred skill revision
Existing user-authored/evaluated skill records remain inert references.
In Goals, review the latest exact evidence record and user-adjustable
minimum paired case count, mean improvement and maximum losses.
Suggested defaults (3 pairs, 5 score points, 1 loss) are adjustable
product defaults, not statistical or scientific thresholds.
Dot's helper validates counts and finite score summaries. Explicit
selection records a preferred version with evidence ID, threshold
policy and previous selection event in additive skill_selection_events.
Revalidate exact source procedure, latest evidence contents/ID and
previous selection inside the same revision-checked transaction.
Reject wrong agent, stale evidence, insufficient evidence and duplicate
current promotion. User can restore a previously promoted revision
using historical evidence, or deactivate preference; prior events and
procedure revisions retained. At most 1000 events per agent.
Preference is a local registry label, not automatic context injection,
execution, permissions, or independent certification. Reuse still
copies inert text to an empty chat draft. Historical unpromoted skills
remain available as references. No controlled paired inference
or automatic benchmark orchestration; Codex owns benchmark helpers.

## Cell range tools
In existing Spaces table editor, select A1–P200 data-cell references,
excluding headers. Normalize rectangular endpoints; display count,
missing, numeric and text counts, sum/mean/min/max. Muse TSV helper
bounds shape and rejects formula-like paste fields; text-only cells
remain non-executable. Explicit preview includes exact values and
destination range; snapshot must equal the current full table draft
at apply, then full table limits revalidated. Apply modifies draft
only; existing revision-checked save persists. Pending range preview
must be applied/discarded before saving. Existing row-list editor
shows cell addresses; not yet a full spreadsheet grid, formula engine,
XLSX, drag selection or direct OS clipboard integration.

## Dashboard cards
Existing Spaces lists up to 24 agent-owned local cards. Configure
title, Table/Metric/Bar/Tracker type, S/M/L display size (preview row
limit), and explicit source column. Source is a saved agent-owned
table and exact revision. Metadata validated by Muse helper, stale
source/card rejected transactionally. Table card previews selected
column; metric uses finite numeric summary with blank/text separated;
bar displays signed value labels and magnitude; tracker uses explicit
Todo/In progress/Done/Blocked values, rejects other states. No inferred
completion. Source revision change hides data until owner edits and
explicitly refreshes card against current source. Removal leaves
underlying table unchanged. No layout editor, drag/resize grid,
external data, scheduled refresh, automatic inference, or widget
history archive. Local source changes are not automatically refreshed.

## Verification
All-target offline check passed without warnings, formatting/diff
checks passed. Focused Nextest 22/22, 240 not selected, evidence
target/skill-grid-dashboard-tests.log. Includes exact skill evidence,
threshold and stale selection rejection, restoration/deactivation and
restart, stale range paste rejection, widget/source revision and owner
validation, tracker summary and existing reviewed AI plan/extraction.
Last minor UI fixes route dashboard editor to Spaces and prevent save
with unresolved range preview; all-target compile and formatting
rechecked, focused suite not repeated after these two UI-only changes.
No full regression, native settled runtime/visual QA, live inference,
real-site browser access or independent release approval. No push/merge.
Release HOLD.
