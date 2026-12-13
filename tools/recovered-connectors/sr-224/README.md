# tara_salesforce - T.A.R.A. SR-224 "Salesforce"

> **ASSUMPTION - scope not confirmed.** Muse only gave the title "SR-224 Salesforce". The detailed scope below is MY
> assumption, not the real SR-224 text (repo abett07/tara-ai is private and unreadable; no mailbox message defines SR-224).
> Muse: please map this to the real SR-224 text and tell me what to change. I claim no other requirement IDs.
>
> Assumed scope: a READ-FIRST Salesforce REST API connector (OAuth 2.0 web-server flow + PKCE through a token
> provider, configurable instance URL and API version). Read: SOQL queries built with a safe parameter-binding builder
> (no string injection), get Account / Contact / Lead / Opportunity / Task, text search (SOSL). Approval-gated local
> drafts only: create or update a record, log an activity (Task), change an Opportunity stage - each with a field-level
> diff preview. Daily API-limit header tracking and 401 refresh. No bulk delete; deletes are off entirely unless
> explicitly enabled, and even then one record at a time and approval-gated. Pluggable into SR-179 (CRM) as an adapter.

Standalone, stdlib-only core (Python >= 3.9). No telemetry, no analytics, no cloud processing beyond the calls you
authorise to your own Salesforce org. Nothing is on by default. Tests are mocked only: no live Salesforce call was
ever made; all tokens in tests are FAKE.

## Safety model

* **Off by default.** enabled, writes_enabled and allow_delete must each be the literal True.
* **Read-first.** Reads: query, get, search, limits, stages. Every result is wrapped as untrusted data (source +
  notice), invisible/control characters stripped, free text PII-scrubbed (e-mail, phone-like), size-capped.
* **Field allow-lists + PII opt-in.** Only listed fields are ever selected, filtered on, ordered by or returned.
  Email, Phone, addresses, Birthdate, Website... exist only if named in pii_fields, so PII cannot be probed through filters.
  Text search uses NAME fields only (no e-mail/phone existence oracle, unlike a naive full-text search).
* **No raw SOQL.** soql.SoqlBuilder validates every identifier (pattern + allow-list) and turns every value into a typed
  literal (strings escaped per SOQL rules, control characters refused, LIKE wildcards escaped, IN lists capped).
  soql.bind() fills fixed templates with :name placeholders; templates may not contain quotes, backslashes, semicolons
  or comments. SOSL text is escaped (reserved characters) and the scope is NAME FIELDS.
* **Writes = local drafts + approval.** draft_* methods never write; update-style drafts do ONE read to compute the diff.
  apply_draft needs writes_enabled=True, a target on write_allowed_ids (existing records and Task parents), create types
  on create_allowed_objects, writable fields from a fixed list, and an approval: approver(draft_id, approval, preview)
  must return the literal True. The reference ApprovalGate tokens are bound to draft id + content hash + action, expire
  after 600 s, are single use and are not consumed by a mismatching attempt. The preview is a copy; the draft hash is
  re-checked before approval, so an in-process tamper is refused. Allow-lists are re-checked at apply time.
* **Field-level diff** (before/after/changed per field; "before" is untrusted Salesforce data and is cleaned) is part of
  the hashed payload, so the approver approves exactly what they saw.
* **Concurrent change detection.** The draft stores the record's LastModifiedDate; apply re-reads it BEFORE consuming the
  approval (Conflict if changed) and also sends If-Unmodified-Since (ASSUMPTION: honoured by Salesforce; 412 -> Conflict).
* **No auto-retry of uncertain writes.** 5xx / network errors on a write mark the action "unknown": never retried, even with
  a new approval; the user must check Salesforce. A definite failure ("failed") needs a NEW approval. 401 is the only
  retried write failure (request not processed), once, after a token refresh.
* **Deletes.** Off entirely (no endpoint is even allow-listed) unless allow_delete=True AND the type is in
  delete_allowed_objects AND the record is on write_allowed_ids AND writes_enabled AND approval. One record per call;
  there is no bulk, composite, queryAll, Bulk API, tooling, apex, merge or undelete path at all.
