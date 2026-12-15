# T.A.R.A. external research A — Job Buddy, Scout, Groovy, Orbit

**Date:** 2026-12-11 (web evidence checked Dec 2026; each claim dated inline)
**Scope:** read-only audit. No production code, installs, credentials, pushes or merges.
**Local sources read on laptop** (`~/Documents/Projects/tara-authorized-tools/`, HEAD `f6e7734`, worktree `tara-analysis-worktrees/research-a` branch `analysis/research-a`): `docs/JOB_BUDDY_PARITY.md`, `docs/AGENT_PLATFORM.md`, `docs/Parallel Development Handoff.md`, `docs/Master Spec.md` (grep), `docs/Napkin.md`, `docs/Authorized Tools and Scheduling.md`, `docs/Progress.md` (grep), `PRODUCT_RECONSTRUCTION.md`, `Cargo.toml`, `src/workflows.rs`, `src/jobs.rs` (API surface), `src/schedule.rs`/`runs.rs`/`tools.rs`/`plans.rs` (API surface).

## 0. Identity verdict up front — read this first

| Name | What it is in T.A.R.A. docs | External identity confidence |
|---|---|---|
| **Job Buddy** | Fully specified: user's "Project 2 technical reference (video `YbUJpaOlUbk`, sections 2.1–2.9)", 34 acceptance IDs JB01–JB34 in `JOB_BUDDY_PARITY.md`. A job-discovery + AI-application capability pack, explicitly **not** a separate app/dashboard/bot. | **High for capability scope, low for a single canonical external product.** The parity doc itself is the spec; web search (2026-12-11) finds many unrelated "JobBuddy" products (a local Flask job-search assistant, a CV/cover-letter SaaS, tutorial builds). One Instagram tutorial post (2026-07-04) matches the parity feature set almost exactly — Greenhouse/Lever/Workable/Wellfound, resume parsing, manual-vs-AI apply, queued/in-progress tracking — consistent with a tutorial/reference build rather than a maintained commercial product. **Treat JB01–JB34 as authoritative; do not chase an upstream product.** |
| **Scout** | One line in `AGENT_PLATFORM.md`: "source-grounded research, deduplication, lead review and draft outreach." Starter in `src/workflows.rs`: "Lead qualification and outreach draft; no discovery or send." | **Ambiguous — generic name, many live products** (see §2.1 candidates). No URL, vendor, or version anywhere in docs. Capability intent is clear (lead research/qualification), product identity is not. **Flag: owner must confirm if a specific Scout was meant; brief below implements the documented capability, not any vendor.** |
| **Groovy** | One line: "configurable specialist bots, UTC scheduling with IANA timezone, run/pause/resume/edit lifecycle." Starter: "Routine design and guarded execution checklist." | **Ambiguous.** Closest web match is "Groovi AI" (GitHub, custom agents + scheduled workflows + tool bindings), spelling differs and no doc links it. Also collides with Apache Groovy (language) — clearly not meant. **Flag: implement documented capability (scheduled specialist routines); do not assume Groovi AI.** |
| **Orbit** | One line: "typed generative UI, per-agent tool sessions, persistent cloud desktop and routine logs." Starter: "Structured interface and tool workflow specification… Treat generated content as data." | **Ambiguous — at least four unrelated live "Orbit" agent products** found 2026-12-11 (Incubury Orbit, Hexel Orbit, orbitteam.io, orbot.si, plus a local-first Orbit AI). Several match "cloud computer + routines + approvals" closely, none is named in docs. **Flag: implement documented capability; vendor identity unconfirmed.** |

**Consequence:** for Scout/Groovy/Orbit the deliverable is a capability brief grounded in the one-line doc definition + starter plan, with external products used only as capability reference points (not interface copying, per instructions). If the owner later names a specific vendor, only the identity section changes; the architecture below stands.

## 0.1 Existing T.A.R.A. stack (verified in worktree, 2026-12-11)

- **Rust 2024 edition**, single crate `muse-inspired` 0.1.0; Rune/Rune Kit native UI pinned by git rev; `tokio` (rt/time/sync/macros), `reqwest` 0.12.28 (rustls, json), `rusqlite` 0.32.1 bundled SQLite, `serde_json`, `ring`, `zeroize`, `directories`, `image`. **No** chrono, cron, HTML parser, PDF/DOCX, browser-automation, or JSON-Schema crate yet — every recommendation below is an addition to evaluate, not present.
- **SQLite memory + schema v11**, typed run registry (`src/runs.rs`: `Operation`, `Decision`, approval receipts, immutable payload, claim protocol, unknown-outcome no-replay), ordered plans with step-by-step approval (`src/plans.rs`), durable one-shot/recurring schedules (`src/schedule.rs`: `/schedule`, `/every`, pause/resume/cancel, coalesced misses, no overlap, headless `--scheduler-worker` that only creates awaiting-approval proposals), authorized tools (`src/tools.rs`: reviewed public HTTPS GET with SSRF pinning, no redirects/cookies; create-new export; allowlisted app launch), **MCP loopback** (trusted same-user, Streamable HTTP 2025-11-25, tools/list+call only), **recipient-scoped delegation** (no private-memory transfer), goals/planning, seven editable workflow starters.
- Hard rules from docs that constrain all four products: one native app, no separate dashboards/navigation; model output is data, not authority; default-deny permissions; approvals bound to immutable payload/revision; uncertain external outcomes are never blindly retried; no arbitrary model-generated executable UI — validated native component schemas only.

## 0.2 Build-once shared capabilities (the real sequencing answer)

All four products decompose onto ~7 shared services. Build these once, in this order; each product then becomes a thin domain layer.

