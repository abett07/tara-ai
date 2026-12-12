# Durable local application field review — 2026-12-12

Base 5719a1f. Branch feat/job-field-review. Owner-supplied Job Buddy chapter
specifications confirm the missing-information / confirmation workflow.
This is local manual preparation only; real ATS detection, AI extraction,
autofill and submission remain unimplemented.

## Contract

Library > Files > existing application draft > Review application fields.
Add up to 32 manual text fields (required or optional); label up to 128
UTF-8 bytes, answer up to 2048 bytes, no control characters. Case-insensitive
duplicate labels rejected. Save an answer as unconfirmed; confirm explicitly.
A missing required answer, unconfirmed entered optional answer, or empty field
set prevents recording a review. Adding/removing fields or editing answers
invalidates the prior local review. Missing count and review readiness are
derived from the stored fields. No arbitrary answers, model calls, or browser
activity. The existing application draft remains queued locally or cancelled;
a local review is not a submission approval and cannot dispatch anything.

The additive v11 job_field_reviews table stores revision, bounded field JSON
and reviewed flag. Exact draft snapshots and the existing immediate
revision-checked Store write reject stale edits and cross-agent access.
Review rechecks pinned source observation, current candidate revision, current
agent resume version and file hash availability. Changed inputs make a prior
review outdated; repinning/reopening an existing draft remains future work.
Malformed field data fails closed rather than becoming an empty form. Current
manual-field records are local user-entered data; no model/provider access.
No additional dependencies.

## Verification

146/146 offline Nextest tests, two owner-attended live tests skipped.
Strict all-target Clippy, formatting and diff checks passed. Regression
coverage includes empty/duplicate/oversized fields, required and optional
answers, explicit confirmation, stale snapshots, owner scope, invalidation,
restart, stale candidate/source/resume availability checks, cancelled state
and populated additive migration.

An isolated exported native binary (SHA-256
39bd53731710636944fa32543765ddb5d81bea06c2ac213c163d6f0045c2671f)
completed the synthetic Rune Inspector journey: candidate, resume, draft,
manual required field, missing state, answer save, confirmation, local review,
restart, cancellation, integrity and foreign-key checks. Settled 390x900
field-review screenshot inspected. No new agent runs or credentials. Test-only
assertions expanded after this binary was built; production source unchanged.

Evidence: target/job-fields-final-tests.log, job-fields-final-clippy.log,
job-fields-native-build.log, job-fields-native-test.log,
job-fields-native-test/field-review.png. Native script
scripts/qa-job-preparation.py --field-review. No new Codex or independent Dot
review or automated secret scan performed for this slice. No owner workspace
opened. Release HOLD.

## Next

PDF/DOCX extraction, structured reviewed facts, actual field types and ATS
detection, pinned-input refresh workflow, explicit final submission approval
and isolated browser runtime. See [[Six Product References]] and
[[Local Infrastructure]]. Local Docker setup prepared separately, but
administrator installation approval and container runtime verification
remain outstanding.
