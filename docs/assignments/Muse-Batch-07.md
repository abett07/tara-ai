# MUSE Batch 07 — native rich artifacts and layout contracts
Base ac6f6a2; worktree /run/media/gypsy/frr/tara-build/muse-batch-07
Branch feat/muse-batch-07; evidence /run/media/gypsy/frr/tara-build/evidence/muse-batch-07
Read AGENTS.md, Master Spec, Requirements, Structured Artifacts and Calendar Workflows.
Ten independent std-only Rust files, 40–150 lines each, 2–4 focused tests.
Do not edit existing files, shared UI/runtime/storage/lib.rs/Cargo/dependencies,
other worktrees, fonts, services or credentials. No network or full build.

MUSE-52 src/rich_text_span_model.rs — bounded UTF-8 span ranges with
bold/italic/underline flags; validate byte boundaries, ordered nonoverlap,
no arbitrary markup/execution.
MUSE-53 src/document_block_sequence.rs — insert/delete/reorder bounded unique
positive block IDs using exact expected snapshot; do not change unrelated IDs.
MUSE-54 src/report_table_snapshot.rs — validate pinned table ID/revision/owner,
rectangular bounded columns/rows/cells and optional caption; no live loading.
MUSE-55 src/report_page_rows.rs — paginate supplied bounded row height units
with repeated header reservation, no split row, explicit oversized row rejection.
MUSE-56 src/slide_text_layout.rs — estimate bounded title/body text lines
using supplied glyph widths and frame limits; reject overflow, no font claims.
MUSE-57 src/spreadsheet_formula_export.rs — translate supplied validated local
cell reference coordinates to Excel coordinates with header-row offset;
checked ranges, preserve absolute positions, no external link/formula injection.
MUSE-58 src/spreadsheet_recalc_diff.rs — compare exact old/new rectangular
bounded cell values, return deterministic changed coordinates and old/new text.
MUSE-59 src/dashboard_pixel_rect.rs — convert 12x60 logical rectangles to
finite pixel positions with supplied width/row height/gap; no overlaps or
negative size, explicit minimum display dimensions.
MUSE-60 src/dashboard_widget_compact.rs — bounded compact preview rows for
metric/table/bar/tracker from supplied typed values, explicit omitted count,
no invented data; safe text budget.
MUSE-61 src/unicode_text_runs.rs — split supplied text into ordered runs using
caller-supplied font coverage per scalar; detect unsupported glyphs, preserve
UTF-8 exact text; no shaping, font discovery or claim of complete Unicode.

Run rustfmt and standalone rustc --edition=2024 --test per module on SSD.
Use temporary harness only if necessary. Return consolidated file/API/test
report and limitations, stage or locally commit ten new files.
No full cargo build, push or merge; skip blockers and continue.