| # | Shared service | Used by | Status in T.A.R.A. |
|---|---|---|---|
| S1 | **Source/record adapter framework**: typed fetch (public HTTPS, SSRF-pinned, rate-limited, cached with TTL), normalization to a common record, provenance (source URL, fetched_at, raw hash), dedup keys | Job Buddy (JB07–JB10), Scout | Partial: single-URL reviewed GET exists; no cache, no adapters, no record store |
| S2 | **Entity/record store + dedup**: SQLite tables, exact-key + fuzzy match, merge/alias, review queue | Job Buddy (jobs), Scout (leads) | Missing (memory/goals exist, not this) |
| S3 | **Structured extraction with provenance**: LLM or parser → typed fields, each field carries source span/confidence/confirmed flag; never invent | Job Buddy (JB04, JB15–JB17), Scout (lead facts) | Partial: `src/jobs.rs` Field{key,required,answer,origin,confirmed} is exactly this shape, in-memory only |
| S4 | **Approval-bound external action**: preview exact payload → approve (bound to hash/revision) → execute once → receipt/unknown handling | Job Buddy submit (JB19–JB24), Scout outreach send, Groovy routine actions, Orbit tool calls | **Exists** for typed operations; extend operation enum, don't rebuild |
| S5 | **Durable scheduling + run lifecycle**: cron/IANA tz, pause/resume/edit, overlap policy, missed-run policy, run history/logs | Groovy (core), Orbit routines, Job Buddy cache refresh/alerts, Scout scheduled searches | Partial: interval schedules + proposals exist; no cron expressions, no IANA tz, clock cannot execute tools |
| S6 | **Typed generative-UI schema + native renderer**: validated component tree (data only), per-agent tool session binding | Orbit (core), Job Buddy/Scout contextual cards, Groovy routine cards | Partial: contextual cards/widgets exist (`src/widgets.rs`); no agent-emitted validated schema |
| S7 | **Isolated browser/computer session**: sandboxed profile, live view/takeover, replay/evidence, cleanup | Job Buddy ATS forms (JB15, JB20–JB21), Orbit cloud desktop, Scout page verification | Missing: only public GET + app launch; computer viewer referenced in docs |

**Priority per handoff doc** ("Prioritize Job Buddy and Scout shared research/record adapters and Groovy scheduling"): S1+S2 first (unblocks two products), S5 second, S6/S7 later (Orbit is the most speculative and most expensive).

---

## 1. Job Buddy

### 1.1 Identity / disambiguation
Authoritative spec is local: `JOB_BUDDY_PARITY.md` JB01–JB34, sourced from user's Project 2 reference video `YbUJpaOlUbk` §§2.1–2.9. Current implementation: in-memory guarded lifecycle in `src/jobs.rs` (506 lines; Status/Field/Review/Application, approve→begin_submission→submitted/failed/retry/cancel), 6/6 isolated tests per `Progress.md`; no live jobs, resume import, durable worker, or submissions. External namesakes (checked 2026-12-11) are **not** the reference: izak004/jobbuddy (local Python/Flask, SQLite, ATS company pages — architecturally interesting, unrelated) https://github.com/izak004/jobbuddy/blob/HEAD/README.md ; commercial JobBuddy CV tools in agent directories. The 2026-07-04 tutorial carousel matching Greenhouse/Lever/Workable/Wellfound + queued tracking https://www.instagram.com/p/DaWw6b5jVXm/ suggests the reference is a tutorial build — another reason JB01–JB34, not any vendor, is the target.

### 1.2 Capability summary (from JB01–JB34, grouped)
1. **Candidate profile**: PDF/DOCX resume import (mandatory gate), private versioned storage, AI extraction to editable structured facts (personal/skills/experience/education/projects/certs), completeness scoring with missing-info explanation (JB02–JB06).
2. **Discovery**: live search across Greenhouse/Lever/Workable/Wellfound + Brave Search or equivalent, 6-hour query cache, dedup, explainable match %, save/unsave (JB07–JB12).
3. **Application**: manual link vs AI-prepared; durable two-phase workflow detect → resolve missing → review → submit; ATS field detection (text/select/checkbox/file, options, required, validation); missing-data dialog; grounded autofill confirmed before submit; resume attachment + custom answers; approval bound to employer/destination/resume version/exact answer snapshot (JB13–JB19).
4. **Execution & tracking**: isolated browser session with live preview/replay/takeover on login/CAPTCHA; async submission of approved payload only; status tracker (queued/detecting/missing_profile_info/in_progress/submitted/failed + review/cancelled/unknown); confirmation evidence; retry only known failures, never blind-retry uncertain (JB20–JB24).
5. **Hosted/commercial (optional, must not gate local app)**: email/Google OAuth, Free 5 applies/day + 10 results / Pro 25/day / Unlimited, atomic daily credit accounting, Stripe checkout/portal/webhooks, payment methods incl. UPI where available, configurable model/provider, durable hosted worker (JB01, JB25–JB31).
6. **Rights/QA**: delete resume/profile/history, revoke connectors, retention; adapter fixtures, quota tests, telemetry (JB33–JB34).

### 1.3 Shared-capability mapping
S1 (ATS/search adapters + 6h cache), S2 (job dedup), S3 (resume + form-field extraction — reuse `jobs.rs` Field/Origin/confirmed), S4 (submit approval — extend existing receipt protocol), S5 (cache refresh, saved-job alerts), S6 (job/match/missing-field cards in chat), S7 (ATS browser session). Job-specific code is only: candidate profile schema, match scoring, ATS form semantics, application state machine (already prototyped).

