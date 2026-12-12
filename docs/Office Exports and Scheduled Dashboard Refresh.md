# Office exports, draft recalculation and scheduled dashboard refresh

Base ac6f6a2; branch feat/office-artifacts-auto-recalc. Batch 07
assignment packet committed f5e8692. Dot and Muse have ten independent
tasks each in isolated SSD worktrees. Owner dispatches contributors
directly; no contributor process launched in this turn.

## Native structured editing

Existing Spaces structured artifacts now have native add/remove/reorder
block controls, heading/paragraph/bullet conversion, add/remove slide
controls, and existing exact text/slide editing. Actions compare the
complete current draft with the rendered snapshot and reject pending
individual edits. IDs remain unique within the current document/deck;
last slide cannot be removed. Draft changes require explicit save.
Legacy text artifacts remain compatible. Rich inline spans, WYSIWYG,
embedded images, linked report sections and native visual acceptance
remain open. Batch 07 Muse has separate supporting contracts; these
lead changes do not overlap their assigned filenames.

## Office files and report-table export

Native exact-saved-snapshot export picker uses shared create-new,
2 MiB-limited binary writer, mode 0600 on Unix, never overwrites.
No new dependency or network. Fixed ZIP part paths, escaped XML,
bounded text, internal relationships only, no macros or external links.

DOCX contains editable title, headings, paragraphs and literal
bullet characters, preserved line breaks/tab and Unicode text,
basic paragraph styles. Table report DOCX contains the exact saved
local table revision, all headers/rows, cell borders, repeated header
and no-row-split instructions. This is a report generated from one
saved table, not a linked table block inside an existing document.
Complex page/table layout and Office rendering acceptance remain open.

PPTX contains editable title/body text boxes, blank slide layout,
master, theme and internal relationships, 16:9 slide geometry,
conservative basic text capacity check. Explicitly slides-only:
speaker notes remain available in ODP, not PPTX/PDF.
No complex slide graphics, embedded notes, or presentation renderer
verification. The deck title is suggested filename, not metadata.

XLSX contains a single worksheet, header row and all saved rows.
Ordinary cell/header text remains inline string including leading
formula-like characters, so it cannot become an executable formula.
Only already validated saved arithmetic ASTs export as formulas;
A1 data coordinates shift one row for Excel headers, numeric input
dependencies and cached results are typed numeric cells. Formula
values are revalidated against saved table before rendering. Excel
interoperability and calculation/formatting fidelity remain open.

## Opt-in automatic recalculation

Current table draft has explicit default-off automatic recalculation
switch. Only already reviewed exact definitions; no implicit formula
imports, external references or new formula approval. Valid grid
mutations recalculate in dependency order and report changed result
count; failure rejects mutation rather than partially applying.
Explicit save also recalculates matching reviewed definitions when
enabled, and storage still verifies consistent numeric values in
same revision. Manual mode retains stale-result rejection. Changing
definition text requires review and apply; removal disables auto.
Import, row removal and sorting require leaving auto mode and
reviewing fixed cell addresses; no Excel-like reference rewriting.
Recalculation opt-in is per draft, not a persistent global policy.
No asynchronous calculation, workbook-wide functions or remote data.

## Dashboard data and reviewed refresh

Native two-dimensional layout canvas now displays compact current
summaries (row count, numeric sum, tracker progress) in saved rectangles
when adequate dimensions, with stale-source label when revision changes.
Detailed table/bar/metric/tracker cards and controls remain below.
No full chart/card rendering in grid, drag/drop or visual acceptance.

Additive local_dashboard_refresh (67 component readiness catalog)
persists owner/chat, exact widget revision, source table ID and column
name, approved interval 60–86400 seconds and next due. Owner reviews
policy against exact currently pinned widget/table, enables explicitly
and may disable. Only local versions of same table/named column,
no network or inferred permission. Selected-agent minute poll while
app open, workspace pause fence, one due policy per tick, coalesces
missed refreshes; current source revision and config validated in
transaction. Manual card edit disables old policy, deletion removes it,
scheduled successful refresh renews policy to exact next widget
revision, stale/invalid owner or source disables policy. No installed
service or external scheduled refresh. Tests exercise exact local
refresh, scope, no duplicate tick and manual-edit disable.

## Unicode PDF blocker and discarded experiment

Existing standard-font Latin-1 PDF remains unchanged and working.
Investigated native Pango/Cairo shaped text via documented C APIs:
https://docs.gtk.org/PangoCairo/func.show_layout_line.html
https://docs.gtk.org/Pango/method.LayoutIter.get_line_extents.html
https://cairographics.org/manual/cairo-PDF-Surfaces.html
System has Pango/Cairo and multilingual fonts, but direct FFI rejected
by existing #![forbid(unsafe_code)] crate rule. Did not change rule.
Installed Python gi and cairo are missing gi._gi_cairo; actual PangoCairo
layout call fails with foreign Context binding. No package installation,
runtime dependency change or safety bypass. Unintegrated experiment
retained only in SSD evidence as unicode-pdf-unintegrated.rs, not app.
Full Unicode PDF remains open; requires reviewed safe Rust bindings
or separately approved renderer dependency and font/shaping coverage.
No font files copied or embedded. Report-table PDF remains open.

## Codex status and integration assignment

Inspected actual cumulative worktrees: native auth 34f1428, worker
f22fe5b, controlled benchmark 78ab8e0, ATS 991f33f, OAuth ad43187,
handoff b2cf7df. Handoff reports 332 Rust tests passing, two ignored,
17 Node tests passing on separate base; not verified on this branch.
See docs/assignments/Codex-Batch-07-Integration.md. Codex assigned
reconcile with ac6f6a2 plus named timezone recurrence, owner recovery,
native benchmark/connector UI and approved synthetic Computer.
No actual backend cherry-pick in this slice, no live OAuth/Chromium,
unattended service or Docker permission change. Existing Docker
authorization blocker and registered OAuth configuration/consent
requirements remain. Codex user dispatch requested via supplied prompt.

## Verification

SSD evidence /run/media/gypsy/frr/tara-build/evidence/office-artifacts.
Final all-target locked offline compilation clean, 16/16 focused Nextest
tests pass, 346 not selected (362 discovered). Four actual synthetic
Office files generated; ZIP CRC, XML parse, content-type part and
internal relationship targets verified; XLSX header-shifted formula
and literal string fixture checked. Office suite opening/rendering not
tested (no installed office suite). Tests logs final-check.log,
final-tests.log, office-package-validation.log. Unicode experiment
failed compile and runtime dependency probe as documented; removed
before final checks, no Cargo.toml or lock changes from base.
New build artifacts and TMPDIR use SSD target-integration and evidence,
system drive ~4.5 GiB free, secondary ~405 GiB free. Full regression,
native settled visual QA, independent review and external acceptance
not performed. Release HOLD; no push or merge.
