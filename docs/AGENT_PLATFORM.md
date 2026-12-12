# T.A.R.A agent platform expansion

Decision: retain the Rust/Rune native frontend, SQLite and QA branch. Adopt the two uploaded documents as requirements and design references, not as evidence of current product support. Do not port React Native/Next.js or copy their insecure prototype defaults. Source feature list contains 262 requirements (all preserved in the separate source-traceable register delivered in chat).

## Agency Agents
Reference: https://github.com/msitarzewski/agency-agents
Pinned source: dca2ec4dfad654e7e0b355786aa79566ecdeb7d1 (MIT, retain upstream notice).
The pinned inventory contains 268 frontmatter agent profiles in 18 divisions. These are role templates, not autonomous executors or permissions. Do not run upstream install scripts or automatically treat imported prompts as trusted commands.
Catalog build: python3 scripts/build-agent-catalog.py --source ../muse-inspired/target/references/agency-agents --out target/agent-catalog.json
The metadata-only catalog build remains available. The native picker now bundles the pinned MIT-licensed template text, searches and filters it, shows full instructions as inert content, and creates a bot only after the user selects Import as bot in the review screen. Give each imported bot its own identity, memory and policy; editing a bot must not mutate its source template. Network, shell, browsing, or connector privileges are separate and default-deny. No model will receive secrets.

All reference projects contribute capabilities only when explicitly needed. Use the existing T.A.R.A interaction model and shared services; add contextual UI only for a demonstrated requirement. Avoid copying navigation or standalone reference dashboards.

## Phased delivery
P0: QA and security gates; official [[ChatGPT Provider]] subscription authorization; storage errors, provider configuration, permissions, scoped credentials, auditable approvals, data export/revoke, stop controls.
P1: Native catalog and team UI: discover/import/export templates; bot editing, hiding and selection; coordinator and specialist roles, group chat, task delegation and shared artifacts. Initial implementation local-only; real execution behind adapters.
P2: Memory and identity: scoped facts, provenance, selective sharing, editable/revocable memory, goal progress, preferences and proactive suggestions.
P3: Computer and browser: session manager and status/viewer, isolated worker, file permissions, browser takeover, pause/resume, explicit authorization; no fake connection or activity.
P4: Durable runs and routines: schedule/timezone, event triggers, run lifecycle, cancellation, idempotency, retries, audit and notification preferences; real always-on execution requires a deployed worker.
P5: Connector hub and communications: scoped OAuth/MCP, mail/calendar, voice, messaging and cross-device clients; provider-specific availability and consent.
P6: Research and artifacts: source citations, reports, documents, spreadsheets, presentations, dashboards, tools and engineering workflows.
P7: Domain workflow packs: jobs, leads, marketing, commerce, household planning; consequential submissions, purchases and messages gated by user approval.
P8: Enterprise and hardware: tenant separation, access policies, audit, usage, residency and device/voice/animated-avatar adapters; validate vendor/hardware support before claiming parity.

## Reference projects and architectural lessons
1. Muse clone: streaming tool calls, persistent threads, browser preview and login handoff, MCP connection hub and schedule cards.
2. Job Buddy: adapt profile parsing, job discovery, form detection, missing-info review, approval before submit and durable status as shared capabilities of T.A.R.A, invoked via existing chat and native contextual UI. No separate Jobs workspace or required Job Buddy bot.
3. Groovy: configurable specialist bots, UTC scheduling with IANA timezone, run/pause/resume/edit lifecycle.
4. Orbit: typed generative UI, per-agent tool sessions, persistent cloud desktop and routine logs.
5. Crusoe: optional schema-constrained model evaluation/fine-tuning pipeline; not required for base app.
6. Xboard: native typed widget schema, dashboards, recurring refresh, usage accounting.
7. Scout: source-grounded research, deduplication, lead review and draft outreach.
8. JARVIS: voice mode, consent-based voice preferences, action previews, reminders.

Recommended seams: Native Rune UI -> typed application commands/events -> agent coordinator -> provider, tool, permission, memory and job adapters. Local SQLite for desktop cache; a separate durable worker and authenticated tenant storage only when always-on mode is approved. Never render arbitrary model-generated executable UI; use validated native component schemas. Keep external side effects opt-in, previewable, auditable and bounded.

## Acceptance gates
Every requirement gets a stable ID, owner/phase, UI state, command/event contract, local/mock and real-service status, tests, and explicit acceptance evidence. Use existing Rune Runtime + Inspector, Nextest, LLVM coverage and sampled mutations. Test denied permissions, cross-bot isolation, failures and restart, not only happy paths. No feature is complete solely because its mock screen renders.

Baseline: QA branch 40b0c64 remains separate; 26 tests passed, LLVM lines 86.73%, functions 76.95%, and 3/5 sampled mutations detected. Two missed mutants are tracked on the QA branch. Do not represent the expansion as shipped.

## Tools and orchestration implementation slice

[[Authorized Tools and Scheduling]] records verified local/public-web/loopback MCP operations, durable schedules, recipient task proposals and seven editable workflow starters in the existing native experience. No new dashboards or fake integrations. Agent-selected tooling, parallel coordination, broader connector auth and specialized live adapters are not complete.