### 1.4 Recommended architecture
Native Rust throughout; **one justified sidecar** (browser). Layers:
- **Adapters (Rust, reqwest)**: Greenhouse/Lever/Workable public JSON board APIs — no key, no scraping. Verified endpoints (Oct–Nov 2026 measurements): Greenhouse `boards-api.greenhouse.io/v1/boards/{token}/jobs?content=true`, Lever `api.lever.co/v0/postings/{token}?mode=json` (EU: `api.eu.lever.co`, epoch-ms dates), Workable `apply.workable.com/api/v1/widget/accounts/{token}` (+`details=true`; ~1 req/s after burst) — https://dev.to/picdev/greenhouse-lever-and-ashby-have-public-job-apis-here-is-how-to-read-them-in-python-4lpb (2026-11-26), https://dev.to/eranaft/hiring-signals-without-scraping-pull-jobs-from-greenhouse-lever-ashby-and-workable-public-apis-ndp (Dec 2026). Caveat: these are per-company boards; cross-company discovery needs a company-token registry (seed list, user-editable) and/or search backend. That registry is a product decision, not a library.
- **Wellfound: no public jobs API** (old AngelList API 404s; integrations point inward; robots/Cloudflare block scraping) — checked 2026-12-11: https://jobspipe.dev/blog/wellfound-api , https://toolzerhub.com/blog/wellfound-api (2026-10-22). Options: (a) manual-link only + browser takeover, (b) paid third-party scraper API (ToS/legal review required), (c) cover same startups via their Greenhouse/Lever boards. **Recommend (c)+(a); flag JB08 Wellfound adapter as blocked-on-policy, not engineering.**
- **Search backend**: Brave Search API — $5/1,000 requests, 50 req/s, $5/mo credit, card required; terms (2026-09-01) restrict storing results / training on them — **directly conflicts with JB10 six-hour cache of results**; cache only derived job records fetched from ATS sources, or get enterprise terms. https://api-dashboard.search.brave.com/documentation/pricing (crawled 2026-12-10), terms summary https://dev.to/cloro/is-the-brave-search-api-free-and-can-i-use-it-with-an-ai-agent-5045 (2026-11-21). Keep backend behind trait (JB09 "or equivalent") so Brave is replaceable.
- **Resume parsing**: extract text locally (Rust), then LLM structured extraction into profile schema with per-field provenance + user review gate (JB04 "no invented facts" = every field cites resume span or is marked user-entered). DOCX is ZIP+XML — parse directly or via crate; PDF text extraction is the hard part (see table).
- **Matching (JB11)**: deterministic, explainable scorer first (skills overlap, title, location, seniority, exclusions) with per-factor breakdown; LLM only for narrative explanation, never as sole score. This is testable and auditable.
- **Form detection/submission (S7 sidecar)**: isolated Chromium driven over CDP from Rust. Field detection = DOM/accessibility-tree extraction to typed Field list → existing missing-info/review flow → fill exact approved snapshot → submit → capture confirmation page/receipt. Human takeover on login/CAPTCHA (never solve CAPTCHAs, never fabricate credentials — per parity doc). Site-rules check per ATS before enabling submit.
- **Durable worker**: local first — SQLite-backed job queue in existing scheduler/worker process; hosted worker (JB31) only if multi-tenant hosting is approved. Quota (JB26): atomic reservation in SQLite transaction (local) / Postgres row lock (hosted); idempotency key per application.
- **Billing (optional hosted)**: Stripe Checkout + Customer Portal + signed webhooks; plan state synced from webhooks only, never from client redirect.

### 1.5 Frameworks / APIs / OSS table
| Name | License | Last release / evidence | Fit | Source |
|---|---|---|---|---|
| Greenhouse Job Board API | Proprietary API, public read | Live, measured Oct–Nov 2026 | Primary adapter, no key | https://dev.to/picdev/greenhouse-lever-and-ashby-have-public-job-apis-here-is-how-to-read-them-in-python-4lpb |
| Lever Postings API | Proprietary API, public read | Live Nov 2026; EU host variant | Primary adapter | same as above |
| Workable widget API | Proprietary API, public read | Live Nov 2026; ~1 req/s | Primary adapter, throttle | https://dev.to/makerio/the-public-job-apis-behind-10000-career-sites-and-what-breaks-when-you-call-them-all-at-once-2nke |
| Wellfound | No public API | 404/robots, checked Dec 2026 | Manual link only | https://jobspipe.dev/blog/wellfound-api |
| Brave Search API | Commercial; storage-restricted terms 2026-09-01 | $5/1k, 50 rps, Dec 2026 | Discovery supplement, cache carefully | https://api-dashboard.search.brave.com/documentation/pricing |
| `docx-rs` (bokuweb) | MIT | 0.4.21, 2026-07-20; commits Oct 2026 | DOCX read/write in Rust | https://hysenlabs.com/projects/bokuweb-docx-rs |
| `omniparse` | MIT OR Apache-2.0 | 0.6.8, Dec 2026 (crates.io crawl) | PDF+DOCX text extraction, lopdf-based, cargo-deny policy; young — fixture-test before adopting | https://crates.io/crates/omniparse |
| `lopdf` / `pdf-extract` | MIT | Mature, via omniparse deps | Lower-level PDF fallback if omniparse rejected | https://crates.io/crates/omniparse |
| `chromiumoxide` | MIT OR Apache-2.0 | 0.4.0 era; repo active, crawled Dec 2026 | Pure-Rust CDP, no Node sidecar; Chromium only | https://crates-io.ganymede-static.progval.net/crates/chromiumoxide/0.4.0/ |
| `playwright-rs` | Apache-2.0 | 0.17.0, 2026-08-29; pre-1.0, full Playwright API parity claimed | Richer automation but Node driver sidecar + pre-1.0 churn | https://lib.rs/crates/playwright-rs |
| `async-stripe` | MIT OR Apache-2.0 | 1.0.0-rc.8, 2026-08-05; weekly codegen from Stripe OpenAPI | Hosted billing only; pin version, rc status | https://lib.rs/crates/async-stripe-checkout |
| Existing: reqwest/rusqlite/tokio | MIT/Apache etc. | Already pinned in Cargo.toml | Adapters, cache, quota | local `Cargo.toml` |

**Browser choice:** start `chromiumoxide` (no extra runtime, fits single-binary ethos); switch to Playwright sidecar only if form-detection robustness (auto-wait, locators, file upload, frames) proves insufficient in fixtures. Either way browser runs as isolated profile/process, never the user's daily browser.

### 1.6 Permissions model
Default-deny, per existing typed-operation protocol. Scopes: `jobs.search` (network to allowlisted ATS/search hosts), `profile.read/write` (own candidate profile), `resume.read` (specific version), `application.prepare` (browser detect/fill, no submit), `application.submit` (single-use, bound to approval hash: employer+destination URL+resume version+answer snapshot+quota reservation), `billing.*` (hosted only). Specialist agents get subsets via scoped delegation; coordinator cannot bypass submit approval. Sensitive eligibility answers (work authorization, sponsorship, demographics) are **never inferred** — user-entered or left blank with explicit warning. Resume/profile never leaves device except: to configured LLM provider for extraction (disclose), and to ATS on approved submit.

