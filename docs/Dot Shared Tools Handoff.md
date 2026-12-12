# Dot — independent acceptance assignment
Candidate SHA: af29ce4b0ef28c0a4aea022ef2ab8c98e65ccd76
Base SHA: 17c3ec111d2e26a5f14e676e7a3a6b85569774d1
Repository: ~/Documents/Projects/tara-source-records
Branch: feat/shared-search-desktop

Use a separate detached worktree at the candidate SHA, a separate build
output or coordinated cache, and fresh synthetic databases. Do not change
production source, live provider authorization, personal credentials, Docker
network configuration, PostgreSQL or Redis (Muse owns those), or running
owner executables. No push/merge. Read AGENTS.md and docs/Independent
Verification Request.md, docs/Shared Search and Browser.md and the prior HOLD.

Priority independent checks:
1. Denial/no dispatch, exact approved MCP definition/query, stale/replayed
   approvals, cross-agent ownership, timeout/unknown outcome, restart.
2. SearXNG bridge: malformed/oversized replies, hostile snippets/URLs,
   duplicate results, source/domain filtering, no automatic board retrieval,
   no implicit private profile data, no redirect or arbitrary endpoint.
3. Playwright bridge: fixture-only arguments, no real website/submission,
   actual fresh context cleanup, no provider credentials, no connection
   token in logs, isolation preserved. Native Computer handoff is not
   embedded streaming or per-agent session ownership.
4. PDF/DOCX: malformed input, compressed archives, bounds, parser failures,
   source ownership, no provider calls; extracted text is not original upload.
5. Matching: exact title terms only, no substring or duplicate inflation.
6. Re-run earlier independent HOLD reproductions (migration, lease recovery,
   schedule quota, MCP shape, native focus) and Rust gates.
7. Verify existing official ChatGPT subscription provider files/lock unchanged;
   do not open live vaults or force login/refresh/revocation.

Use synthetic fixtures and a distinct evidence path. Coordinate unused
ports 8766/8767 before native shared-tool QA; do not stop other people's
processes. A nonprivate live SearXNG query is optional; fixture browser test
must use the already isolated desktop, with no personal data.
Suggested commands:
  cargo fmt --check
  cargo nextest run --locked --offline --lib
  cargo clippy --locked --offline --all-targets -- -D warnings
  npm ci --prefix tools/browser --ignore-scripts
  cargo build --locked --offline
  python3 scripts/qa-shared-tools.py --binary /path/to/independent-binary --out target/dot-shared-acceptance

Return independent PASS/HOLD, full candidate SHA and binary SHA256,
test counts, actual reproduction commands, severity, file/line findings,
evidence paths, and required repairs. Explicitly mark any untested gates.
Do not reuse lead-engineer results as your own. Real ATS and full release
remain HOLD pending separate acceptance. Send the report back to the owner
or place it in your independent QA worktree for reconciliation.
