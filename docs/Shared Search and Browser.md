# Shared search, isolated desktop and resume preparation — 2026-12-12

Base 17c3ec1, branch feat/shared-search-desktop. Owner assigned PostgreSQL
and Redis to Muse. This slice uses the existing native SQLite run history
and does not modify either service, Docker, the browser proxy or provider
implementation. Official ChatGPT subscription authorization source,
configuration, credential handling and dependency lock remain unchanged.
Google/OpenAI provider selection remains as documented.

## Run the shared local tools

The owner has already provisioned SearXNG on 127.0.0.1:8080 and the isolated
Playwright/noVNC desktop proxy on 9223/6080. The following foreground tools
are explicitly started by the user (separate terminals; Ctrl+C to stop).
No system service is installed or automatically started.

```sh
cd ~/Documents/Projects/tara-source-records
python3 scripts/search-mcp.py
```

```sh
cd ~/Documents/Projects/tara-source-records
# Only needed on a new checkout: npm ci --prefix tools/browser --ignore-scripts
node tools/browser/server.mjs
```

Playwright core is pinned to the deployed browser version 1.64.1; no local
browser download needed. Both MCP bridges bind IPv4 loopback, reject Origin
and invalid Host, accept bounded JSON requests, and expose only the fixed
tool definitions. They are trusted same-user development services, not
authenticated tenant services or independent proof of sandbox isolation.
They are not exposed through SearXNG or browser ingress; no credentials
are included in MCP arguments or receipts. The browser tool reads the
local private token at execution from the owner directory without printing
it. No direct Docker daemon access, no network/egress modifications.

## Search and reuse

- /jobs search QUERY: bounded exact public query (512 bytes), restrict
  search to known ATS domains including Greenhouse, Lever, Workable and
  Wellfound. Search hit is not a verified vacancy. Greenhouse/Lever hits
  can prepare a separate reviewed board retrieval, followed by explicit
  source-record save; no new implicit retrieval or save. Workable and
  Wellfound are discovery hits only, not board API adapters.
- /scout search QUERY: public research, no contact enrichment or messaging.
- /search-web QUERY: shared general search across all active agents.
- Both mode and query are explicit in the existing immutable MCP approval
  snapshot. Definition pinned and revalidated at claim dispatch; no
  automatic memory/candidate context or provider credential transmission.
  No redirect/proxy, fixed local SearXNG path, bounded response, up to 20
  normalized HTTPS hits with source URL and snippet, exact URL dedup,
  timestamp, effective query and engine-warning count in durable result.
  Returned content is untrusted; public engines may receive the query.
- Existing Activity presents typed native search cards; saved run result
  is exportable. Separate source-board proposal stays in the chat composer
  until sent/approved. Existing ordered plans, specialist agents and
  user-selected MCP tools reuse the approval/run contract, not separate
  apps. Dedicated Scout lead records, six-hour query cache, query planning,
  and automatic schedule execution are not implemented.

## Desktop and synthetic form

Computer dialog now offers explicit fixed-loopback noVNC system-browser
handoff; noVNC password entered by the user there, not in T.A.R.A. A successful
launch is not proof of attached screen, login or remote control. Native
embedded screen streaming, takeover, per-agent desktop isolation and
live-site access are not implemented. Browser bridge on 8767 exposes
only /browser fixture, through reviewed MCP proposal, with a static
job-application-v1 fixture. It creates a fresh context, blocks network
requests, detects text/select/checkbox required fields, verifies missing
state, fills fixed synthetic data, clicks a local validation-only button,
checks the receipt, and closes the test context. No arbitrary URL,
candidate data, resume file, form submission, real ATS or remote account.
Receipt is evidence only of local fixture validation. Never mark an
application submitted from this result. No provider access from browser.

## Resume and local matching

Library explicitly imports PDFs and DOCX as clearly named
.extracted.txt copies using bounded input (8 MiB), output (64 KiB), process
CPU/memory limits, wall deadline and fixed local parsers (Linux pdftotext
and Python standard library). No document filename, credential environment,
archive extraction, macros, network request, or provider call. DOCX body
text and paragraphs only; unsupported, malformed, encrypted or scanned
without extractable text fail closed; no OCR. This is resource-bounded
local extraction, not a certified untrusted-file sandbox. The parser
currently runs synchronously on the UI import path with a five-second
deadline; native async extraction remains a performance improvement.
Text is stored as agent-owned existing Library entry and may be selected
as the existing versioned text resume. The actual PDF/DOCX is not retained
or suitable for future upload by this slice. No automatic structured
candidate fact extraction; users review/edit profile facts themselves.

Saved listings display exact local title-to-explicit-comma-separated-skills
overlap with matched terms, no substring inflation; not a qualification
percentage, hiring likelihood or full description-based job fit. No
candidate facts transmitted. Real document upload, full profile extraction,
location/description-aware matching, application review binding and
external submission with receipt reconciliation remain separate gates.

## Verification

- 152/152 offline Nextest tests passed; two owner-attended live tests skipped.
  All-target offline check and strict Clippy passed; formatting/diff checks.
- Synthetic PDF and DOCX extraction, malformed/oversize rejection, local
  matching and fixed destination/schema tests passed.
- Native isolated exported build SHA-256
  2dfdf2db47bb68b2dab3e0d45ddbd085691bef9d53da1ed387f9acfa9d5c0c2b.
- scripts/qa-shared-tools.py --live-search: denied query caused no upstream
  request; approved job/Scout queries returned controlled fixture data,
  dedup and separate board proposal verified; approved browser fixture ran
  against actual isolated Playwright and validated receipt; approved live
  SearXNG returned 20 results; restart persisted both results and denial.
  SQLite integrity/FK checks and no provider credential vault passed.
  Test bridge processes stopped. No real application, outreach, user data,
  provider call, live account authorization, push or merge performed.
- Evidence target/shared-targeted.log, shared-final-tests.log,
  shared-final-clippy.log, shared-native-build.log, shared-native-test.log.
  Native debug output contains existing main-thread IO and unkeyed sibling
  warnings; independent Dot acceptance and new live provider testing not
  performed. No full parity or release PASS. Release HOLD retained.

## Next gates

Finish actual resume-version upload/storage and reviewed structured
candidate extraction, full job matching/search cache and remaining ATS
adapters; per-agent browser session, native screen/takeover and hardened
egress before approved real ATS form detection. Bind exact application
snapshot and one-use final authorization; missing or uncertain outcomes
must never fabricate receipts or automatically replay. Reuse same services
for Muse/Groovy/Orbit/Xboard/Scout. Scout business/lead storage, schedules
and typed native widgets remain open. See [[Job Field Review]],
[[Local Infrastructure]], [[Six Product References]] and [[ChatGPT Provider]].

Follow-up: [[Intelligent Resume]] supersedes the extracted-text-only storage and manual profile extraction limitations for newly imported documents; actual ATS upload remains pending.
