# Job Buddy capability pack — full parity target

The user's Project 2 technical reference (Job Buddy, video YbUJpaOlUbk, sections 2.1–2.9) defines the parity scope. Keep one native Rust/Rune T.A.R.A app. Job Buddy is a shared capability service available through the existing companion and authorized specialist agents. It is not a separate application, Jobs workspace, dashboard, navigation tab, or dedicated agent that the user must switch to. Preserve the described features; replace the reference stack only where equivalent native services make sense. No provider accounts, payments, or actual submissions are authorized by this development task.

| ID | Capability | Acceptance gate | Initial status |
|---|---|---|---|
| JB01 | Email and Google OAuth onboarding, protected account | Sign in/out, expired sessions, tenant isolation | Open |
| JB02 | Mandatory PDF/DOCX resume onboarding | Valid file imports, invalid/oversize errors, reviewed resume gate | Open |
| JB03 | Private resume storage | Versioned resume, authorized retrieval/deletion, expiring links in hosted mode | Open |
| JB04 | AI resume extraction | Structured editable facts, parsing status/errors, no invented facts | Open |
| JB05 | Tabbed candidate profile | Personal data, skills, experience, education, projects, certifications | Open |
| JB06 | Profile completeness | Explain missing information, recalculate after editing | Open |
| JB07 | Live job discovery | Source URL, timestamp, title, employer, location; real search results | Open |
| JB08 | Greenhouse, Lever, Workable, Wellfound | Platform-specific adapters and authorized fixture tests | Open |
| JB09 | Brave Search or equivalent | Configurable search backend, rate limits and errors | Open |
| JB10 | Six-hour query cache | Expiry, scope, deduplication, explicit refresh | Open |
| JB11 | Job match percentage | Grounded, explainable fit, filters and list details | Open |
| JB12 | Save/unsave and Saved Jobs | Persistent per-user saves and removal | Open |
| JB13 | Manual vs AI Agent application | Manual verified link; AI preparation through typed workflow | Core state only |
| JB14 | Durable two-phase workflow | Detect -> resolve missing -> review -> submit; restart-safe | Core state only; durability open |
| JB15 | ATS field detection | Text/select/checkbox/file, options, required flags, validation | Open |
| JB16 | Missing Data dialog | Editable field list and confirmed profile facts | Core state only |
| JB17 | AI Autofill | Grounded suggestions, explicitly confirmed before submission | Core state only |
| JB18 | Resume attachment & custom answers | Correct file and exact approved values | Core review contract only |
| JB19 | Human review/approval | Bind approval to employer, destination, resume version, exact answer snapshot | Core state only |
| JB20 | Browser sessions, live preview, replays | Isolated session, authorized replay, cleanup, takeover on login/CAPTCHA | Open |
| JB21 | Asynchronous ATS submission | Approved payload only, permitted sites, confirmed receipt | Open |
| JB22 | Application Status tracker | queued/detecting/missing_profile_info/in_progress/submitted/failed plus review, cancelled, unknown | Core state only |
| JB23 | Confirmation evidence and email | Receipt or authoritative confirmation, optional consented email matching | Core receipt gate only |
| JB24 | Retry and recovery | Known failure retry, no blind retry of uncertain submission | Core state only |
| JB25 | Free/Pro/Unlimited | Free 5 applies/day and 10 results, Pro 25/day, unlimited plan | Open |
| JB26 | Daily credit accounting | Atomic quota reservation, concurrency and idempotency tests | Open |
| JB27 | Billing & Credits functionality | Plan, usage, billing history through shared account settings in optional hosted mode | Open |
| JB28 | Stripe checkout, portal, webhook sync | Test mode, signed events, idempotency, plan changes, cancellations | Open |
| JB29 | Payment methods | Cards, Apple Pay, Link, Amazon Pay, UPI where available | Open |
| JB30 | Configurable AI model and provider | Model ID config, fallback, failure UX | Open |
| JB31 | Durable hosted worker | Authenticated event endpoint, retries, queue, per-user isolation | Open |
| JB32 | Reference dashboard capabilities | Discover and retrieve jobs, resume/profile, applications, saved items and hosted billing through existing chat, contextual cards, Spaces, activity, approvals and shared settings; no dedicated Jobs dashboard | Open |
| JB33 | Data rights | Delete resume/profile/history, revoke connector access, retention | Open |
| JB34 | QA and monitoring | Native interaction tests, adapter fixtures, live smoke, quota tests, telemetry | Core tests only |

Hosted billing remains an optional deployment feature, not a paywall for the owner's personal local app. Do not invent results, mark an unconfirmed application submitted, fabricate credentials or infer answers to sensitive eligibility questions. Review any proposed answer, permit user takeover, honor site rules, and stop on an ambiguous submission outcome.

## Implementation boundaries
1. Existing native chat and composer are the primary entry point. Reuse existing attachments, conversational cards, activity, approvals, bot computer and Spaces/artifacts for job actions, evidence and results. Candidate editing and missing-field review appear contextually in the existing conversation. Do not create a separate Jobs UI.
2. Typed job service: candidate, resume, search, cache, saved jobs, matching, application state.
3. Isolated browser adapter and durable worker: collect fields, persist, pause, resume only on approved payload, submit, capture evidence.
4. Hosted account, quota and billing modules as optional shared services.
5. Agent coordinator may request job actions through the same command contract; no implicit privileges or bypass of approval.
6. Test every action and state, including denied/stale approval, missing fields, duplicate submissions, timeouts, crash/restart, cross-user isolation and malformed receipts. No claim of parity until the integration tests pass.

