# Core development checkpoint — 2026-12-11

Release status: HOLD. This is a source-control backup/development review checkpoint, not a release, and not a combined application build. Owner deferred avatar sharing and advanced avatar pipeline. The original static avatar and appearance controls remain in core.

## Committed source branches

| Branch | Source tip | Scope and evidence |
|---|---|---|
| checkpoint/core-development | Based on 0111e03 | Native Rune frontend, local Files/Media library, appearance, archive, security remediation; 82/82 tests and strict Clippy independently passed on the exact source baseline. Dot reproduced three release blockers and two accessibility defects. This branch adds documentation only. |
| feat/persistent-intelligence | e351b7c | Soul, private/scoped memory, extraction review, cross-chat retrieval, correction/forget. Code 28b5bbe: 92 library tests, strict Clippy, 82.70% line coverage, six selected mutants caught, isolated loopback native journey. Separate branch; not integrated. |
| feat/persistent-goals-planning | 727e945 | Goals/preferences, revision-specific grants, ordered approved plans, restart persistence. 76 tests, strict Clippy, native loopback journey. Separate branch; not integrated. |
| feat/native-3d-avatars | d2ba19a | Optional bundled GLB character prototype, 85 tests, native animation journey. Preserved locally; not part of core checkpoint. |
| main / origin/main | e0ae41b | Prior published baseline at time of local inspection; no remote refresh or publication in this task. |

The frontend contains 3913cdb security remediation and 174ffd4 identity/execution baseline. Do not merge competing shared files without reconciling component migrations, approval digests, Soul/memory/goal snapshots, cancellation and terminal outcomes. No release tag.

## Requirements traceability

The original SR-001–262 register is retained unchanged. Its one checked entry is SR-032 (specialist discovery); 261 entries have not been formally closed, NOT an implementation percentage. The 34 Job Buddy parity items are separately tracked. The table below is a scoped capability assessment across branches, not a claim that an integrated binary satisfies those ranges.

| IDs | Capability group | Current evidence and gaps |
|---|---|---|
| 001–020 | Personal intelligence | Local chat, identity and instructions; separate Soul/memory and goals branches locally tested. Always-on work, cloud, cross-device, proactive assistance and ChatGPT Memory integration not delivered. |
| 021–037 | Agents and collaboration | Named specialist agents, independent chats, 268 templates; individual memory and selective sharing in separate branch. No actual multi-agent delegation, teams or parallel execution. |
| 038–060 | Computer, browser, files | Computer preview and bounded local text/image import. No agent-controlled computer/browser/terminal, cloud VM or general file adapter. |
| 061–088 | Automation and integrations | Durable typed local operations, review history, separate ordered plans; no scheduler, background daemon, triggers, external connectors or MCP execution. |
| 089–095 | Interfaces | Responsive native Linux UI, side chats, local Ideas/Library; no shipped macOS/Windows/mobile packages. |
| 096–125 | Communications | Voice/email/call setup previews only; no live messaging, calls, inbox or calendar adapters. |
| 126–164 | Research, artifacts, engineering | Local notes/checklists and provider text-reasoning route; no end-to-end research, artifact generation, coding or GitHub execution tools in the app. |
| 165–216 | Domain workflows | Requirements retained, no live sales/marketing/finance/commerce/household integrations. Job Buddy guarded lifecycle module is foundation, not a working ATS automation. |
| 217–231 | Connected apps and credentials | Searchable connector directory, actual adapters unavailable. Protected local credential files; not OS-encrypted vault or 1Password integration. |
| 232–255 | Security and enterprise | Local approvals, immutable receipts, demo containment and scoped context foundation; release blockers remain, enterprise functionality absent. |
| 256–262 | Hardware, voice and animated avatars | Optional avatar prototype held outside core. No live voice, wearable or hardware integration. |

## ChatGPT login and subscription
Native Continue with ChatGPT, PKCE/state/nonce, loopback callback, signed identity validation, account selection, protected owner-only plaintext token files, refresh/revoke, model selection, Responses streaming and usage link are implemented on the core ancestry. Synthetic tests only. New-registration recovery gap remains source-confirmed; official failed/incomplete terminal classification remains open. Actual sign-in, eligibility, plan-sharing consent, live token exchange, refresh/revoke, model availability, usage limits and inference are unverified. Do not use Codex/session-token reuse or unofficial endpoints.

Official documentation reviewed 2026-12-11:
- https://developers.openai.com/siwc/token-sharing-open-source
- https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations
- https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites

Official local/open-source and commercial participation paths differ; confirm applicable terms and eligibility for this project before live use. Plan sharing does not import ChatGPT chats/memory or provide blanket hosted tools. Current preview restrictions exclude hosted image generation, native computer use, hosted MCP and audio/video input; build separately authorized native adapters as needed.

## Next gate (before further optional UI)
1. IR-01/03: affirmative successful terminal required for both SSE and JSON; distinguish known failure/incomplete and uncertain delivery.
2. IR-04/05: avoid routine startup writes, recover transient SQLite contention, serialize migration.
3. IR-06: atomically cancel orphaned pending approvals on deletion; safe dismissal, keep audit history and archive semantics.
4. IR-02: durable nonsecret first-registration reconciliation and fail-closed recovery.
5. Drawer focus isolation/restoration, light-mode Library help contrast >=4.5:1, visible chooser errors.
6. Integrate memory and goals with security fixes; verify exact combined binary, isolation, persistence, coverage and independent Dot acceptance.
7. Owner-authorized live ChatGPT account acceptance after local gates and eligibility check. Then computer/browser/MCP, scheduling, multi-agent coordination and domain packs.

No Codex invocation, no live account use, no push or main merge. A private development repository is appropriate for this checkpoint; confirm its visibility and licensing before publication.

## Pre-push scan
Gitleaks scanned 14 new commits across the core, intelligence and goals histories. Eight JWT-pattern findings were confined to the committed identity-fixtures.json at 174ffd4. Inspected fixture metadata and unit-test use: all eight use the fixture-key key ID, synthetic signed/negative-test identity claims, and epoch-era test timestamps (iat=900, exp=1000 or 2000); no real account token identified. No other recognized leak findings. This is a bounded pattern scan, not a comprehensive privacy, license or repository-visibility audit. Raw scan logs are ignored. Do not publish actual credentials or a private workspace. Owner performs the remote push.

## Superseding integration checkpoint
The branch separation and open implementation findings described above were the historical backup state. See [[Integrated Acceptance]] for subsequent local remediation, merged core, exact test evidence and still-open independent/live acceptance.

## Owner-attended live milestone
Subsequent real account catalog, model selection, inference and full process restart passed; see [[Integrated Acceptance]]. Keep HOLD for independent review and unverified credential lifecycle checks.
