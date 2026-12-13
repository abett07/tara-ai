# tara_agentmail - T.A.R.A. SR-105 "Agent email" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-105 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). The only wording is Muse's candidate list entry "SR-105 Agent email". This package therefore
> implements an ASSUMED scope: **T.A.R.A.'s own dedicated mailbox - a separate address the agent owns, not the user's
> personal inbox.** It polls that mailbox over IMAP (imaplib, TLS only, read-only), parses each message with the stdlib
> email package into a clean, sanitized, untrusted model, deduplicates by Message-ID in a local SQLite store, and sends
> mail over SMTP (smtplib, implicit TLS or STARTTLS only) only as an approval-gated draft with exact To/Cc/Subject/Body, a
> recipient allow-list, send quotas, and NO auto-replies or out-of-office responses. Attachments are saved only into a capped
> directory and never opened. Muse: please map this to the real SR-105 text and tell us what to change (for example: which
> provider/address, OAuth instead of an app password, IMAP IDLE, HTML or attachments on outgoing mail, reply-all, labels or
> folders, how the approval UI looks). No other requirement IDs are claimed.

Stdlib-only core (Python >= 3.9). **No telemetry. No live call to any mail server or account was ever made**: every test uses
fake IMAP/SMTP classes, temp dirs and fake credentials, and a test patches sockets to prove the flows open none.

## Safety model (enforced in code, and tested)

* **Two switches, both off, each must be the literal True.** enabled = polling (read-only), local drafts, local store;
  writes_enabled = approved SMTP sends. The credential provider, approver and every allow-list start empty.
* **Reading can never change the mailbox.** IMAP is wrapped so only UID SEARCH and UID FETCH (RFC822.SIZE, BODY.PEEK[]) can be
  issued, on a folder opened with EXAMINE (readonly). There is no STORE/COPY/MOVE/EXPUNGE/DELETE/APPEND anywhere (a test scans the
  source). BODY.PEEK does not set the Seen flag.
* **TLS only, never downgraded.** IMAP over implicit TLS (default 993). SMTP over implicit TLS (465) or STARTTLS (587); if the
  server lacks STARTTLS the send is refused and login never happens on a plain channel. The SSL context must verify certificates
  and host names (an unverified context is refused). Host names come only from config, never from mail content. No redirects exist.
* **Credentials** only via an env var pair (TARA_AGENTMAIL_USER / _PASSWORD), a chmod-600 file (user= and password= lines; group/other
  readable files are refused), or a callable you pass. Never logged, never in errors (redacted), config repr hides the provider.
* **Every outgoing mail is a local draft first**: exact From (the agent address), To, Cc, Subject, plain-text Body and, for replies,
  In-Reply-To/References, plus the SHA-256 of that content. No Bcc, no attachments, no HTML, no extra headers. Subject/recipients with
  line breaks are rejected; bodies with control, zero-width or bidirectional characters are rejected.
* **Only agentmail_apply_draft can send.** Order: enabled -> writes_enabled -> draft intact (re-hashed) -> recipient allow-list
  (re-checked) -> quotas -> approver returns the literal True for THIS draft id + hash + action -> send logged -> ONE SMTP transaction.
  Reference ApprovalGate tokens: bound to draft id + hash + action, 600 s, single use, not consumed by a mismatch or by an earlier refusal.
* **Recipient allow-list starts EMPTY** (exact addresses or "@domain"): until you fill it nothing can even be drafted. Sending to the
  agent's own address is refused (loop).
* **Rate limits (local, SQLite):** per hour, per day, per recipient per day (defaults 5 / 20 / 3), minimum poll interval (30 s). A send is
  logged BEFORE the SMTP call so an unknown outcome still counts. (IMAP/SMTP have no 429; these are local quotas with retry_after.)
* **No auto-replies, no out-of-office.** There is no code path that answers a message by itself. Reply drafts are refused for automated
  mail (Auto-Submitted, Precedence bulk/junk, List-*, null Return-Path, no-reply senders, out-of-office subjects), and a reply is only a
  draft that a human approves. The reply body is exactly what the caller supplies; the original is not quoted back.
* **No auto-retry of uncertain sends.** A certain refusal (recipient/sender refused, 4xx/5xx reply) marks the draft "failed": a NEW
  approval is needed to try again. A break after the data may have been sent marks it "unknown": never retried, the user must check.
  Only reads (IMAP connect/fetch) retry, with backoff, on transient network errors; TLS and login errors never retry.
* **Inbound content is ALWAYS untrusted data.** MIME parsed with caps (message size, 60 parts, depth 12, body chars); text/plain preferred,
  else HTML -> text (script/style/hidden/comments dropped, link targets removed, only host names kept); control, zero-width, bidi and
  Unicode-tag characters removed; headers one-lined and validated; forwarded message/rfc822 parts are opaque attachments (their inner text is
  never parsed as the body). Every tool result is wrapped {untrusted: true, notice}. Heuristic injection_hints and an "automated" flag are
  advisory metadata only. The real control: reading mail has no write path, and sending needs a human-approved draft.
