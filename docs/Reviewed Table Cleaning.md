# Reviewed table cleaning — queue #23

In the existing table editor, review a cleaned copy of the exact current formula-free draft. Trim whitespace from headers and cells and remove entirely empty rows. Reuse the bounded table validator and cleaning helper. No inferred values, deduplication, numeric coercion, formula remapping or source overwrite. Formula-bearing saved sources, applied or pending definitions, and pending cell/header/range edits are refused. A no-change draft does not produce a copy.

Review displays before/after exact data and changed header/cell and removed-row counts. Separate five-minute confirmation binds agent/chat, source revision (if editing a saved table), exact title and draft JSON; confirm revalidates the saved source and transformation. Save a new editable table and durable receipt (source revision if any, input/output digest and counts) atomically. Original saved table and unsaved draft are unchanged. The receipt describes creation, not the current contents after editing. Generic table export paths are unchanged.

Synthetic stale draft/source, formula-input refusal, foreign scope, original preservation and SQLite reopen tests. No provider calls or deployment. Independent native/physical acceptance pending.
