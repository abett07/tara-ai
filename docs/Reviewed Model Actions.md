# Reviewed model actions — implementation and browser security gate

Base: f6e7734 (tested tools checkpoint 79778b4). Branch: feat/reviewed-model-actions. No other agent worktree changed. Release HOLD.

## Implemented user journey

- In a saved workspace, /suggest-actions followed by a task creates a reasoning proposal with the exact typed-action contract, chosen provider and current Soul/memory/personal-context snapshot. The user reviews it before inference. No native provider tool-calling capability or hosted ChatGPT tools are granted.
- The model can return a strict JSON action envelope containing zero to four suggestions from the allowlisted local operations (note, checklist, read-library, read-web, open-web, open-app, mcp-list). No shell, model-specified execution authority, delegation, direct arbitrary MCP call, or arbitrary resource access. Invalid output is rejected, and an empty array is a valid abstention.
- Successful reasoning output alone does nothing. The explicit Review suggested actions control verifies current persisted ownership, approved request, exact current context and registered operations. One SQLite transaction creates individually awaiting-approval child runs and links them to the originating reasoning result. Any invalid action or unavailable owned resource rolls back the entire batch. Repeated review cannot duplicate a batch; restart preserves state. Each child must separately pass the existing approval/claim checks. Regular chat and ordinary reasoning outputs do not get parsed into actions.
- For MCP, first complete an explicitly approved /mcp-list operation in the same agent/conversation. Use /suggest-mcp DISCOVERY_ID TOOL_NAMES TASK (comma-separated names or * for the bounded returned page). The completed catalog result and selected exact definitions form part of the reviewed inference prompt. Sending this prompt to the selected model is itself a reviewed data transfer. Only listed tools can be proposed; the model supplies name and arguments, not endpoint. At conversion the client reconstructs the exact original reviewed prompt. At execution the child includes the exact selected definition and re-lists the current server tools before sending tools/call. Changed, duplicate or missing definition aborts the call. A matching definition is not proof of server identity or correct implementation. The server remains explicitly trusted; full JSON Schema validation, catalog pagination and authenticated/server-specific registration remain future work. Manually authored existing MCP calls still use their original explicitly approved trusted-server path; definition pinning is guaranteed for the suggestion path.
- Additive v11 component tables model_action_requests and model_action_children preserve lineage and replay protection. Existing runs/approval digests unchanged. Workspace readiness check includes both tables; no schema version downgrade or shared database migration was performed on the real workspace.
- The existing Activity panel renders review controls. A completed MCP discovery in the current conversation has a Suggest MCP actions shortcut that prepares a draft, never sends it.

## Native and automated evidence

Exact native binary SHA256: 6254070f33feb4d789341b37dcd59a364dc48b4925f1a01198900eb3ccbdd112.

135/135 offline Nextest cases passed (2 explicitly owner-attended live tests skipped), strict all-target Clippy, formatting, Rune pin agreement and isolated native build passed. Added seven tests covering invalid/unregistered output, catalog endpoint/name restrictions, atomic ownership and replay prevention, rollback on invalid second action, changed context, durable abstention, and a real loopback definition comparison before tool dispatch.

scripts/qa-suggestions.py ran successfully on the final native binary: real synthetic HTTP provider and MCP fixture; no request before parent approval; no child before explicit review; per-action approve/deny; invalid shell suggestion rejected; exact definition/endpoint and arguments; changed definition produces unknown without a tools/call request; restart does not replay. SQLite integrity and foreign keys passed; no credential vault created. Evidence in ignored target/suggestion-qa/{tests-v3.log,clippy-v3.log,native-build-v3.log,final-binary.sha256,native-suggestions-final.log}. No live ChatGPT action, external desktop launch, production credential access, fresh coverage/mutation measurement or independent Dot verdict. No model-quality guarantee from deterministic synthetic outputs.

## Browser isolation feasibility — fail closed

A basic Bubblewrap user/network namespace probe succeeded. The installed Chromium snap binary could not run under the separate outer user/pid/network namespace with the normal setuid helper (exit 134, helper configuration error). Chromium's documented namespace alternative also aborted with "No usable sandbox" (exit 134). No --no-sandbox, global AppArmor/sysctl change, privileged helper installation, signed-in browser connection, user home mount or network access was used. Reproducible fixed synthetic diagnostic: scripts/qa-browser-isolation.sh. Diagnostic is not production browser control.

Primary references:
- https://chromium.googlesource.com/chromium/src/+/main/sandbox/linux/README.md
- https://playwright.dev/mcp/configuration/options
Playwright's allowed-origin and file-access options are not security boundaries; they do not constrain redirects. Do not rely on them as the sole egress or filesystem control.

Production browser worker acceptance requires a verified sandboxed runtime, a separate disposable profile and no personal browser cookies, bounded typed navigation/inspect/click/type actions, explicit destination/action review, per-agent session isolation, actual restricted network egress including subresources and redirects, no host credential/filesystem/socket access, bounded result/timeout/cancellation, and failure/recovery tests. Actual interactive browser and desktop control are blocked pending this runtime and policy work. Do not present the existing public HTTP reader or system launcher as interactive automation.

## Remaining roadmap

Adaptive planning with validated dependencies and results, event triggers and persistent execution worker, parallel recipient execution and collaboration, specialized real adapters, and final integrated independent acceptance remain open. Existing scheduler and starter plans retain their earlier limited scope. Avatars remain deferred. Original 262 requirements are preserved. See [[Authorized Tools and Scheduling]] and [[Parallel Development Handoff]].