### 1.7 Data model (SQLite, extends schema v11)
- `candidate_profile(id, revision, completeness, updated_at)` + `profile_fact(id, profile_id, section, key, value_json, origin[resume|user|llm_suggested], source_span, confirmed, revision)`
- `resume_version(id, profile_id, filename, mime, sha256, bytes_ref, extracted_text_ref, parse_status, created_at, deleted_at)`
- `job_source(id, kind[greenhouse|lever|workable|search|manual], board_token, enabled, last_fetch_at, rate_state)`
- `job_posting(id, source_id, external_id, dedup_key, title, employer, location, remote, url, description_ref, posted_at, fetched_at, raw_hash, status[open|closed])` unique(source_id, external_id)
- `job_search_cache(query_hash, scope, fetched_at, expires_at, result_ids_json)` — 6h TTL (JB10); Brave-derived rows excluded/flagged per terms
- `job_match(job_id, profile_revision, score, factors_json, computed_at)`; `saved_job(job_id, saved_at)`
- `application(id, job_id, status, resume_version_id, destination_url, approval_hash, idempotency_key, quota_reservation_id, created_at, updated_at)` + `application_field(application_id, key, label, kind, required, options_json, answer, origin, confirmed)` + `application_event(id, application_id, kind, detail_json, at)` + `application_receipt(application_id, kind, evidence_ref, captured_at)`
- Hosted only: `account`, `plan`, `credit_ledger(id, account_id, day, delta, reason, idempotency_key)`, `stripe_event(id, type, processed_at)` for webhook idempotency.

### 1.8 Acceptance tests (concrete)
1. Fixture adapters: recorded Greenhouse/Lever/Workable payloads normalize identically; EU Lever host; Workable throttle respected; unknown board 404 → source error, not crash.
2. Cache: second identical search <6h makes zero network calls; explicit refresh bypasses; expiry at 6h; Brave results not persisted beyond terms.
3. Resume: valid PDF/DOCX import → structured facts each with source span; oversize/corrupt/wrong-mime rejected; scanned-image PDF → honest parse-failure, no invented facts; edit fact → completeness recalculates.
4. Match: fixed profile+job fixtures produce exact factor breakdown; score changes only when profile/job revision changes.
5. Application state machine: existing 70-case matrix extended to durable store; restart mid-detect/mid-review resumes; stale approval (answer edited after approve) rejected; duplicate submit with same idempotency key = one submission.
6. Browser fixture ATS (local HTML forms): detect text/select/checkbox/file+required+options; fill exact approved snapshot incl. resume file hash; CAPTCHA/login fixture → takeover pause, no auto-solve; submit timeout → `unknown`, no blind retry, reconciliation prompt.
7. Quota: concurrent reservations at limit boundary — exactly N succeed; failed-known submission refunds, unknown does not auto-refund.
8. Rights: delete resume/profile/history removes rows+files, revokes connector, subsequent search still works; cross-profile isolation test.
9. Stripe test-mode (hosted): checkout→webhook→plan flip; replayed webhook idempotent; bad signature rejected; portal cancel → downgrade at period end.

### 1.9 Sequencing / effort (relative, 1 dev)
S1+S2 adapters/cache/dedup (M) → profile+resume (M) → match+saved (S) → durable application store on existing state machine (M) → browser detect/fill/submit vs fixtures (L, riskiest) → live ATS smoke per platform with owner approval (S each) → hosted auth/quota/Stripe (L, only if hosting approved). Local-first MVP (discovery+profile+prepare, manual submit link) is achievable without S7.

### 1.10 Risks / open questions
Wellfound policy (above); ATS terms on automated submission — per-site rules check required before enabling JB21, some employers/ATS may prohibit bots; Brave storage terms vs JB10; company-token registry sourcing/maintenance; LLM extraction accuracy on real resumes; browser fragility vs ATS DOM changes; hosted mode multiplies scope (auth, tenancy, payments, abuse) — **confirm hosting is actually wanted**; UPI/Apple Pay availability is Stripe-account/region dependent.

---

## 2. Scout

### 2.1 Identity / disambiguation — ⚠️ AMBIGUOUS
Docs define capability only: "source-grounded research, deduplication, lead review and draft outreach" (`AGENT_PLATFORM.md`); starter: import source records → verify company/contact evidence → deduplicate → check outreach permission → qualification table + tailored draft, **no discovery or send** in starter. Live namesakes found 2026-12-11, none referenced in docs:
- TNG "Scout — AI Lead Research VA": ICP match, scoring with reasons, source-linked facts with checked date, contact verification, duplicate flags, CRM export, approval before outreach — closest capability match. https://www.tngofficial.com/agents/scout.html
- Devpost "Scout" hackathon agent: niche+location research, demo-building, proof screenshots, approval-gated outreach, Supabase dedup history (updated ~Sep 2026). https://devpost.com/software/scout-gqwczu
- "Scout — AI Lead Generator": intent signals from Reddit/HN/Bluesky/GitHub, 0–100 score, draft-only outreach, scheduled searches. https://ai-lead-genertaor-platform-scout-ai.vercel.app/
- DealDriven Scout (real-estate outreach drafts), StaffRooster Scout (inbound qualification desk). https://dealdriven.com/ , https://staffrooster.com/agents/scout
**Brief implements the documented capability; owner confirmation needed if a specific Scout/vertical (B2B sales? local business? real estate?) was intended — ICP fields and sources differ by vertical.**

### 2.2 Capability summary
Define ICP/campaign → discover candidate companies/contacts from approved sources → enrich/verify facts with source+date per fact → deduplicate against existing leads/CRM/history → score with explainable reasons → human review queue (approve/edit/reject) → draft personalized outreach grounded in verified facts → (separately approved) send/export → track outcomes, suppress duplicates/opt-outs on future runs. Draft-only by default; send is a distinct gated action.

### 2.3 Shared-capability mapping
S1 (source adapters — same framework as Job Buddy, different sources), S2 (lead dedup — same engine, different keys), S3 (fact extraction with provenance), S4 (send/export approval), S5 (scheduled searches), S6 (lead review cards). Scout+Job Buddy together justify S1/S2/S3; neither alone might.

