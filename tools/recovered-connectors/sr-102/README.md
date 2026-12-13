# tara_imessage - T.A.R.A. SR-102 "iMessage" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-102 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable and no mailbox message defined it). The only wording is the title "SR-102 iMessage". This
> package therefore implements an ASSUMED scope: **a Mac relay + Linux client that lets T.A.R.A. read and (with approval)
> send iMessages**. Muse: please map this to the real SR-102 text and tell us what to change. No other requirement IDs are
> claimed.

## The constraint that shapes everything

**Apple has no official iMessage API, and iMessage only works on a Mac signed into Messages.** The user's machines are a
Linux laptop, a Raspberry Pi and an Android phone (Samsung S23 Ultra), none of which can talk to iMessage. So the design
needs a **Mac relay**: a small agent on a Mac the user owns that is reachable only over Tailscale. **This is unofficial**:
it reads Apple's private database schema and drives Messages.app by AppleScript, so **any macOS update may break it**
(schema or scripting-dictionary changes). **Nothing here was ever run on a Mac**: no Mac was available, so the AppleScript,
the chat.db schema subset and the attributedBody format are from memory and UNVERIFIED. If the user has no Mac, SR-102
cannot be met by software alone.

## Architecture

    Linux laptop / Pi (T.A.R.A.)                       Mac (signed into Messages)
    IMessageTools -> RelayClient  --Tailscale/WireGuard-->  RelayService (server.py, bound to Tailscale IP only)
      allow-list, drafts, approval,    bearer token            allow-list, rate limits, replay check
      rate limits, untrusted wrap                              ChatDB: read-only COPY of chat.db
                                                               osascript: fixed script, argv data

* **Read side (Mac):** `ChatDB` copies chat.db (and -wal / -shm) into a private 0700 temp dir and opens the COPY with sqlite
  URI mode=ro + query_only. The live database is never opened by sqlite, so Messages.app is never locked or modified.
  The copy refreshes after snapshot_ttl (15 s) and is deleted on close. Lists chats, recent messages (paged) and searches
  (a bounded scan of the newest scan_limit messages). Tapbacks/reactions are hidden. Dates (ns or s since 2001) are
  converted. `attributedBody` (newer macOS leaves message.text NULL) is decoded best-effort; failure returns empty text, never
  an exception.
* **Send side (Mac):** `applescript.build_send_argv` runs a FIXED AppleScript (9 lines, constant) through
  `osascript -e ... H:<handle> T:<text>` (subprocess list, no shell, no stdin, minimal env, 20 s timeout). The recipient
  and text are **argv data read with item N of argv - never interpolated into script text**, so there is nothing to
  escape and nothing to inject. The 'H:'/'T:' tag stops an argument from ever looking like an osascript option.
  `escape_applescript_string` exists only to render an audit copy of the call for the approval screen. iMessage service only:
  **no SMS fallback** (a recipient without iMessage fails instead of getting an SMS).
* **Client (Linux):** `RelayClient` (allow-listed paths only, no redirects, no proxies, bearer token from a provider) and
  `IMessageTools` (policy layer) plus a tool registry.

## Safety model

1. **Off by default.** enabled, writes_enabled and read_all_chats must be literally True; sending needs writes_enabled on
   BOTH the client and the relay. The relay refuses everything unless a token of 24+ characters is configured.
2. **Tailscale only.** RelayConfig.bind_host must be loopback or a Tailscale address (100.64.0.0/10, fd7a:115c:a1e0::/48);
   0.0.0.0, LAN/public addresses and host names are refused (also in server.serve). The client accepts only a Tailscale
   address, a .ts.net name or loopback in relay_url. Do not use port-forwarding or Tailscale Funnel.
3. **Bearer token** from an env var or a chmod-600 file (file_provider refuses symlinks, group/other-readable files and
   files owned by someone else). Constant-time compare; failed-auth throttle (10/min); never logged, never echoed; redaction
   of tokens, approval tokens, phone numbers and e-mails in logs and errors.
4. **Recipient allow-list** (normalised E.164 phone with explicit +country code, or e-mail), checked at draft time, at apply
   time on the client AND again on the relay. Empty = nobody. Group chats cannot be sent to.
5. **Read allow-list:** a chat is visible only if EVERY participant is allow-listed (unless read_all_chats=True is set
   deliberately). Hidden chats look like 404, and search never returns them.
