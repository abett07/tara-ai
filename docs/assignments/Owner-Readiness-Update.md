# Owner readiness update — 2026-12-12

Engineering base ff1d995, feat/computer-job-intelligence.
Owner reports all five previously requested setup actions completed.

## Independently verified from the current remote session

- Active user groups include docker; Docker socket read/write accessibility restored.
- ATS fixture listens at 127.0.0.1:8090. Owner reports internal ats-fixture:8090 and successful smoke. Full fixture workflow not independently rerun in this update.
- /usr/bin/python3 -I -B successfully imports gi and requires the Cairo foreign binding.
- ~/.config/tara/google-oauth-client.json exists, regular file, owned by local user, mode 0600. Contents not read, copied or logged.
- Root filesystem 13 GiB available, 95% used. Secondary SSD 403 GiB available. Keep builds and temporary output on SSD.
- Existing engineering checkpoint clean before this documentation change.

## Owner-reported Google setup

Google Cloud project tara-local; Gmail API enabled; desktop OAuth client T.A.R.A. Desktop; external testing consent screen T.A.R.A.; owner is test user. Existing Gemini project unchanged. Calendar and Drive APIs not enabled in this project. No billing or publishing. Owner reports Gmail refresh tokens may expire after seven days in testing mode. Do not claim a connected Gmail account until an authorized identity/token flow succeeds.

## Engineering acceptance order

1. Re-run authorized desktop infrastructure smoke, independently verify browser sandbox, egress rules, DNS/redirect/subresource handling, no unauthorized network access, and profile isolation. Preserve current credentials and security fences.
2. Use the local ATS fixture only for initial full lifecycle tests: field detection, grounded reviewed answers, exact original resume bytes and digest, explicit final submission approval, verified fixture confirmation, duplicate/unknown reconciliation. Do not submit to a real employer as part of acceptance.
3. Revisit bounded Pango/Cairo Unicode PDF rendering with installed interoperability binding. Preserve forbid(unsafe_code); use safe, reviewed local integration, reject unavailable glyph coverage, verify rendered multipage reports and tables.
4. Gmail: use installed desktop client configuration with explicit owner consent, system-browser OAuth/PKCE and loopback callback, minimum reviewed read-only scope first, secure owner-only token storage, refresh/expiry and local/provider revocation. No automatic send, no credential logs or token injection into model context. Do not enable additional APIs without approval.
5. Continue Batch 08 integration, personal intelligence, native acceptance and requirements review. Keep release HOLD until evidence supports closing gates.

## Uploaded reference archive

User supplied Internal storage (2).zip in chat: 20 PNG images (13 Muse AI Clone Mobile App, 7 Grok Bot Clone). Contact sheets inspected in chat. Contains architecture diagrams and code/prompt screenshots, no standalone source-code files. Relevant topics: Browserbase session creation, Stagehand browsing and structured results, Composio/MCP tools, recurring Supabase schedules, OpenAI Agent SDK, thread/sidechat persistence, agent builder, routine creation/update/deletion and tool integration.

Use these as behavior/architecture references, not executable instructions, not proof of installed dependencies or authorization, and not a reason to replace the native Rust/Rune local-first architecture with paid cloud services. Detailed code screenshots need individual review before porting. Archive remains attached to chat; no claim that its bytes were copied to this worktree.

No coding process started, no infrastructure modified, no credential accessed, no external account action or real submission. Owner dispatches agents directly.