* **Authentication-Results** is passed through as advisory text only. From addresses are forgeable; trusted_senders only sets a
  known_sender label and never grants authority. (Verifying instructions is a separate requirement.)
* **Attachments** are only described during polling. mail_save_attachment (needs download_dir) re-fetches, checks per-file, directory byte and
  file-count caps, writes <sha256-prefix>_<sanitized-name>.att with O_EXCL | O_NOFOLLOW, mode 0600, in a 0700 directory that must not be a
  symlink, and never opens, scans, sniffs or executes it.
* **Local store** (SQLite, mode 0600): SHA-256 hashes of Message-IDs, IMAP position, timestamps, hashed recipients for quotas. No
  addresses, subjects or bodies (a test greps the file). Retention: agentmail_purge deletes rows and saved attachments older than
  retention_days (default 30); a row cap trims the oldest rows.

## Where data leaves the device (privacy)

* Mail you poll stays on the machine, but the mailbox itself is hosted by whoever runs your agent address (an e-mail provider or your own
  server). Choose a provider you trust; a self-hosted server on your own network keeps everything local.
* Outgoing mail is sent through the SMTP server you configure and then travels the normal e-mail network to the recipients (e-mail is not
  end-to-end encrypted). Only allow-listed recipients, only after approval.
* Nothing is sent to any other service: no analytics, no cloud processing, no telemetry. Passwords never leave except in the TLS login to
  your own IMAP/SMTP host.

## Plugging other modules in (InboundConsumer)

Sibling modules (for example SR-106 forwarded mail, SR-107 verified instructions, SR-108 threads) can plug in without this package
importing them. Subclass tara_agentmail.InboundConsumer (name, accepts(message), handle(message)) and call agentmail.add_consumer(c).
Each NEW message arrives as a read-only InboundMessage (sanitized, untrusted=True; fields: uid, uidvalidity, dedupe_key, message_id,
from_address, from_name, reply_to, to, cc, subject, date, in_reply_to, references, body_text, body_truncated, body_source,
link_hosts, injection_hints, attachments (metadata), automated, automated_reasons, known_sender, authentication_results, size).
A consumer has no handle to IMAP, SMTP or drafts; a failing consumer is isolated (only the exception type is reported). The matching
inbound-producing protocol is InboundSource.poll(limit). You can also call parse_message(raw_bytes) yourself.

## Tools (12, via build_tool_registry; only agentmail_apply_draft has write=True)

Read: agentmail_info, mail_poll, mail_get_message. Local: mail_save_attachment, mail_draft_new, mail_draft_reply, agentmail_list_drafts,
agentmail_show_draft, agentmail_discard_draft, agentmail_store_status, agentmail_purge. Write: agentmail_apply_draft.
G2 adapter: register_with_routines(registry, routines_registry, permanent_error=PermanentError). Nothing is registered as idempotent.

## Quick start (nothing runs until you opt in)

    from tara_agentmail import AgentMailConfig, ApprovalGate, create_agentmail
    cfg = AgentMailConfig.from_env()      # TARA_AGENTMAIL_ENABLED=1 ... see config.py; or build it explicitly
    am = create_agentmail(cfg)
    am.poll()                             # new mail, wrapped as untrusted data
    d = am.mail.mail_draft_new(["alice@example.test"], "Subject", "Body")
    # show d["payload"] to the user; their UI calls gate.grant(draft_id, payload_sha256, action) and passes the token:
    am.drafts.agentmail_apply_draft(d["draft_id"], token)

Run the tests: python3 -m unittest discover -s tests -t .   (also python3 -W error -m unittest discover -s tests -t .)

## Open issues

* Never run against a live mail server: IMAP/SMTP behaviour (UIDVALIDITY via imaplib.response, the N:* search quirk, STARTTLS) is from the
  RFCs and the stdlib docs, exercised only through fakes.
* App-password / LOGIN only; no OAuth2 (XOAUTH2) flow, so providers that require OAuth are not supported yet.
* No IMAP IDLE (polling only), one folder (name limited to letters, digits, . _ / -), no folder discovery, no server-side flags/labels (by design: read-only).
* Outgoing mail is plain text, no attachments, no reply-all, no Bcc, no signatures.
* No approval UI and no persistence of drafts (in memory); not wired into G2 routines or M3 Composio (M3 may overlap for Gmail/Outlook:
  decide which module owns which mailbox).
* Heuristics (injection hints, automated-mail detection) are advisory and incomplete; auto-reply loop protection also relies on
  the allow-list and quotas.
* Dedupe by Message-ID hash is at-most-once: a crash between marking and handling can drop a message for consumers (re-read it with
  mail_get_message). A sender can reuse a Message-ID to hide a second mail; the dedupe_key fallback covers only messages without one.
* Quotas are local and per process store; two processes sharing one SQLite file share the counts, separate stores do not.