6. **Every send is a local draft** (exact recipient + text + audit rendering) applied only if the approver returns literal
   True. The reference ApprovalGate tokens are bound to draft id + content hash + action, expire after 600 s, are
   single-use, and are not consumed by a mismatching attempt. The model never sees grant().
7. **Relay-side checks even for a valid client:** the body must carry draft_sha256 = SHA-256(recipient + text) which the relay
   recomputes; a single-use request_id (replay -> 409) and a timestamp window (600 s past, 60 s future); normalised text only.
8. **Rate limits:** per minute, per recipient per day, per day (defaults 3 / 10 / 50) on both sides; request limit on the relay.
9. **Uncertain writes are never auto-retried:** timeout / network error / 5xx = draft state "unknown" (look at Messages on the
   Mac before creating a new draft). A clean osascript failure = "failed" (retry needs a NEW approval and request_id).
   Only a 429 (not processed) is retried. **A successful hand-over does not confirm delivery** (no read-back).
10. **Untrusted content:** all message text is wrapped as untrusted data with a do-not-follow-instructions notice, invisible /
    bidi characters stripped on both sides, sizes capped; the client re-cleans whatever the relay returns.
11. **Privacy:** no telemetry, no cloud. Message text travels only Mac -> your Tailscale network -> your host. The snapshot dir
    briefly holds the whole database in clear text (use tmpfs/encrypted storage via snapshot_dir if that matters).

## Setup on the Mac (not done, not tested)

1. Install Python 3 and this package. Sign into Messages. Join the Mac to the tailnet.
2. **Grant Full Disk Access** (System Settings > Privacy & Security) to the app that runs the relay (Terminal/launchd
   wrapper); otherwise reading ~/Library/Messages/chat.db fails with a permission error. Sending needs the Automation
   permission for controlling Messages (a prompt appears on first use).
3. Put a random 32+ character token in a chmod-600 file; set TARA_IMESSAGE_RELAY_TOKEN_FILE.
4. Environment: TARA_IMESSAGE_ENABLED=1, TARA_IMESSAGE_BIND=<mac tailscale ip>, TARA_IMESSAGE_ALLOWED=+1555...,bob@example.com
   (add TARA_IMESSAGE_WRITES=1 only when you want sending). Run python3 -m tara_imessage.

## Wiring into T.A.R.A. (Linux)

    cfg = ClientConfig.from_env()   # TARA_IMESSAGE_ENABLED/_WRITES/_RELAY_URL/_ALLOWED + token source
    cfg.approver = my_ui_approver   # human-facing; returns literal True only after showing recipient + text
    tools = IMessageTools(cfg)
    registry = build_tool_registry(tools)   # imessage_* tools; call_tool(registry, name, args)

## Tests

218 mocked unittest tests (python3 -W error -m unittest discover -s tests -t .): fixture sqlite chat.db with a schema subset
(WAL case, missing columns/tables, attributedBody-only rows), a fake osascript runner (osascript is never executed; the real
runner is tested only with subprocess mocked), injection payloads, approval/replay/rate-limit paths, loopback-only HTTP
tests (127.0.0.1, fake runner) and a test proving the full flow spawns no process and opens no socket. No real Messages
database, no Mac, no network, fake tokens only.

## Open issues / unverified

* Real SR-102 text. Whether Muse wants SMS fallback, group chats, attachments, tapback, or push of incoming messages.
* UNVERIFIED on macOS: the AppleScript (buddy/service lookup, `1st service whose service type = iMessage`), chat.db schema
  subset, ns-vs-s dates, the attributedBody typedstream layout, WAL copy behaviour, osascript argv handling.
* macOS updates can break any of it; macOS may restrict Messages automation further. Apple's terms do not offer an API.
* No read-back confirmation of delivery; search covers only the newest scan_limit messages and not attachments.
* A stolen bearer token can still send to allow-listed recipients within rate limits (and read allow-listed chats):
  mitigation is Tailscale ACLs, a short-lived writes_enabled window, and the relay allow-list. No relay-side human approval.
* Reference ApprovalGate only; no approver UI; no G2 (routines) wiring; no TLS inside the tailnet (WireGuard encrypts);
  in-memory drafts and rate limits (lost on restart); the snapshot copy is clear text while it exists.
* Estimates (labelled as such): about 1-2 days to verify on a real Mac and fix schema/AppleScript drift (ESTIMATE).