### 2.4 Recommended architecture
Rust native. Pipeline as typed plan steps (existing `plans.rs`) so every stage is inspectable/approvable: `discover → normalize → dedup → enrich → score → review → draft`. Sources in tiers:
- **Tier 0 (no vendor)**: user-imported CSV/lists, company websites via existing public-HTTPS fetcher, search API (Brave, same terms caveat), public registries where lawful.
- **Tier 1 (enrichment APIs, owner-approved cost)**: Hunter (company find, `clearbit_format`, 50 free credits/mo, Starter $49/mo 2,000 credits, 15 rps — checked 2026-11-24), Apollo (org enrich, 1 credit/company), People Data Labs (100 free/mo, ~$100/mo entry) — https://zeroraised.com/blog/clearbit-alternatives-for-indie-developers , https://you.com/resources/company-data-enrichment-api (Sep 2026 prices). **Clearbit standalone is sunset** (HubSpot acquisition Dec 2023; free platform closed 2025-04-30; Logo API retired Dec 2025) — do not build on it. Waterfall (try providers in order, attribute every field) only if volume justifies; start single-provider behind trait.
- **Dedup**: exact keys first (domain, email, phone, registry ID), then fuzzy name+location (Jaro-Winkler via `strsim`), then human merge review for borderline — never auto-merge contacts on fuzzy alone. Pattern corroborated by Rust/SQLite practice (exact alias → fuzzy ≥0.85 → alias table): https://github.com/rohansx/ctxgraph/blob/HEAD/docs/blog/we-replaced-neo4j-with-45-sql-statements.md
- **Scoring**: deterministic rule score vs ICP with reason list (like Job Buddy match); LLM drafts outreach from verified facts only, with fact citations attached to draft for reviewer.
- **Compliance**: lawful basis/consent tracking per lead, suppression list checked before draft and before send, source ToS per adapter (no LinkedIn scraping — use official/approved routes or none), region rules (GDPR/PECR/CAN-SPAM) as owner decision. This is the product's biggest risk surface, not the tech.

### 2.5 Frameworks / APIs / OSS table
| Name | License | Last release / evidence | Fit | Source |
|---|---|---|---|---|
| Brave Search API | Commercial, storage-restricted | $5/1k Dec 2026 | Discovery queries | https://api-dashboard.search.brave.com/documentation/pricing |
| Hunter API | Commercial | 50 free credits/mo; $49/mo, checked 2026-11-24 | Company/email enrichment, Clearbit-format | https://zeroraised.com/blog/clearbit-alternatives-for-indie-developers |
| Apollo API | Commercial | 1 credit/company, Sep 2026 | Enrichment alternative | https://you.com/resources/company-data-enrichment-api |
| People Data Labs | Commercial | 100 free/mo, Sep 2026 | Deeper firmographics | https://you.com/resources/company-data-enrichment-api |
| Clearbit | **Sunset** | Free closed 2025-04-30 | **Do not use** | https://zeroraised.com/blog/clearbit-alternatives-for-indie-developers |
| `strsim` | MIT | 0.11.1, RapidFuzz org, zero deps, forbid-unsafe | Fuzzy dedup | https://openapps.pro/packages/strsim-rs |
| Existing fetcher/plans/approvals | — | In tree | Website verify, pipeline, send gate | local docs |

### 2.6 Permissions model
Scopes: `scout.discover` (allowlisted sources, budget cap per run), `scout.enrich` (paid API, per-run credit ceiling approved in advance), `lead.read/write`, `outreach.draft`, `outreach.send` (single-use approval bound to exact recipient+body+channel; bulk send = per-recipient approvals or explicit batch approval with suppression check), `lead.export` (CRM/CSV destination-bound). No agent may send on schedule without pre-approved template+suppression+cap policy — and recommend against even then initially.

### 2.7 Data model
- `campaign(id, name, icp_json, sources_json, budget_credits, status, revision)`
- `lead_company(id, name, domain, dedup_key, industry, size, location, status, created_at)` + `lead_contact(id, company_id, name, role, email, phone, dedup_key, consent_basis, suppressed)`
- `lead_fact(id, entity_kind, entity_id, key, value, source_url, source_kind, checked_at, confidence)` — every fact sourced/dated
- `lead_score(lead_id, campaign_id, score, reasons_json, computed_at)`; `lead_review(lead_id, decision, reviewer, at, note)`
- `outreach_draft(id, lead_id, channel, body, fact_refs_json, status, approval_hash)`; `outreach_event(id, draft_id, kind[sent|replied|bounced|opted_out], at, evidence_ref)`
- `suppression(id, kind[email|domain|phone], value_hash, reason, at)`; `enrichment_ledger(provider, credits, lead_id, at)` for cost audit.

### 2.8 Acceptance tests
1. Import fixture CSV with exact/fuzzy duplicates → exact auto-merged, fuzzy queued for review, zero silent contact merges.
2. Every displayed fact has source+checked date; stale fact (>campaign TTL) flagged, re-verify action works.
3. Score fixture: known ICP → exact reasons; changing ICP revision rescores, old scores retained.
4. Draft cites only verified facts; draft for suppressed lead blocked; send without approval impossible; approval for recipient A cannot send to B (hash binding).
5. Enrichment budget: run stops at credit ceiling, ledger reconciles with provider usage; provider 429/5xx → partial results preserved, resume without double-charging (idempotency per lead+provider).
6. Scheduled run finds only new leads (history dedup), coalesces missed runs, report card lists new/changed/suppressed counts.

### 2.9 Sequencing / effort
After S1/S2 (shared with Job Buddy): import+dedup+review (S) → website/search discovery (M) → enrichment adapter one provider (S) → scoring+drafts (S) → send/export adapters (M, compliance-gated). MVP = import→dedup→score→draft, no discovery, matches current starter boundary.

### 2.10 Risks / open questions
Vertical/ICP undefined (blocks source choice); outreach legality/consent by region; source ToS (especially social/LinkedIn); enrichment cost/accuracy (benchmarks Sep–Nov 2026 show 86–89% success for top providers — expect gaps, design for unknowns); email deliverability if sending; personal-data retention/deletion duties for lead data.

---

## 3. Groovy

### 3.1 Identity / disambiguation — ⚠️ AMBIGUOUS
Docs: "configurable specialist bots, UTC scheduling with IANA timezone, run/pause/resume/edit lifecycle" (`AGENT_PLATFORM.md`); starter: propose bounded routine (frequency, exact actions, permissions, failure/stop conditions) → choose `/schedule` or `/every` → approve each due proposal. Closest external match: **Groovi AI** (GitHub) — natural-language agent builder, Inngest durable scheduling with timezone normalization, Composio tool bindings, Browserbase automation, templates, Clerk billing https://github.com/prakharsingh-74/Groovi-AI (crawled ~Oct 2026). Spelling differs (Groovi≠Groovy), no doc reference — **do not assume identity**. Capability intent is unambiguous though: user-configurable specialist bots that run on schedules with full lifecycle control. Note T.A.R.A. already has bots/catalog, interval schedules, pause/resume/cancel, and proposal-on-due; Groovy = cron/IANA + bot-bound routines + edit lifecycle + (optionally) unattended execution policy.

