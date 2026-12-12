# Build phase and external research tools — 2026-12-12

Owner directs ChatGPT and Codex to prioritize implementation, postponing
full independent code review and testing by Dot and Muse. This is a temporary
sequencing decision, not acceptance or removal of any original requirement.
Keep small implementation slices, local branches, compilation, focused
invariant tests, docs and explicit unresolved gates. Defer comprehensive
review, full regression suites, native visual QA, mutation/coverage and
independent release verdict to stabilization. No push/merge to main.

## Research-tool decisions

- Scrapling (https://github.com/D4Vinci/Scrapling, BSD-3-Clause):
  candidate bounded public HTML parser/extraction worker for Scout and
  other public source research. Prefer official public APIs first, use
  offline HTML fixtures, isolate worker and constrain input/output/egress.
  Do not activate stealth, challenge bypass, proxy rotation or uncontrolled
  crawling. No install/pin/production integration performed yet.
- SkillLens (https://microsoft.github.io/SkillLens/,
  https://github.com/microsoft/SkillLens, MIT): research reference for
  execution experience, extraction, consumption and measured skill utility.
  Build native versioned, reviewed procedural skills from bounded sanitized
  successful/failed run examples, evaluate against baseline by model/domain,
  record provenance and permit rollback. Skills are inert data, not tool
  grants or executable code. Do not install full benchmark stack or incur
  provider API cost. No native skill implementation performed yet.
- Agent-Reach (https://github.com/Panniantong/Agent-Reach, MIT):
  reference for read-only channel interfaces and fallback reporting.
  Evaluate individual public channel adapters for GitHub, YouTube and
  other permitted sources. Its documented login-copy behavior and broad
  installation are incompatible with our credential boundary. Never copy
  owner browser cookies, auto-install channels, bypass access controls,
  silently route to external services or grant write actions. No install.

## Parallel ownership

Base 752ee99. Lead owns saved-job visibility and filters on
feat/saved-job-controls. Codex owns src/records.rs and src/search.rs on
feat/workable-public-adapter, separate checkout under
/run/media/gypsy/frr/tara-build/codex-workable. Codex assignment uses official
Workable public API docs (https://workable.readme.io/reference/jobs-1).
Wellfound remains search-index discovery only; direct integration needs
permitted access (https://wellfound.com/terms). No shared migration owner
conflicts. Keep provider, Docker and personal data untouched. Dot and Muse
not dispatched; latest independent verdict remains HOLD.

## Sequence

Finish Job Buddy discovery and matching, then isolated Computer/browser
worker and reviewed application lifecycle; scheduling and agent generation;
Scout and read-only channel adapters; native widgets/documents; skill
lifecycle and multi-agent orchestration; voice. Full scope retained in
Master Spec, Requirements, JOB_BUDDY_PARITY and Six Product References.
No live account use, new provider spend or real ATS submission from this
implementation assignment. System SSD nearly full; new worktrees on
secondary drive. Shared existing Cargo cache used for focused checks only.

## Implementation checkpoints

- Lead: 3588273 saved-job visibility, restore and filters; offline all-target check and focused invariant test passed.
- Codex: 0e72f9b on feat/workable-public-adapter. Codex wrote the adapter and tests, then its bounded session timed out; lead ran offline all-target check and four new Workable tests (4/4 passed). Search handoff is restricted to unambiguous account paths. No live endpoint request, native QA, full regression or independent review performed. Separate branch not yet integrated. Logs: /run/media/gypsy/frr/tara-build/evidence/.

## Job discovery upstream references — owner follow-up

- JobSpy (https://github.com/speedyapply/JobSpy, MIT) is a candidate optional
  job-board discovery worker. Its Python library and MCP interface expose
  search and detail retrieval with filters and structured records. Evaluate
  source permissions individually, pin reviewed versions, restrict tool
  arguments and outputs, use exact approval and agent-scoped cache. Do not
  enable proxy rotation, access-control evasion, unrestricted exports or
  install a moving latest version. No install or live requests performed.
- ats-scrapers (https://github.com/kalil0321/ats-scrapers, MIT) is the preferred
  reference for expanding employer-direct sources and a shared job schema.
  It offers company-to-ATS lookup, async scrapers, hosted company inventories
  and a free snapshot. The snapshot is CC0 for Stapply's rights; employer
  posting text can have separate rights. Its optional paid API and cloud
  browser providers are not needed. Avoid downloading the full snapshot
  (upstream warns of over 2 GB memory usage with Parquet). Evaluate bounded
  source-specific slices or explicit local snapshot imports; distinguish
  snapshot retrieval time from live verified availability. No install or
  dataset download performed.

Next implementation work packet for Codex: after coordinating integration
of existing Workable branch 0e72f9b, add direct Ashby public read adapter
using https://developers.ashbyhq.com/docs/public-job-posting-api, including
only listed postings and validated board-scoped job URLs. Next evaluate
SmartRecruiters official public routes; retain Wellfound discovery-only
until permitted access is established. Lead owns shared versioned normalized
job data, provenance, description/location fit, source selection and cache
contract. Existing Rust/Rune runtime, SQLite, reviewed tools, SearXNG and
isolated Playwright remain authoritative. JobSpy is secondary, not a
replacement for public employer feeds. No live ATS submissions or inferred
eligibility. This is a documented assignment proposal, not a dispatched
Codex run or a completed integration. Dot/Muse remain paused.

Owner follow-up supersedes paused coding role: Dot and Muse now receive small implementation assignments, while comprehensive independent testing remains deferred. Workable integrated at dd45443. See [[Historical Partial Closure]].
