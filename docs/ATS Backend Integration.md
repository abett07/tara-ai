# Synthetic ATS backend integration

Uses existing job drafts, saved source observations, candidate versions, resume
versions, original document bytes and separately approved fixture MCP results.
New Store methods prepare/propose/approve/validate an exact immutable manifest.
Only the bundled three-field synthetic form is recognized; parser is bounded,
rejects unknown fields and requires a completed exact approved fixture tool run.
Name maps to the exact candidate fact. Experience accepts only an explicitly
stored exact option value, with no inference of years or eligibility. The
checkbox requires explicit owner confirmation. Every supplied value is confirmed.

Manifest binds draft and field revision, candidate/resume versions, source
observation/run, exact destination, detection result digest, original resume
SHA-256 and byte length. Extracted text cannot substitute for original bytes.
Each boundary rechecks current ownership and pinned inputs. Approval is separate
from proposal; local validation consumes it once, with workspace pause fencing.
Receipts persist the action and manifest binding, explicitly fixture-only with
external_submission=false. They prove local validation, NOT website submission.
No resume upload, external file transfer or real application submit is exposed.

Focused Store acceptance test passed: actual saved synthetic source, imported
bundled PDF original, candidate/version pinning, wrong-owner/fabricated-value and
changed-destination rejection, separate review, single use, restart receipt and
original-byte tamper rejection. The initial test exposed the Store's required
revision-load step on reopen; test now uses the normal State initialization.
Evidence: secondary SSD evidence/integration-20261212/ats-tests.log.
No real Chromium run or real submission receipt is claimed; Docker blocker holds.

Dot Batch 06 contracts were inspected read-only: field descriptors, review
snapshot, receipt classification. No Dot files/worktree were modified. New
ats_backend.rs owns durable synthetic backend; lib/storage require lead review.
The fixed form excludes a file field; original-byte proof is local validation,
not proof of transfer. Broader ATS adapters and real submission acceptance remain
unimplemented, deliberately behind a future verified execution boundary.

## Wellfound assessment (2026-12-12)
Official terms restrict scraping/copying and automated load. Official robots
rules disallow search, authentication, documents, application and profile paths.
Public visibility alone does not authorize automation. No official public job
API was established by this assessment. Retain ordinary owner browsing or
owner-supplied permitted links/text, or obtain a documented partner access grant
before adding a Wellfound adapter. No restricted page, login or CAPTCHA was used.
Sources: https://wellfound.com/terms and https://wellfound.com/robots.txt.
