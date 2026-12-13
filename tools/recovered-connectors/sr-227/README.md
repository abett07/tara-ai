# tara_vanta - T.A.R.A. SR-227 "Vanta" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-227 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). The only wording is Muse's candidate list entry "SR-227 Vanta". This package therefore
> implements an ASSUMED scope: **a read-first connector for the Vanta compliance-automation platform's REST API, using
> OAuth client-credentials supplied through a token provider.** Read: frameworks and their progress (SOC 2, ISO 27001, ...),
> controls, tests with pass/fail, failing-test details (the flagged resources), vulnerabilities with SLA due dates,
> people and device compliance status, vendors, documents, audits and evidence requests. A "compliance posture digest"
> helper summarizes failing tests, overdue vulnerabilities and upcoming due items. Writes are local drafts applied only
> after approval, and only two kinds exist: upload one evidence file to a document (from an allow-listed local
> directory, size-capped) and add a comment to a document or test. **There is no delete, no user or offboarding action
> and no test deactivation anywhere in the code.** Muse: please map this to the real SR-227 text and tell us what to
> change (for example: which Vanta products/regions, read-only only, ticket or Slack hand-off for failing tests, which
> approval UI). No other requirement IDs are claimed.

> **ENDPOINTS, SCOPES AND FIELD NAMES ARE ASSUMPTIONS TO VERIFY.** Every URL path, query parameter, OAuth scope name,
> pagination shape and response field in this package was written from memory of Vanta's public API reference and was
> never checked against live docs or a live tenant. They all live in two places: scopes.py (endpoint table, token URL,
> scope names) and norm.py (field names, several spellings tried). Verify them against developer.vanta.com first. In
> particular check: the token URL and client-credentials body, the scope names, the evidence-request and comment
> endpoints (they may not exist in the public API), the multipart upload field name, and the test status values.

Stdlib-only core (Python >= 3.9). **No telemetry. No live call to Vanta or any service was ever made**: every test uses
a fake transport, temp dirs and fake tokens (a test patches sockets to prove the flows open none).

## Where data leaves the device (privacy)

* Reads send your OAuth credentials to api.vanta.com only (fixed host, https, no redirects) and bring tenant data back.
  Results stay local; nothing is forwarded anywhere by this package.
* **Evidence upload sends the file's content to Vanta (a cloud service).** Comments are stored in Vanta and may be
  visible to teammates and auditors. Both drafts carry data_leaves_device=true and a warning.
* People e-mail addresses are left out of results unless include_people_email=True. The digest never includes them.
* Client id/secret are read from env vars or 0600 files only at the moment of use; the access token is cached in memory
  until just before expiry. This package never writes files to disk; it only reads the evidence file you point it at.

## Safety model (enforced in code, and tested)

* **Two switches, both off.** enabled (reads + local drafts) and writes_enabled (approved writes). Each must be the literal True.
* **Allow-lists start empty.** upload_dirs is empty by default, so every upload is refused until you list directories.
  granted_scopes is empty by default, so every call is refused until you declare what the OAuth app really has.
* **Least privilege token.** client_credentials_provider requests only the read scope unless you pass the write scope.
* **Every write is a local draft first** (vanta_draft_upload_document / vanta_draft_comment): exact payload plus a SHA-256.
  Upload drafts store the file name, size and SHA-256 (never the content). vanta_apply_draft is the only code that can POST
  (a test scans the source). One draft = one action (upload_document, comment_on_document, comment_on_test).
* **Approval.** The approver must return the literal True. Reference ApprovalGate tokens are bound to draft id + content hash
  + action, last 600 s, are single use, and a mismatching attempt does not consume them. The draft is re-hashed before apply.
* **Order of checks at apply:** enabled -> writes_enabled -> OAuth write scope -> file re-read and compared (path, size,
  SHA-256) -> approver -> file re-read and compared again (guards against a swap after approval) -> exactly one request.
* **Uncertain outcomes are never retried.** Only a 429 is retried (honoring Retry-After, bounded). A 5xx or network error
  during a write marks the draft "unknown"; a 4xx marks it "failed" (a retry needs a NEW approval).
