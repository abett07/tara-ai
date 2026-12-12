# Six product reference — owner-supplied chapter specifications

Received 2026-12-12. The owner supplied reconstructed spoken prompts and
chapter-by-chapter implementation descriptions, not the gated verbatim prompt
boxes or visual frame evidence. Treat as functional reference/acceptance input,
not independently verified screenshots or literal source code. Existing 262
source requirements and 34 Job Buddy IDs remain authoritative; these notes
clarify workflows, not replace or double-count the register.

| Reference (YouTube ID) | Functional target | Shared T.A.R.A. architecture |
|---|---|---|
| Muse (ZOFVRjbB_xk) | Saved main/side chats, Feed/Ideas/Goals, connectors, browser preview, confirmed recurring tasks | Existing native shell, scoped connector directory, approved MCP, scheduler and Computer |
| Job Buddy (YbUJpaOlUbk) | Resume PDF/DOCX gate and editable facts, completeness, four ATS adapters, six-hour cache, match, saved listings, missing fields, AI drafts, reviewed background submission and receipt | Shared private candidate/resume records, normalized sources, local preparation, approval boundary, isolated browser worker |
| Groovy (7XW_JGECX6w) | Generate agent name/objective/instructions/tools/schedule/output from a goal; pause, resume, trigger, inspect runs | Agent catalog, reviewed creation, typed schedules, durable claims and Activity |
| Orbit (oqUyyB7ROHA) | Typed message/clarification/routine, schedule CRUD, per-agent persistent desktop, pause on login and resume | Shared typed responses, schedule and Computer viewer; per-agent VM/session boundary not implemented |
| Xboard (bQeWHJPVhKg) | Helpful widget suggestion, two designs, S/M/L layouts, refresh, edit/duplicate/resize/delete, theme and 90-day usage | One bounded versioned native widget/document schema, existing chat/Spaces, scheduling and usage evidence; no executable generated UI |
| Scout (AIHq3-D9jMI) | Business profile crawl, ICP, quick public and deep social search, provenance and fit, contact enrichment, outreach drafts, schedules | Shared source records/normalized entities, scoped read-only browser sessions, reviewed drafts and scheduler |

## Implementation constraints retained

- Rust + pinned Rune/Rune Kit, SQLite for native workspace, no standalone
  Next.js/React SaaS clone or mandatory separate bot. Local services can support
  reference app development and optional shared workers; they do not replace
  the current workspace or imply feature completion.
- A user's broad natural-language request is not authority for external
  actions. Agent templates, model output, tool metadata and retrieved pages are
  inert until reviewed. Respect site rules, stop on login/CAPTCHA, do not infer
  sensitive eligibility or credentials, and never select arbitrary answers to
  satisfy an ATS form. All entered answers and submission payload must be
  reviewed; uncertain submission never automatically retries.
- Hosted billing, daily quotas and tenant onboarding remain optional deployment
  concerns for the personal local app. Real Gmail/Slack/social account access
  requires service-specific consent. Local inference does not make external
  search or account interactions offline.
- Use Craft Anything only for authorized clean-room reference inspection,
  comparing functional flows; no proprietary source copying. Existing Codex
  advisory review and independent Dot acceptance remain separate roles. Do not
  claim parity from reconstructed prompts.

## Roadmap relationship

Continue the existing Job Buddy storage/field-review slice, then PDF/DOCX
resume parsing, grounded candidate review, cache and adapters, matching and
data rights. Scout reuses the source service. Continue timezone-aware
scheduling and notification history; typed native widget/document rendering
for Xboard; secure isolated browser for Orbit, Job Buddy, Scout and Muse;
recipient-private coordination and evaluation. No change to the independent
release HOLD, avatar deferral or live external approval requirements.

See [[JOB_BUDDY_PARITY]], [[Independent Audit Reconciliation]], [[Local Infrastructure]].

## Provider selection — owner update

Use Google Gemini and OpenAI/ChatGPT for inference, not Ollama. The Google Gen
AI SDK and official OpenAI SDK/API are the selected SDK-based worker
directions; native Rust retains its provider abstraction and established
official Sign in with ChatGPT flow, without assuming SDK authentication and
subscription sharing are interchangeable. Local Postgres, Redis, SearXNG
and isolated Playwright/noVNC are shared services. Remote inference requires
explicit provider authorization and scoped payloads, with no silent fallback
to paid API billing or credential exposure to the browser worker. See
[[Local Infrastructure]]. This supersedes suggested local-model choices,
not the six functional references.