### 3.2 Capability summary
Create/configure specialist bot (role, model, tools, memory scope) → attach routine (cron expression + IANA timezone, or interval/one-shot) → preview next runs → run now / pause / resume / edit / delete → each occurrence executes bounded plan with scoped permissions → failures retry/backoff or stop per policy → run history, notifications, cost/usage per routine. Overlap, missed-run, and DST behavior explicitly defined.

### 3.3 Shared-capability mapping
S5 is the core (extend existing `schedule.rs`), S4 for consequential actions inside routines, S6 for routine/run cards, scoped delegation for bot-to-bot handoff. Groovy is mostly **hardening what exists**, not a new subsystem — cheapest of the four to make real.

### 3.4 Recommended architecture
- **Keep scheduler in Rust/SQLite** (existing durable occurrences, immediate transactions, restart recovery, competing-process safety already tested). Add: cron expression parsing + IANA timezone evaluation, storing `cron_expr`, `tz`, `next_due_utc` (UTC storage, local wall-clock semantics), DST gap/overlap policy (skip vs shift — pick, document, test), edit = new revision (future occurrences only, in-flight approval untouched — consistent with current pause semantics).
- **Execution policy tiers** (key product decision): Tier A current — due occurrence creates awaiting-approval proposal only. Tier B — pre-approved routine: owner approves routine definition+permissions+budget once; occurrences execute read/draft actions unattended, consequential actions still create approvals. Tier C — fully unattended incl. sends/submits: **recommend against**; if ever, per-action allowlist + caps + kill switch. Groovi-style "autonomous workforce" marketing notwithstanding, T.A.R.A. docs' approval model is the differentiator — keep it.
- **Headless worker**: existing `--scheduler-worker` creates proposals with GUI closed; Tier B needs it to also execute approved read/draft steps — requires provider/tool access in worker, credential handling, and OS service installation (currently explicitly absent). Scope separately.
- **External durable engines only if hosted/multi-device**: Inngest (SSPL + delayed Apache-2.0, source-available not OSI; TS/Python/Go SDKs, no Rust SDK; HTTP-invoked functions) https://ossroster.com/tools/inngest , https://www.opensourcealternatives.fyi/projects/inngest (checked Oct 2026); Hatchet (MIT, Go engine + Postgres, cron/durable tasks, Python/TS/Go/Ruby SDKs, v0.114.2 2026-10-26) https://github.com/hatchet-dev/hatchet . Both are sidecar+Postgres operational weight unjustified for single-user local app; revisit only for hosted worker (JB31) where Hatchet's MIT license wins.

### 3.5 Frameworks / APIs / OSS table
| Name | License | Last release / evidence | Fit | Source |
|---|---|---|---|---|
| `croner` (Rust) | MIT | 5.0.1 current docs (crawled Dec 2026); 3.0.1 2025-10-27; chrono/chrono-tz/jiff backends | Cron parse/evaluate + zoned DateTime; pin exact version, API churn across majors | https://docs.rs/crate/croner/latest |
| `chrono` + `chrono-tz` | MIT OR Apache-2.0 | chrono-tz 0.10.4 referenced in croner 3.0.1 manifest | IANA tz database; new deps for T.A.R.A. | https://docs.rs/crate/croner/3.0.1/source/Cargo.toml |
| `jiff` (alternative) | MIT OR Apache-2.0 (verify at adoption) | croner 5.x jiff backend, jiff 1.0 | Modern datetime; choose chrono vs jiff once, app-wide | https://docs.rs/crate/croner/latest |
| Hatchet | MIT | v0.114.2, 2026-10-26 | Hosted durable execution candidate only | https://github.com/hatchet-dev/hatchet |
| Inngest | SSPL-1.0 + delayed Apache-2.0 | Checked Oct 2026 | Avoid: license + no Rust SDK | https://www.opensourcealternatives.fyi/projects/inngest |
| Existing `schedule.rs`/`runs.rs` | — | Schema v11, tested | Occurrences, proposals, receipts | local docs |

### 3.6 Permissions model
Routine binds: bot identity, plan revision, tool scopes, data scopes (memory/Spaces), budget (tokens/credits/time), notification policy. Editing any bound element = new revision requiring re-approval for Tier B. Pause stops future occurrences immediately; cancel also withdraws pending proposals (define explicitly — current semantics: pause/cancel affects future only). Global kill switch: pause-all-routines. Per-bot concurrency cap; overlap policy per routine (skip default / queue / cancel-previous).

### 3.7 Data model (extend existing schedule tables)
- `routine(id, bot_id, name, plan_id, plan_revision, cron_expr, tz, interval_secs, next_due_utc, status[active|paused|deleted], overlap_policy, missed_policy, execution_tier, budget_json, revision, created_at, updated_at)`
- `routine_occurrence(id, routine_id, due_utc, fired_at, status[proposed|running|succeeded|failed|skipped_overlap|coalesced], run_id, error, cost_json)` unique(routine_id, due_utc)
- Reuse `runs`/receipts for execution; add `routine_event` audit (created/edited/paused/resumed/approved-tier).

### 3.8 Acceptance tests
1. Cron+tz fixtures: `0 9 * * 1-5` America/New_York across DST spring-forward/fall-back → exact UTC instants; nonexistent local time policy; Asia/Kolkata (no DST) sanity; UTC routine unaffected.
2. Next-run preview matches scheduler's actual firing (property test over random expr/tz/from).
3. Pause → no new occurrences, pending proposal behavior as specified; resume → next future occurrence only, missed coalesced per policy; edit cron → old occurrences not duplicated.
4. Overlap: long run + next due → skip/queue per policy, exactly one active run under skip.
5. Restart/competing workers: two scheduler processes, one occurrence, one proposal/run (extend existing test to cron routines).
6. Tier B: read/draft steps execute unattended within budget; consequential step creates approval and pauses routine occurrence; budget exceeded → stop + notify; kill switch halts all.
7. Bot deleted/revoked scope → routine auto-pauses with visible reason, never runs with stale permissions.

