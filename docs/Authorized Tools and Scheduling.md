# Authorized tools, scheduling and delegation

Development branch: feat/authorized-tools, based on integrated commit 351b727.
Release status: HOLD pending independent acceptance and remaining capability gates.

## Implemented contract

- Typed, user-originated operations use the existing durable approval receipt, owning-agent check, immutable payload and claim protocol. Model responses are data, not authority. Demo and temporary workspaces cannot dispatch tools. Unknown external outcomes are not automatically replayed.
- Imported text read: review ID, name, content hash and owner of an explicitly selected Library snapshot. Revalidate at execution; reject changed/missing or cross-agent records. This is not arbitrary directory access. Export completed results via a separate explicit save picker, create-new only, without overwriting existing files/symlinks. A failed export may leave a newly created incomplete file.
- Website reading: one reviewed public DNS-name HTTPS URL on port 443; resolve and pin supported public IPv4 addresses, reject nonpublic addresses, credentials and fragments. No redirect, cookie, proxy or authentication. Bounded 256 KiB UTF-8 text/HTML/JSON and 25-second timeout. HTML is untrusted text, never rendered or executed. No search, authenticated browsing or interactive form automation.
- Launch website or allowlisted GNOME desktop application (calculator, editor, files): fixed executable and sanitized environment, no arbitrary shell. A completed launch records process creation, not website load or successful interaction. Actual desktop launch in the user's session is not independently tested.
- MCP: trusted, separately provisioned IPv4 loopback server with explicit port and /mcp path. Restricted Streamable HTTP protocol version 2025-11-25, initialize/initialized, tools/list (one page), tools/call, session header, bounded JSON/SSE and matching JSON-RPC ID. No callbacks, stdio, hosted connectors, credential passing, server installation or automatic tool authority. Server itself is trusted within the same-user boundary; identity/version of server implementation is not pinned.
- One-shot and recurring schedules persist with unique due occurrences, SQLite immediate transactions and restart recovery. Commands /schedule (1–31536000 seconds) and /every (60–31536000 seconds) accept note/checklist/reason. Clock creates awaiting-approval proposals only. Missed intervals coalesce; an outstanding occurrence prevents overlap. Pause/resume/cancel affects future occurrences, not previously created approvals. Deleting a chat cancels pending/paused schedules. GUI ticks about every two seconds, shows schedule history and an active-agent due notice.
- Explicit headless --scheduler-worker [--once] requires STILLROOM_DB_PATH. While running, it creates review proposals even with the GUI closed; it never invokes providers/tools. No installed daemon, webhooks, external triggers or OS notification delivery.
- Delegate reviewed task text to an explicit recipient bot/chat. Source and destination ownership are checked. Parent completes on handoff; recipient receives its own awaiting reasoning proposal and uses its own scoped context. No automatic transfer of source private memory. No parallel or collaborative coordinator, shared team or automated independent reviewer.
- Ordered plans accept the added typed operations, retain goal revision/grant checks, and require step-by-step approval. Failure, unknown outcome and invalid later step prevent progression. Tool results are not instructions.
- Seven editable Goals starters: Job Buddy, Scout, Groovy, Orbit, Xboard, Crusoe and JARVIS. They run existing note/checklist/reason steps. They are not ATS submission, lead/CRM, live workflow service, generative app, analytics synchronization, fine-tuning or voice adapters.

## Migration

SQLite schema v11 transactionally replaces the typed run table and dependent events/approvals/plan steps, preserving existing rows and foreign-key integrity. Schedule tables and the immutable approval trigger participate in component readiness checks. Current-schema startup performs reads rather than unconditional writer transactions. No downgrade path is advertised; back up the selected database before upgrading. Existing integrated live workspace was not opened or migrated for these tests.

## Acceptance evidence

Isolated binary SHA-256: 18c490704ab1f8bf8e01c8679a48dfe7093a928b13d65bdf69909111f4c23de1.

- 128/128 nextest cases passed (two owner-attended live tests skipped). Strict all-target Clippy, locked offline native build, formatting and Rune pin checks passed.
- scripts/qa-tools.py: real synthetic loopback MCP, denied discovery sends nothing, exact approved arguments and session, completed result, truncated SSE remains unknown after restart with no replay. Synthetic save-dialog export does not overwrite. Two independent headless processes compete for a due occurrence while GUI is closed (due time injected into disposable database); one review proposal results. GUI approval, recurring pause/resume/cancel and recipient-side delegation/denial pass. SQLite integrity/FKs pass; no credential vault.
- scripts/qa-public-web.py: opt-in real public GET to example.com, correct source and content. Check PASS line, not merely exit code.
- scripts/qa-workflow-starter.py: native Job Buddy starter, three separate approved steps complete with scripted inference; no ATS interaction.
- Prior execution, personal-context, intelligence and release-hold native journeys passed against the same binary.
- Developer retests of the older independent failure reproductions passed: incomplete SSE/JSON, startup writer contention, orphan approval, narrow drawer/tab and focus restoration. Copied harness schema expectation updated from 10 to 11, missing helper copied, behavioral checks unchanged; original independent reports preserved. Contrast was verified on the earlier integrated baseline, not remeasured on this binary.

Logs and disposable artifacts: target/tool-qa/ (ignored), including final-tests.log, clippy.log, native-tools.log, final-public-web.log, final-workflow-starter.log, final-execution.log, final-personal.log, final-intelligence.log, final-release-hold.log, final-orphan-approval.log and retry-* logs.

To reproduce using a freshly built compatible binary and unique output directories:

```sh
python3 scripts/qa-tools.py --binary /path/to/binary --out target/tool-qa-repeat
python3 scripts/qa-workflow-starter.py --binary /path/to/binary --out target/workflow-qa-repeat
# Optional: makes a public network request, no account data
python3 scripts/qa-public-web.py --binary /path/to/binary --out target/web-qa-repeat
```

## Remaining gates

Full desktop/browser automation and secure file/folder editing, model-selected tool proposal/planning, broader MCP transport/authentication and pagination, installed background service, event triggers and OS notifications, parallel collaboration/independent review, real specialized workflow integrations. Optional avatars stay deferred.

Independent Dot retest of this exact commit is outstanding. Actual OS picker/desktop launch, broader accessibility, new coverage/mutation measurements and performance profiling are outstanding; native debug logs include main-thread IO delays and unkeyed sibling warnings. The integrated baseline live ChatGPT test remains historical evidence; no new live account action was performed, and actual refresh/revocation remains open. No release PASS or full requirements parity claimed.
