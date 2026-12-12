# Computer, Job Buddy and intelligence: reliable implementation plan

Research checked 2026-12-12 against primary upstream documentation.
These are design decisions, not measured performance claims or new
authorization to use an external account.

## Computer: hybrid semantic and visual control

Playwright isolated contexts are lightweight compared with launching a
separate browser per task; use bounded concurrent contexts, one controller
and one exclusive profile lease per agent/profile. Persist dedicated
automation profile state only under explicit owner review, never attach
to the default Chrome profile. Treat cookies/storage state as credentials,
not memory or exportable artifacts. Chromium user-data directories cannot
be shared by concurrent instances. Storage-state snapshots are lighter
than full persistent contexts; they do not reproduce all browser state.
Choose actual persistent context only when an authorized site needs it.
Source: https://playwright.dev/docs/browser-contexts
https://playwright.dev/docs/auth
https://playwright.dev/docs/api/class-browsertype
https://developer.chrome.com/blog/remote-debugging-port

Use semantic label/role locators, visibility/enabled/actionability checks
and assertions before and after each operation. Use screenshot coordinates
only for authorized human input or visual-only controls. Stale observation
IDs must invalidate action references. Reuse bounded frame stream, latest
frame replacement, separate control events, one in-flight operation.
No blind sleeps, force clicks, stealth plugins, CAPTCHA bypass or arbitrary
model-supplied JavaScript. Measure latency, CPU, memory and success on
representative fixtures before making optimization claims.
Sources: https://playwright.dev/docs/locators
https://playwright.dev/docs/actionability
https://playwright.dev/docs/best-practices

Playwright interception alone is not an egress boundary; service workers
can intercept requests outside ordinary routing. Block them where
interception matters and enforce independent outbound policy at connection
time. DNS pinning/redirect and subresource rules must reject private,
loopback, metadata and otherwise unauthorized endpoints. Approved top-level
origin is not blanket authorization to other origins. No filesystem paths,
host sockets or arbitrary external navigation from model output.
Sources: https://playwright.dev/docs/api/class-browsercontext
https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html

Keep exact action and destination approval outside the model. Treat page
text and visual instructions as untrusted. Human takeover must pause agent
actions, and external transmission requires a separate exact review.
Source: https://developers.openai.com/api/docs/guides/tools-computer-use-integration

## Job Buddy: ATS data first, browser forms second

Use existing public Greenhouse, Lever, Workable and Ashby adapters for
discovery and normalized observations; preserve exact source revision,
missing descriptions and applicant URL. Greenhouse public job detail
can expose job-specific questions and field types; employer submission
requires a credential, so public listing access is not submission access.
Ashby official application submission requires candidatesWrite permission.
Lever postings supply hosted application URLs; employer API upload/apply
uses distinct authorized endpoints. No borrowed employer credentials or
undocumented API reverse engineering. Prefer official hosted application
flow with explicit review of every supplied answer and data transfer.
Sources: https://docs.greenhouse.io/job-board
https://hire.lever.co/developer/documentation
https://github.com/Lever/postings-api
https://developers.ashbyhq.com/reference/applicationformsubmit
https://developers.ashbyhq.com/docs/creating-a-custom-careers-page

Use an inert field schema snapshot and exact ID/type/required/options
comparison. Map explicit facts only; sensitive/custom/eligibility answers
require the applicant. Do not equate selected file with uploaded bytes.
Bind original filename, media type, size and SHA256 to the approved field
and destination, recheck before transfer. Separate approval for final
submission; retain verified site confirmation or unknown. Never retry
uncertain submissions automatically. Reconcile manually using actual
confirmation or application history. Real application acceptance requires
an authorized test site/account and an independently verified browser
boundary. Existing Wellfound access restriction remains; no adapter bypass.

## Long-term personal intelligence

Keep the current local deterministic SQLite registry, scoped memory
grants and versioned source records as authoritative. Use bounded lexical
retrieval until an actual retrieval benchmark demonstrates a need for
vectors; avoid extra services and repeated model calls for deterministic
deadline/project arithmetic. Build advisory project dependency graphs;
explicit completion is the only readiness signal. Proactive briefings
derive from owned due items, not invented activity. Model-generated
memory/skill proposals remain inert until owner review, with lineage,
revision and forget/revoke controls.

Evaluate skills on paired reviewed cases and exact context snapshots,
with a saved rubric and owner-provided evidence-bound scores; do not
automatically promote based on self-reported success. Provider/model
configuration and independent reviewer acceptance must also be checked.
Sources: https://www.anthropic.com/research/building-effective-agents
https://genai.owasp.org/llm2026/llm012026-prompt-injection/
https://cheatsheetseries.owasp.org/cheatsheets/LLM_Prompt_Injection_Prevention_Cheat_Sheet.html

## Reliability/optimization gates

Use bounded session/worker concurrency, durable exclusive claim, hard
expiry, heartbeat cadence independent of render frames, no unbounded retry,
idempotent request identity and unknown quarantine. Real-site acceptance:
network and DNS/redirect/subresource isolation; storage separation and
profile restart/lock/revocation; page-change/stale-input and controller
handoff; exact local and remote transfer bytes; submission failure,
timeout and duplicate prevention. Learning acceptance: context/revision
match, exact source, two actual runs, independent scoring, rollback and
memory-forget checks. Track actual latency and correctness distributions
on authorized fixtures. No benchmark improvement claimed before testing.