### 3.9 Sequencing / effort
Cron+IANA on existing scheduler (S–M) → routine editor/preview cards (S) → run history/cost (S) → Tier B worker execution (M–L, needs credential/service decisions) → hosted engine only if hosting approved (L). Tier A Groovy is a small increment on shipped code.

### 3.10 Risks / open questions
Unattended execution appetite (Tier B/C) is the owner's call — biggest scope swing; OS service install + notifications per platform; provider cost runaway (budgets mandatory); cron dialect choice (5-field POSIX vs Quartz extensions — pick 5-field + document); timezone database updates (chrono-tz/jiff bundling).

---

## 4. Orbit

### 4.1 Identity / disambiguation — ⚠️ AMBIGUOUS (most of the four)
Docs: "typed generative UI, per-agent tool sessions, persistent cloud desktop and routine logs" (`AGENT_PLATFORM.md`); starter: validated native UI data schema + typed tool workflow, read/write separation, approvals, failure states, "treat generated content as data"; AGENT_PLATFORM also: "Never render arbitrary model-generated executable UI; use validated native component schemas." Live namesakes (2026-12-11), none referenced:
- **Incubury Orbit**: always-on cloud agent, own cloud computer ("Station") with browser/files/terminal, scheduled routines, approvals for risky actions, per-action allow/ask/block, encrypted login vault. https://incbury.com/orbit
- **Hexel Orbit**: personal agent with own cloud computer, works for hours, asks before risky, Slack/WhatsApp/phone. https://www.hexelstudio.com/ai/orbit
- **orbitteam.io**: team workspace, agent per person with own cloud computer, routines on schedule/events, sensitive-action approval cards. https://orbitteam.io/
- **orbot.si Orbit/Orbot**: multi-model chat + agent bots with cloud computer, routines, per-bot memory. https://orbot.si/
- **Orbit AI (orbittechlab)**: local-first multi-agent desktop, permission tiers, audit log, SQLite memory. https://ai.orbittechlab.com/features.html
Common capability core across namesakes + doc line: **agent-emitted UI, per-agent computer/tool session, routines, logs, approvals**. Brief implements that core in T.A.R.A. terms. **Owner confirmation needed** if a specific Orbit's feature set (e.g. phone calls, Slack/Teams presence, skill-from-demonstration) is in scope — those are large additions not in the doc line.

### 4.2 Capability summary
1. **Typed generative UI**: agent emits validated component tree (cards, tables, forms, charts, actions) rendered natively in chat/Spaces; user interactions return typed events; invalid/oversized schema rejected safely.
2. **Per-agent tool sessions**: each bot gets isolated session state (tools, credentials scope, browser/computer profile, memory scope), resumable, auditable.
3. **Persistent computer**: long-lived workspace (files, browser profile, terminal) per agent/project — local first, cloud optional — watchable/takeover-able.
4. **Routine logs**: every routine/run/tool call logged with inputs (redacted), outputs, approvals, cost; replay/inspect.

### 4.3 Shared-capability mapping
S6 (core), S7 (computer session — shared with Job Buddy browser), S5 (routines = Groovy), S4 (action approvals), MCP loopback (tool sessions). Orbit is **composition of other products' infrastructure** + S6; building it first would duplicate Groovy/Job Buddy work. Sequence last.

### 4.4 Recommended architecture
- **Generative UI = native schema, not HTML.** Define versioned component schema (serde types + JSON Schema for validation): layout (stack/grid), text, table, key-value, form fields (reuse Job Buddy field kinds), chart (data+kind, rendered by Rune), action buttons bound to typed operations (never arbitrary callbacks/URLs/scripts). Agent output validated (size/depth/node caps, allowlisted components/actions), rendered by existing Rune widgets; interactions dispatch existing typed commands through approval protocol. This satisfies "typed generative UI" + Napkin rule (no React/Electron/WebViews) + AGENT_PLATFORM ban on executable model UI.
- **Protocol reference, not dependency**: AG-UI (MIT, CopilotKit-originated, 1.0 frozen spec + JSON Schema, 31 event types, TS/Python/.NET SDKs; repo active Dec 2026) https://github.com/ag-ui-protocol/ag-ui — borrow event taxonomy (run lifecycle/text/tool/state/activity) for internal event design; no Rust SDK maturity assumed. MCP Apps (SEP-1865, official extension 2026-01-26, `ui://` HTML in sandboxed iframe, deny-by-default CSP) https://stacktr.ee/blog/mcp-apps-html-ui (2026-07-18), https://cloud.google.com/blog/topics/developers-practitioners/devs-guide-to-mcp-apps-in-gemini (2026-10-19) — **conflicts with no-WebView rule**; support only if owner explicitly relaxes it for third-party MCP tool UIs, sandboxed, never for first-party agent UI.
- **Tool sessions**: session = (bot, tool set, scope grants, state blob, expiry) in SQLite; MCP client via official Rust SDK `rmcp` instead of hand-rolled protocol when broadening beyond loopback (Apache-2.0/mixed relicensing; v3.13.0 2026-12-09; implements MCP 2026-07-28 + back-compat) https://github.com/modelcontextprotocol/rust-sdk , release evidence https://modelmoot.com/tools/rust-sdk . Pin version; protocol churn is rapid.
- **Persistent computer**: local isolated workspace dir + browser profile per agent first (S7 shared with Job Buddy). Cloud desktop only as hosted option: E2B (Firecracker microVM, desktop SDK with VNC, pause/resume persistence; Hobby 1h sessions, Pro $150/mo + per-second compute, Nov 2026) https://dbotmaker.io/review/e2b ; Browserbase for browser-only (Free 1 hr/mo, Developer $20/mo 100 hrs, session replay; checked Nov 2026) https://awesome.tools/apps/browserbase . Both = cost + data-leaving-device + account decisions for owner. Self-hosted microVM is out of scope for personal app.
- **Logs**: append-only run/tool event log already partially present (receipts/events); extend with redaction policy, retention, export. Routine logs = Groovy occurrence history + tool events joined by run_id.

