# Public source records — 2026-12-11

Development base feb8a54, branch feat/source-records. Shared ingestion slice for Job Buddy and future Scout adapters. Muse's completed baseline audit and implementation briefs guide this work; no repeat Muse assignment. See [[Independent Audit Reconciliation]].

## User journey and permission boundaries

In a saved workspace, send /jobs greenhouse BOARD, /jobs lever BOARD, or /jobs lever-eu BOARD. The fixed adapter constructs a canonical HTTPS JSON endpoint from a bounded board token; user must approve the exact read. Existing public HTTPS reader pins public IPv4 DNS results, denies redirects and credential/proxy use, and bounds the text response. No external call before approval, no model-generated application submission or new permissions.

In Activity, successful approved retrieval for a supported canonical source has Save job records. Explicit local save rechecks the exact persisted completed run, owner, approval receipt, destination and result prefix; parses a bounded JSON batch; then stores records, observations, source hashes and an audit event in one transaction. Malformed or oversized batches fail as a whole. A saved batch cannot be imported twice. Board tokens are source identifiers, not verified employer names. All returned text and URLs remain data, not executable instructions.

Library Files shows agent-owned job snapshots, location, listing URL, source URL, source run, retrieval and save UTC times, search and 20-item pages. No auto transmission to a model or agent, no click-to-submit. Source record identity is (owner, kind, adapter, board, external ID). Repeated listings retain a stable record ID and append a distinct observation per retrieval. Latest observation uses the monotonic completed-event sequence (not proposal ID or wall-clock time). This also handles equal timestamps, reverse approval/completion order and an older batch saved later. No fuzzy/cross-source merge or automatic expiry. An empty board is valid; saved observations are historical, not guaranteed live availability.

Limits: existing public reader 256 KiB; 200 listings per batch, 2,000 owned records, 10,000 observations, 2,000 batches per agent. Explicitly rejects over-limit sources; no pagination, background refresh, 6-hour cache or unsave/delete control yet. Additive v11 tables source_batches, source_records and source_observations with foreign keys and unique identities. Tests use new disposable databases, no migration of the actual user workspace. No new dependencies.

## Review and acceptance

Codex CLI 0.177.1 was available and signed in. Owner authorized code review. Ran official codex review --uncommitted under read-only sandbox and no approval escalation. It independently reproduced a P2 ordering defect: completion timestamps have one-second resolution and proposal IDs do not encode completion order. Repaired by persisting the completed event sequence and selecting latest by sequence. Added deterministic regression with equal timestamps, lower ID finishing last and reversed save order. Advisory review is not independent release acceptance.

143/143 offline Nextest tests passed, two owner-attended live tests skipped. Strict all-target Clippy, formatting, Rune pins and locked offline isolated native build passed. Tests include source constraints, invalid payload rollback, ownership, duplicate batches, stable IDs/observations/restart, and old/new order, including the Codex finding.

Native acceptance is opt-in via scripts/qa-records.py and uses only public unauthenticated boards and a disposable workspace. The Greenhouse khanacademy board yielded six listings during this test; the Lever signal board yielded zero listings (valid empty-board response; nonempty Lever parsing is covered by a synthetic test). No applications submitted, login or credential access. Earlier debug builds showed long startup I/O; performance remains unqualified.

Final isolated binary SHA256: 58bf61a16bcea8d4df6dd79efd4e064fb8ee3183cc2462c865fcfe577879d4ec. Evidence directory target/records-qa (ignored): codex-review.log, final-tests.log, final-clippy.log, native-build-final.log, final-binary.sha256, native-records-final.log and native-records-final/records.png. Codex review is of pre-fix changes; no fresh independent Dot verdict claimed.

## Next implementation gate

Connect the existing Job Buddy lifecycle to versioned candidate/resume and application records and native contextual surfaces. Continue shared record adapters/normalized entities for Scout, cache/refresh, explicit record removal, and reviewed extraction. Existing job lifecycle tests do not prove durable ATS form detection, autofill, resume upload or external submission. Browser runtime and independent release acceptance remain HOLD. See Muse's implementation briefs (P0.2 then Job Buddy durable profile/application wiring); source requirements and checkboxes unchanged.

Follow-up: the local candidate/resume/draft preparation slice has been implemented on a descendant branch. See [[Job Preparation]]; full lifecycle/ATS gates remain open.
