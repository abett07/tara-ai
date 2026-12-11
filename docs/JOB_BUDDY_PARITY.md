# Job Buddy capability pack — full parity target

The user's Project 2 technical reference (Job Buddy, video YbUJpaOlUbk, sections 2.1–2.9) defines the parity scope. Keep one native Rust/Rune Stillroom app. Jobs is a built-in workspace and typed agent capability shared with authorized specialist bots, not a second app. Preserve the described features; replace the reference stack only where equivalent native services make sense. No provider accounts, payments, or actual submissions are authorized by this development task.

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
| JB27 | Billing & Credits screen | Plan, usage, billing history | Open |
| JB28 | Stripe checkout, portal, webhook sync | Test mode, signed events, idempotency, plan changes, cancellations | Open |
| JB29 | Payment methods | Cards, Apple Pay, Link, Amazon Pay, UPI where available | Open |
| JB30 | Configurable AI model and provider | Model ID config, fallback, failure UX | Open |
| JB31 | Durable hosted worker | Authenticated event endpoint, retries, queue, per-user isolation | Open |
| JB32 | Native dashboard/hosted landing | Jobs, Resume, Profile, Applications, Saved, Billing; landing if hosted | Open |
| JB33 | Data rights | Delete resume/profile/history, revoke connector access, retention | Open |
| JB34 | QA and monitoring | Native interaction tests, adapter fixtures, live smoke, quota tests, telemetry | Core tests only |

Hosted billing remains an optional deployment feature, not a paywall for the owner's personal local app. Do not invent results, mark an unconfirmed application submitted, fabricate credentials or infer answers to sensitive eligibility questions. Review any proposed answer, permit user takeover, honor site rules, and stop on an ambiguous submission outcome.

## Implementation boundaries
1. Native Jobs workspace with shared navigation and theme.
2. Typed job service: candidate, resume, search, cache, saved jobs, matching, application state.
3. Isolated browser adapter and durable worker: collect fields, persist, pause, resume only on approved payload, submit, capture evidence.
4. Hosted account, quota and billing modules as optional shared services.
5. Agent coordinator may request job actions through the same command contract; no implicit privileges or bypass of approval.
6. Test every action and state, including denied/stale approval, missing fields, duplicate submissions, timeouts, crash/restart, cross-user isolation and malformed receipts. No claim of parity until the integration tests pass.