* **Endpoint allow-list.** http.classify() permits only: GET query, query/<locator>, search, limits; POST sobjects/<Type>;
  PATCH sobjects/<Type>/<id>; (DELETE sobjects/<Type>/<id> only when allow_delete). Host must equal instance_url;
  redirects are disabled so the Authorization header cannot leave the host.
* **Instance URL** must be https://<host> under .salesforce.com or .force.com (extra suffixes only by explicit config).
  A token issued for another instance is never sent.
* **Secrets.** Tokens come from OAuthTokenProvider (memory), env var, or a chmod-600 regular file (symlinks, group/other
  access, foreign owners refused). Refresh token store: chmod 600, atomic write. Secrets never appear in repr, logs or
  errors (redact() masks Salesforce token shapes, Bearer values, key=value secrets, local approval tokens, e-mails).
* **Daily API limits.** Sforce-Limit-Info (api-usage=used/total) is parsed on every response; below min_api_remaining
  (default 200, an ESTIMATE-style safety margin) further calls are refused with ApiLimitReached. Readings older than 15 min
  are ignored. sf_limits shows the /limits DailyApiRequests numbers. 429/502/503/504 on reads honour Retry-After (max 60 s).

## OAuth 2.0 (web-server flow + PKCE)

oauth.OAuthClient.build_auth_request() returns a URL (S256 challenge, random state, scopes api + refresh_token; "full" is
refused) for the USER to open; no browser is driven. After the redirect, exchange_code(auth, code, state) checks state
(constant time), single use, 600 s expiry, and posts the code_verifier. OAuthTokenProvider caches the access token
(max_age 1800 s, an ESTIMATE), refreshes on demand and after a 401 (provider.refresh()), and stores a rotated refresh token
in a FileRefreshTokenStore. Client secret is optional (PKCE-only apps): pass client_secret_provider.

## Wiring into T.A.R.A.

    from tara_salesforce import *
    prov = OAuthTokenProvider(OAuthClient(CLIENT_ID, REDIRECT, urllib_transport), store=FileRefreshTokenStore(PATH))
    cfg = SalesforceConfig(enabled=True, instance_url="https://acme.my.salesforce.com", token_provider=prov,
                           approver=my_approver_ui, write_allowed_ids={"Opportunity": ["006..."]})
    tools = SalesforceTools(cfg, SalesforceProvider(SalesforceHTTP(cfg)))
    registry = build_tool_registry(tools)          # sf_* tool specs; call_tool(registry, name, args)

SR-179: crm_compat.CrmCompatProvider(SalesforceProvider(http), cfg) has the same method names/signatures as
tara_crm.CrmProvider (search/get/list/related/pipelines/apply; canonical HubSpot field names mapped to Salesforce;
contact->Contact, company->Account, deal->Opportunity, note->Task). tara_crm is not imported or modified.

## Open issues (honest list)

1. Real SR-224 text unknown - everything above is an ASSUMPTION.
2. Endpoint paths, payload shapes, Sforce-Limit-Info format, If-Unmodified-Since and OAuth parameters are from memory of
   Salesforce docs and UNVERIFIED live (no live call allowed). Default api_version 60.0 is an assumption.
3. No approver UI (ApprovalGate.grant must be called by a human-facing UI), no G2/Workspace wiring, no live OAuth test.
4. SR-179 CrmTools stage ids must match ^[A-Za-z0-9_-]{1,64}$, but Salesforce StageName values contain spaces
   ("Closed Won"): the SR-179 stage regex must be relaxed or ApiName-style ids used. SR-179 allow-lists/PII policy apply on top.
5. Salesforce "note" is mapped to a completed Task, not ContentNote. Field-level security and sharing rules are decided by
   the user's Salesforce profile; this package only narrows further. Custom objects/fields and relationship traversal
   beyond Account.Name are not supported. Compound fields (addresses) are not handled.
6. Create is not idempotent: an uncertain create is never retried and may need a manual duplicate check.
7. The If-Unmodified-Since check has 1-second resolution; a change in the same second as the draft is not detected by it.
8. PII scrubbing is regex best effort. Field-level diff only covers fields in the draft.
9. Queries and draft contents go to the user's own Salesforce org (cloud). Nothing else is contacted.