## UX integration decision — user clarification
- User asks the existing companion in natural language to find matching jobs, assess fit, prepare applications, manage missing information, and track progress.
- Shared candidate profile and authorized resume files are referenced by the job service, not copied into a separate app or agent memory by default.
- Search results, saved opportunities, structured candidate review, status and evidence are contextual native cards in the existing conversation; reports may be saved in Spaces. Sensitive answers and final submission are reviewed through the existing approvals mechanism; the existing computer viewer is reused for ATS browser sessions.
- The same job command contract is available to authorized specialists and the coordinator; no mandatory specialist switch. Job-specific service code and durable data are appropriate, but no job-specific navigation or independent product shell.
- Keep all 34 acceptance IDs and reference capabilities. UI parity means equivalent functionality through the existing T.A.R.A interaction model, not copying Job Buddy's screen organization. Auth, provider, scheduling, billing and permissions are shared platform concerns.
- Current implementation remains the in-memory guarded application lifecycle. Next implement durable candidate/application data and shared command/event interfaces, then connect those actions to chat, approvals and computer services; no standalone Jobs page.

## Public-source slice evidence

JB07–JB08: partial public Greenhouse/Lever (including EU endpoint) board retrieval and source provenance via reviewed native operations. JB12: partial explicit save and persistent agent-owned records; no unsave yet. No live search aggregation, match score, resume/profile or application lifecycle storage/ATS execution claim. See [[Public Source Records]] for exact scope and tests. Existing acceptance gates remain open.

## Local preparation slice evidence

JB03, JB05–JB06, JB13–JB14 and JB22: partial local implementation with private versioned candidate facts, agent-scoped text-resume references, completeness count, exact saved source snapshot, persistent queued/cancelled drafts and restart/cancellation. Not PDF/DOCX onboarding, AI extraction, complete profile tabs, detected fields, approved answers, external ATS execution, full lifecycle, or profile/history deletion. See [[Job Preparation]]. Original gates unchanged.

JB14/JB16/JB19/JB22 gain partial evidence for durable manual text field missing-information review and explicit answer confirmation, restart and stale-input checks. This is not ATS detection, model autofill or submission authorization; original acceptance gates unchanged. See [[Job Field Review]].

## Shared search and resume preparation

JB02/03/04, JB07–09, JB11, JB15/20/34 gain partial evidence: bounded local PDF/DOCX text import (not original file storage/AI extraction), reviewed SearXNG discovery and separate board handoff, title-only skill overlap and real isolated synthetic Playwright field detection/validation. No real ATS submission, upload, eligibility inference or full match score. See [[Shared Search and Browser]].

## Intelligent resume milestone

JB02–JB06 gain evidence for original PDF/DOCX retention/export/removal, explicit reviewed structured ChatGPT extraction, eight editable fields, provenance and completeness with named missing sections. Live model extraction remains untested, the original is not yet attached to ATS submissions, storage is not encrypted and history deletion remains open. No mandatory standalone dashboard/onboarding wall or full requirement closure. See [[Intelligent Resume]].

JB10 gains partial evidence: durable same-agent exact reviewed job-search cache, six-hour expiry and explicit live refresh. Workable/Wellfound board adapters, broader matching and full data-rights remain open. See [[Smart Job Discovery]].

JB12/JB11 gain partial local unsave/restore and location/title-skill filter implementation evidence. Historical observations and drafts are retained, not erased. Native acceptance/full matching open. See [[Saved Job Controls]].

JB07–08: Codex public Ashby adapter f6a4943 integrated; explicit /jobs ashby BOARD uses existing reviewed fetch and save path. Synthetic responses only; search bridge query unchanged, no Wellfound direct adapter or live ATS action. See [[Ashby Public Adapter]].

JB11: local title and bounded supplied plain-text description overlap on latest saved observation, missing description remains unknown. Existing location filter and save visibility retained. Not full fit score or eligibility; no ATS automation. See [[Workflow Integration]].

JB17 gains partial deterministic local profile suggestions for exact supported manual field labels, explicit copy of pinned facts, separate confirmation and local review. Not AI autofill or ATS interaction. See [[Domain Workflows and Native Grid]].

JB16–20/JB22 gain native durable synthetic ATS manifest review from exact approved detection and original-byte proof, one-use local validation receipt (external_submission=false). No actual browser fill/upload or employer submission. See [[Computer Job and Intelligence Integration]].

JB14/JB22/JB24 gain partial local reset and preparation-status evidence; no external retry or submission. See [[Local Job Recovery]].

JB03/JB33 gain partial reviewed local logical deletion with reference fences; physical erasure, provider retention and referenced history remain open. See [[Reviewed Job Data Rights]].

JB14/JB18–24/JB33 gain partial exact linked synthetic exercise and recovery evidence. Legacy unlinked transfers remain conservatively blocked; real employer lifecycle unchanged. See [[Linked ATS Fixture Exercises]].
