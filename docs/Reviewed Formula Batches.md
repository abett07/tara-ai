# Reviewed formula batches and Batch 06 integration

Base 73f63c6. Local text artifacts, ordered dashboard cards, deadline
inbox and MCP policy integrated at c155696. Batch 06 received in full:
Dot own 4fea224, integrated 2a2a537; Muse own 83fecaa, integrated
090f364. Ten staged modules each; individual evidence logs report
20 Dot and 21 Muse passing test cases (not full application tests).
All files retained, two Muse formula modules registered and connected
in this slice. Other eighteen are retained, not completed app features.

## Formula workflow

Spaces > existing local table > Reviewed formula batch. Owner supplies
a bounded JSON array of exact destination cell and expression objects,
1–200 formulas, total input at most 64 KiB. Each expression <=2048
ASCII bytes, at most 128 tokens and tree depth 16, finite decimal/scientific
literals, unary +/- and binary + - * /, parentheses and local A1–P200
data-cell references (headers excluded). No leading equals sign,
functions, arbitrary executable syntax, external or cross-sheet links.
All references and destinations must exist in the current table.

Use Muse expression parser and dependency graph; deduplicate repeated
references, reject duplicate targets/self references/cycles before
calculation. Evaluate in deterministic topological order using existing
finite arithmetic helper. Blank or nonnumeric input, nonfinite values,
division by zero and overflow reject whole preview; no partial changes.
Preview shows destination, original expression and exact computed
numeric text. Apply only if current table and entered formula text
still match the preview; apply affects draft only. Normal reviewed
revision-checked table save persists. Pending formula preview must
be applied/discarded before save. Formula definitions are not persisted
in the table; outputs are static numeric text. User can re-preview
after editing inputs. No automatic formula recalculation, XLSX,
named ranges, cross-table dependency or formula export.

## Evidence and limitations

All-target locked offline compilation clean; final combined focused
Nextest 28/28 pass, 307 other tests not selected (335 discovered).
Logs target/formula-batch-check.log and target/formula-controls-tests.log.
Includes dependency order, stale input/table, missing input, cycle,
duplicate, unsupported syntax, nonfinite/overflow, division by zero,
and local-control regression checks. Initial UI string quoting error
fixed; final check/fmt/diff pass. No full suite, native settled visual
acceptance, live provider, external connector call, PDF/slide renderer
or independent release review. No push/merge.

Next: structured block/slide editing, actual native export, durable
formula definitions and reviewed recalculation, 2D widget layout,
scheduled refresh/briefings, broader local notification handling,
external connector authentication/revocation and Codex integration.