### 4.5 Frameworks / APIs / OSS table
| Name | License | Last release / evidence | Fit | Source |
|---|---|---|---|---|
| `jsonschema` (Rust) | MIT | 0.65.0, 2026-12-07; MSRV 1.85 | Validate agent UI/tool payloads vs schema; disable remote-ref fetching features | https://crates.io/crates/jsonschema |
| AG-UI protocol | MIT | 1.0 frozen spec; repo updated Dec 2026 | Event taxonomy reference; no Rust dependency | https://github.com/ag-ui-protocol/ag-ui |
| MCP Apps SEP-1865 | Spec (MCP) | Official 2026-01-26; 2026-07-28 spec | Only if WebView rule relaxed; sandboxed HTML | https://stacktr.ee/blog/mcp-apps-html-ui |
| `rmcp` official Rust MCP SDK | Apache-2.0 / mixed (relicensing) | v3.13.0, 2026-12-09 | Replace hand-rolled MCP when broadening | https://github.com/modelcontextprotocol/rust-sdk |
| E2B | Commercial (runtime Apache-2.0 claimed) | Pricing Nov 2026 | Cloud desktop option, owner cost decision | https://dbotmaker.io/review/e2b |
| Browserbase | Commercial; Stagehand MIT | Developer $20/mo, Nov 2026 | Cloud browser option | https://awesome.tools/apps/browserbase |
| `chromiumoxide` | MIT OR Apache-2.0 | See §1.5 | Local computer/browser session | https://crates-io.ganymede-static.progval.net/crates/chromiumoxide/0.4.0/ |

### 4.6 Permissions model
UI schema cannot grant authority: action buttons reference pre-declared typed operations; rendering a card never executes; form submit = typed command → existing approval if consequential. Per-agent session scopes: tools allowlist, filesystem workspace root, network hosts, credential references (never raw secrets to model), budget. Cloud computer: explicit per-agent opt-in, data-residency disclosure, session recording consent, kill/wipe controls. Logs redact secrets/PII by policy; log access = owner only.

### 4.7 Data model
- `ui_schema_version(version, schema_json, created_at)`; `ui_render(id, run_id, bot_id, schema_version, tree_json, tree_hash, status[rendered|rejected], reject_reason, created_at)`
- `ui_interaction(id, render_id, action_kind, payload_json, resulting_run_id, at)`
- `tool_session(id, bot_id, kind[mcp|browser|computer], scope_json, state_ref, status, expires_at, created_at)` + `tool_event(id, session_id, run_id, tool, args_redacted_json, result_status, cost_json, at)`
- `agent_workspace(id, bot_id, kind[local|cloud], root_ref/provider_ref, profile_ref, status, last_used_at, wiped_at)`
- Routine logs: reuse Groovy `routine_occurrence` + `tool_event` join; `log_retention` policy row.

### 4.8 Acceptance tests
1. Schema fuzz: malformed/oversized/deeply-nested/unknown-component trees rejected with safe fallback card, no crash, rejection logged; valid fixture trees render identically (snapshot).
2. Action binding: button referencing undeclared operation or another bot's scope cannot dispatch; consequential action still requires approval; double-click = one execution (idempotency).
3. Form round-trip: agent form → user edits → typed payload validated vs field schema → originating run resumes with exact values.
4. Session isolation: bot A session state/credentials/workspace invisible to bot B; expired session cannot call tools; revoke mid-run stops next tool call.
5. Computer session: workspace persists across restart; wipe removes files+profile; takeover pauses agent control; recording/replay only with consent flag.
6. Logs: every tool call in fixture run appears with redacted args; secret-pattern fixture never appears in log/export; retention purge works.

### 4.9 Sequencing / effort
S6 schema+renderer+validation (M) → tool sessions on existing MCP/tools (M) → local workspace/browser profile (M, shared S7) → logs/retention (S) → cloud desktop (L + recurring cost, only if approved) → MCP Apps HTML (only if WebView rule relaxed). MVP = typed cards/forms for Job Buddy/Scout/Groovy surfaces — Orbit value arrives as byproduct.

### 4.10 Risks / open questions
Scope creep from namesake features (calls, Slack/Teams, demonstrations) — confirm boundary; generative-UI schema design is a long-lived API, version from day one; cloud desktop cost/privacy; MCP protocol churn (pin + contract tests); HTML UI pressure vs native rule — decide explicitly, don't drift.

---

## 5. Cross-product sequencing recommendation

1. **S1+S2 record adapters/dedup/cache** → Job Buddy discovery + Scout import/discovery (handoff priority #1).
2. **S3 extraction/provenance + durable Job Buddy profile/application** (extend `jobs.rs`).
3. **S5 cron/IANA Groovy Tier A** on existing scheduler (handoff priority #2; small).
4. **S6 typed UI schema** serving Job Buddy/Scout/Groovy cards (= Orbit MVP).
5. **S7 isolated browser** → Job Buddy prepare/submit fixtures → live smoke with owner approval; Scout verification; Orbit local computer.
6. **Only on explicit owner approval**: Tier B unattended execution, hosted auth/quota/Stripe/worker, cloud desktop, paid enrichment/search budgets, Wellfound third-party data, MCP Apps HTML.

## 6. Open questions for owner (blocking vs non-blocking)
- **Blocking for Scout sources**: which vertical/ICP? Specific Scout product meant?
- **Blocking for Orbit scope**: specific Orbit meant? Cloud desktop wanted (cost/privacy) or local-only? HTML MCP Apps vs native-only rule?
- **Blocking for Groovy Tier B**: unattended read/draft execution acceptable? OS service install acceptable?
- **Blocking for Job Buddy hosted**: multi-tenant hosting + Stripe actually wanted, or local-only? Wellfound via manual link acceptable? Automated ATS submission per-site policy sign-off?
- Non-blocking: Groovi AI identity; search provider choice (Brave terms); enrichment provider budget; cron dialect confirmation.

## 7. Method / evidence note
Local docs/code read via SSH from laptop worktree (read-only; new analysis worktree created as instructed, no prod changes). Web research 2026-12-11 via search; vendor/pricing/license claims dated inline and sourced to official or measured third-party pages as available. Release dates are as reported by crates.io/lib.rs/GitHub-derived sources on that date — pin exact versions and re-verify licenses at adoption time, especially `croner` (major-version churn), `async-stripe` (rc), `playwright-rs` (pre-1.0), `rmcp` (rapid protocol evolution, mixed license transition), `omniparse` (young).
