# Native table artifacts — MUSE-01 integration

Muse authored only src/artifact_table.rs in feat/muse-table-artifact,
committed by the lead using the local development identity at e722ce5,
integrated as a5b7b51. Native Spaces now lists agent-owned tables and offers
explicit create/edit, bounded JSON validation and row preview (first 12 rows),
revision-checked save and no-overwrite CSV export. Up to 32 tables per agent,
16 columns, 200 rows, 1024 UTF-8 bytes per cell/header and 64 KiB text.
Persisted in additive local_table_artifacts table, existing SQLite revision
transactions. No external provider call, model dispatch or executable
formulas; formula-like text is guarded on CSV export, including negative
numbers. Lead broadened leading whitespace detection to Unicode whitespace.
Stored values remain unchanged. This is a text-cell artifact editor, not a
spreadsheet workbook or full cell-grid editing, formula engine, secure
erasure or analytics system. Revisions prevent stale writes, not a
historical version archive. Native runtime/visual QA deferred. All-target
offline compile and 11 focused tests passed; broad regression not run.
SR-136, SR-139, SR-143 remain partial. No provider/infrastructure changes.
