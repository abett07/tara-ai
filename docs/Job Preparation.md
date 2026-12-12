# Local Job Buddy preparation — 2026-12-12

Base 21e86f4 (feat/source-records). The source-record implementation, native retrieval evidence and Codex review were already committed when the conversation resumed. Work on feat/job-preparation preserves that branch and all prior independent HOLD evidence.

## Scope and user journey

Library > Files now contains a contextual candidate/application card, not a separate Jobs workspace. Edit seven user-authored fields (name, contact, skills, experience, education, projects, certifications), save a local profile revision, explicitly select an imported text file with **Use as text resume**, then choose **Prepare application draft** on a saved public listing. Each draft starts queued locally; a separate confirmation cancels it. No automatic browser action, ATS detection, autofill, provider access, or external submission. The board token is displayed as an unverified identifier, not a confirmed employer.

The private candidate profile is workspace-owner data, available only to the user through local UI; there is no provider-context or agent-tool integration. Name required; each field is at most 2048 UTF-8 bytes, no control characters. Edits create immutable revisions (200 maximum); identical saves reuse the current revision; stale revisions fail. The current resume reference is scoped to the active agent and exact local Library text entry, hashed with SHA-256. Selection is explicit. No resume bytes copied into the new tables; removal or modification of the underlying file invalidates the reference for new preparation. Older profile revisions, resume metadata and pinned draft IDs are retained locally; history deletion and retention controls remain open. Existing local DB filesystem protection applies; this is not encrypted vault storage or hosted tenant isolation.

Preparation atomically revalidates the exact current source snapshot, candidate revision, resume version, file availability, and agent ownership. The draft pins the source observation, destination, title, profile version and resume version. Reuses the existing jobs::Application queued/cancel transitions; stored lifecycle is deliberately limited to those two states. One draft per agent/record, including cancelled drafts; 100 drafts per agent. Editing candidate or resume does not rewrite older drafts. Cancellation revalidates the exact persisted draft. No model-selected preparation or approval grants. Existing data and provider behavior unchanged.

Additive v11 component tables: job_candidate_versions, job_resume_versions, job_application_drafts. No additional dependencies. Store writes use the revision-checked immediate transaction boundary. The component fast path includes all three tables. Tests exercise upgrade from an existing v11 schema.

## Verification

- 145/145 offline Nextest library tests passed, two owner-attended tests skipped; all-target locked offline check, strict Clippy (-D warnings), formatting and diff checks passed.
- New tests cover version idempotence/stale rejection, imported resume ownership/hash/availability, wrong agent and stale listing, duplicate prevention, pinned versions, restart, cancellation replay, no extra agent runs and v11 upgrade preserving existing observations.
- Isolated exported starter compiled as tara-job-preparation-qa (shared dependency cache, distinct binary); original application binary and owner database untouched. SHA-256 f1804958199a137d87383e955727663133ab589d544e0eaab673efbac3f60414.
- scripts/qa-job-preparation.py exercised a separate copy of the earlier synthetic QA database: actual native profile edit and save, resume selection, draft creation, process restart and explicit cancellation. No new agent runs or credentials, SQLite integrity and foreign-key checks passed. Native capture at 390x900, settled screenshot review passed; initial capture was during animation and not accepted as settled visual evidence.
- Codex CLI 0.177.1, gpt-6.1-sol medium, official read-only review of uncommitted implementation found no actionable correctness issues; it did not run builds/tests. No independent Dot verdict claimed.
- Staged paths reviewed: only source, documentation and QA scripts; no runtime data, databases, captures or credential files. Existing Gitleaks executable could not be located; no fresh automated secret-scan verdict claimed.
- Ignored evidence: target/job-targeted.log, job-tests.log, job-check.log, job-clippy.log, job-native-build.log, job-native-settled.log, job-preparation-native-settled/{prepared.png,cancelled.png}, job-review.log. Only synthetic data used.

## Next gate

Continue durable manual field/missing-data review, approved answer snapshots, resume PDF/DOCX import/extraction and local data rights before adding real ATS interaction. Match scoring, refresh/cache, saved-record removal, Scout adapters, adaptive planning, widgets/documents, browser isolation, multi-agent evaluation and voice remain open. No automatic application, account authorization, external spend, push or merge. Release HOLD for independent acceptance of the exact repaired integration and outstanding runtime checks.

Follow-up: [[Job Field Review]] adds durable local manual fields and confirmation while preserving queued/cancelled status and all external execution gates.
