# Shared tools acceptance repairs

Dot independently tested af29ce4 and returned HOLD with two confirmed Medium
findings, ST-01 (invalid DOCX package manifest imported) and ST-02 (clipped
approval preview). Report: separate checkout tara-independent-af29ce4,
docs-only fc09129, docs/TARA-af29ce4-Independent-Acceptance.md. Positive
independent results include 152 Rust tests, real isolated browser lifecycle,
denial/stale definition, scheduler quarantine and quota, migration and restart.
Do not treat these as acceptance of the later intelligent-resume branch.

Repair base 3775b1a, branch fix/shared-tools-acceptance. No production
provider/infrastructure changes. ST-01 validates bounded required content
types and root relationships XML, the correct main Word document type,
relationship type, unique relationship IDs, and a single internal main
part mapping to the extracted document. Reject malformed or mismatched
metadata rather than salvage. Supported canonical transitional DOCX layout
only; noncanonical layouts and unsupported encoding can fail closed.
Synthetic valid fixture corrected to declare relationship content type.
Eight malformed package variants are covered by a regression.

ST-02 uses Rune character wrapping and a separate public-search summary
with fixed local transport, mode, exact query and public disclosure notice,
and a keyboard-accessible exact payload copy action. Raw pinned payload and
resume/context text use character wrap, not truncation. Backend payload
and approval digest unchanged.

Rebuilt isolated native binary and reran Dot's original qa-resume-af.py
and qa-approval-preview-af.py against disposable databases. Malformed
manifest rejected; compressed valid inputs, existing rejection controls,
agent scope and zero provider calls passed. Original 436-byte query
screenshots at 1280x900 and 390x900 visually show the full start/end query
and local transport before approval; both runs denied without receipts.
Evidence target/st-repair-docx.log, st-repair-preview.log and
target/st-repair-preview/approval-preview-*.png. Full Rust suite 156/156,
two live skipped, formatting and strict Clippy passed. This is
lead-engineer retest evidence; Muse and Dot must independently verify
the repaired SHA, including maximum-length Unicode/URLs and keyboard
interaction. Release HOLD until independent verification; no push/merge.
