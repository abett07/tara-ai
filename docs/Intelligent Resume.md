# Intelligent resume processing — 2026-12-12

Base 47ef037, branch feat/intelligent-resume. Owner requested original
PDF/DOCX retention, structured extraction via the existing authorized
ChatGPT subscription provider, editable profile sections and completeness.
No new app, standalone navigation, Ollama, provider account, API-key
fallback, database service or browser configuration.

## Original and extracted text

Library imports a valid document through the existing bounded local parser.
One atomic SQLite transaction stores an agent-owned extracted text entry
and the exact original bytes, filename and independent SHA-256 hashes in
library_original_documents. Per-document maximum 8 MiB, extracted text
64 KiB, original storage 32 MiB per agent and 128 MiB globally; existing
48-item Library cap remains. New resume references bind both original and
extracted text hashes when an original is retained. Existing text-only
references remain compatible; previously extracted copies cannot recover
an original retroactively. Reimport the original to create a new version.
The original is retrievable only for the owning agent, rechecked on export
and written as a new 0600 file on Unix without overwriting another file.
Removing the Library item removes its retained original, invalidates
selected resume availability and preserves historical draft IDs.

The SQLite workspace uses the existing local persistence boundary; original
bytes and text are not encrypted at rest. No secure erasure or automatic
deletion of historical review snapshots, profile versions, SQLite journals
or backups. Existing file protection and host access remain relevant.
Extraction remains local and resource-bounded, not an independently
certified sandbox for hostile documents. Scanned/encrypted PDFs and
unsupported DOCX layouts may require separate handling. Original file
upload to real ATS forms remains unimplemented.

## Approved extraction and profile review

Select a resume in Library, then Prepare AI resume extraction. The composer
receives /resume-extract RESUME_VERSION. Sending prepares a durable reason
run whose context contains only the exact extracted resume text and fixed
extraction instructions. It pins the selected version and current candidate
base revision, provider registration/model, and exact data in the existing
approval digest. No chat history, unrelated agent instructions, memory,
personal grants, original binary, other candidate facts, browser or MCP
tools are supplied. Only a live selected ChatGPT plan configuration is
accepted; the existing provider performs its normal authorization check.
No paid API fallback. The exact outgoing text and destination are visible
in Activity before approval; denial causes no provider dispatch. The
text snapshot persists in local Activity even on denial, and the completed
result also persists. Removing the Library original does not erase that
history. Claim revalidates current selected resume, profile base and
provider context; stale requests cancel. The existing claim/unknown outcome
rules apply; no automatic replay.

Extraction requests a strict eight-key JSON object, strings only:
name, contact, skills, experience, education, projects, certifications,
summary. Unknown, duplicate, missing or wrong-type keys, oversized values
and unsupported excerpts fail closed. Each nonempty value must be a
contiguous substring of whitespace-normalized resume text. This is a
conservative lexical evidence guard, not semantic verification or a
guarantee of correct categorization. Unsupported or unclear facts should
be empty. No inferred eligibility, executable actions or fabricated fields.
The existing already-locked serde version becomes an explicit direct
dependency for strict deserialization; provider files are unchanged.

Review extracted candidate facts opens the existing Library profile editor,
prefills nonempty suggestions and preserves existing values for blank
suggestions. The owner reviews/edits and explicitly saves a new immutable
candidate revision, with run/resume lineage in job_candidate_extractions.
The save transaction rechecks the exact completed approved run and current
resume/profile base. No change on failed review, forged result, wrong
agent, stale source or cancelled edit. User edits are user-authored, not
automatically verified by the model. The seven-element legacy profile
arrays are read with an empty appended Summary field, without rewriting
old revisions or shifting Skills or other established indices.

Completeness counts seven non-contact fields, rounded to a whole percentage.
Contact is optional and excluded; missing sections are named. The count is
a progress indicator, not a qualification score. The native editor uses
the existing contextual fields, not a new dashboard or mandatory onboarding
wall. Detailed structured employment/education rows and separate profile
tabs remain future refinements. Existing local title/skill matching remains
unchanged. No real resume or live account request performed in development.

## Verification and handoff

Offline Nextest: 155/155 passed, two owner-attended tests skipped. Strict
all-target Clippy, formatting and diff check passed. Tests use synthetic
PDF/DOCX and synthetic ChatGPT registration; approval and claim, grounded
model-output parsing, provenance, stale source cancellation, wrong agent,
denial, profile edit, legacy shape and restart are tested with an injected
completion rather than a provider request. Codex read-only advisory review
of the implementation before the final display/test refinements found no
actionable correctness issues; it did not independently run the full suite.
Evidence: target/resume-onboarding-targeted.log, resume-review-fixture.log,
resume-onboarding-final-tests.log, resume-onboarding-final-clippy.log,
resume-onboarding-review.log, resume-onboarding-native-final-build.log.
Native Inspector QA in scripts/qa-resume-onboarding.py.
No live extraction quality/latency or actual renewal/revocation tested.
Release HOLD until independent Dot acceptance. No push/merge.

Next: six-hour scoped search cache, remaining discovery adapters and
description/location-aware matching; secure per-agent live browser
isolation before real reviewed ATS detection, original resume upload and
submission. See [[JOB_BUDDY_PARITY]] and [[Shared Search and Browser]].

Final isolated native binary SHA-256:
a925b4078ace2519d95c8ea5141404badde01ea95bbe756dea7744275cfa2dc9.
Native 390x900 Inspector journey passed original PDF/DOCX import, exact
export/no-overwrite, profile edit and completeness, restart and original
removal invalidation. Separate synthetic completed extraction fixture
passed native fact review, preservation of prior values, explicit save
and extraction lineage. Final reviewed-profile screenshot inspected; no
actual model call, credentials or ATS action. Logs and screenshot under
target/resume-onboarding-native-final-test and
target/resume-onboarding-native-final.log.