* **Evidence files:** absolute normalized path, no symlink anywhere, inside an allow-listed directory, regular non-hidden
  file, plain name, extension from a fixed list (pdf, png, jpg, txt, csv, json, md, doc/docx, xls/xlsx), 0 < size <= cap
  (default 5 MiB, ceiling 20 MiB), opened with O_NOFOLLOW. No executables, keys or archives.
* **Fixed endpoint table, no redirects.** Host api.vanta.com only; method + path shape + query names must match. Only GET
  and POST exist; DELETE/PUT/PATCH are not in the table and not in the source.
* **Untrusted content.** Every result is wrapped {untrusted: true, notice}. Text from the tenant (test names, vulnerability
  descriptions, vendor and document titles, evidence requests) is sanitized (control, zero-width, bidi and Unicode-tag
  characters removed), truncated, and scanned for advisory injection_hints. Reading can never write.
* **Redaction.** Tokens, client ids/secrets, approval tokens and e-mail addresses are redacted in errors and logs; debug logs
  carry endpoint names only.

## Tools (26, in build_tool_registry)

Read (no side effects): vanta_info, vanta_list_frameworks, vanta_get_framework, vanta_list_framework_controls,
vanta_list_controls, vanta_get_control, vanta_list_control_tests, vanta_list_tests (status passing/failing/...),
vanta_get_test, vanta_list_test_entities (failing-test details), vanta_list_vulnerabilities (severity, overdue_only,
due_within_days), vanta_list_people, vanta_list_computers, vanta_list_vendors, vanta_list_documents, vanta_get_document,
vanta_list_document_uploads, vanta_list_audits, vanta_list_evidence_requests, vanta_posture_digest.
Local drafts: vanta_draft_upload_document, vanta_draft_comment, vanta_list_drafts, vanta_show_draft, vanta_discard_draft.
Write (the only one): vanta_apply_draft.

## Posture digest

vanta_posture_digest(due_within_days=14, max_pages=3) returns failing tests, overdue vulnerabilities (oldest first, days
overdue), vulnerabilities due soon, documents and evidence requests (up to 3 audits) due within the window or overdue, and
heuristic counts of people with open tasks and devices with a failed check. Each section is fetched on its own: a refused
section (scope, plan, 404, rate limit) is listed in sections_unavailable and the rest is still returned. Auth errors are not
swallowed. complete=false means more pages existed than max_pages.

## Wiring into T.A.R.A.

~~~python
from tara_vanta import (VantaConfig, create_vanta, client_credentials_provider, env_secret, ApprovalGate)
prov = client_credentials_provider(env_secret("TARA_VANTA_CLIENT_ID"), env_secret("TARA_VANTA_CLIENT_SECRET"))
cfg = VantaConfig(enabled=True, token_provider=prov, granted_scopes=["vanta-api.all:read"])   # reads only
v = create_vanta(cfg)
v.registry            # dict of tool specs; call_tool(v.registry, name, args) maps errors to {"isError": ...}
~~~

For writes also request the write scope, set writes_enabled=True, upload_dirs=[...] and give an approver backed by a real
UI that shows draft.preview() and only then calls ApprovalGate.grant(). register_with_routines(v.registry, g2_registry)
adapts the tools to the G2 routines engine (nothing is marked idempotent).

## Tests

python3 -m unittest discover -s tests -t .   (also run under python3 -W error). All mocked; fake tokens only.

## Open issues

* Unverified against Vanta (see the ASSUMPTION box): paths, scopes, token flow, pagination, field names, status values, the
  comment and evidence-request endpoints, multipart upload shape, rate limits. Expect to adjust scopes.py and norm.py.
* No OAuth app registration flow and no approval UI are included; drafts and the token cache live in memory only.
* Digest heuristics for people/devices depend on assumed field names. Vulnerability lists are assumed to hold open items.
* Reading all vulnerabilities is bounded by max_pages; very large tenants need paging by the caller.
* Not wired to G2 or M3 yet. Vanta read results could feed a daily digest routine; Slack/ticket hand-off is out of scope.
* Prompt-injection filtering is heuristic; the real protection is that read tools cannot write.
