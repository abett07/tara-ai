# tara_crm - T.A.R.A. SR-179 CRM connector (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-179 was NOT available to the author
> (the T.A.R.A. repo is private/unreadable and no mailbox message defined it). The only thing known is a ranking
> entry "SR-179 CRM", grouped under "CRM read access". This package therefore implements an ASSUMED scope:
> a **read-first, provider-neutral CRM connector** (contacts, companies, deals, notes: search / get / list /
> related) with two adapters: **HubSpot CRM v3** (private-app token; the default) and a **local, offline,
> read-only SQLite/CSV** adapter. Any write (add a note, move a deal stage) exists only as a **local draft plus
> an approval-gated apply, disabled by default**. Muse: please map this to the real SR-179 text and tell us
> **which CRM** T.A.R.A. should target. No other requirement IDs are claimed.

Stdlib only (Python >= 3.9). No telemetry. No live CRM call was ever made: all tests use fake transports/SQLite.

## Safety model

| Rule | Where |
|------|-------|
| Off by default: `enabled=True` needed (literal True) | config.py |
| Writes need a second switch `writes_enabled=True`, a per-record write allow-list, optional stage allow-list, and approval | tools.py |
| Approval = approver returns literal `True`; reference `ApprovalGate` tokens are bound to draft id + content hash + action, expire after 600 s, are single use, and are not consumed by a mismatching attempt | drafts.py |
| Endpoint allow-list; no DELETE, merge, GDPR delete, import, owners, emails; redirects disabled; fixed host | hubspot.py |
| Writes never auto-retried after 5xx/network error (state "unknown"); 429 honours Retry-After (capped 60 s) and is retried | hubspot.py, tools.py |
| Token only via callable: env var or a chmod-600 local file (symlinks, group/other access, foreign owner refused); never logged, redacted from errors | config.py, redact.py |
| Minimal PII: only allow-listed fields are requested AND returned; email/phone/address/etc. only if named in `pii_fields`; e-mail/phone-like text scrubbed from free text unless allowed | config.py, tools.py, sanitize.py |
| Results wrapped `untrusted: true` with a notice; invisible/bidi chars stripped; HTML note bodies converted to text | sanitize.py |
| Size caps: response bytes, per-field chars, note chars, total chars, result count (<= 100), draft note chars | config.py |
| Local adapter opens SQLite read-only (`mode=ro` + query_only), parameterised SQL only, search never reads email/phone columns | local.py |

## Layout

```
tara_crm/  config errors redact drafts sanitize provider (adapter interface) hubspot local tools registry
tests/     config sanitize http hubspot_provider local tools_read tools_write registry
```

## Usage

```python
from tara_crm import (CrmConfig, CrmTools, HubspotHTTP, HubspotProvider, SqliteProvider,
                      file_token_provider, build_tool_registry, call_tool)

cfg = CrmConfig(enabled=True, token_provider=file_token_provider("/home/me/.config/tara/crm_token"))
tools = CrmTools(cfg, HubspotProvider(HubspotHTTP(cfg)))            # HubSpot
# offline: tools = CrmTools(CrmConfig(enabled=True), SqliteProvider("crm.db"))   or SqliteProvider.from_csv(dir)
registry = build_tool_registry(tools, include_writes=False)           # read-only tool set
call_tool(registry, "crm_search", {"object_type": "company", "query": "acme"})
```

Tools: crm_info, crm_search, crm_get, crm_list, crm_related, crm_list_pipelines (read);
crm_draft_note, crm_draft_deal_stage, crm_show_draft, crm_discard_draft, crm_apply_draft (writes, local drafts).
Object types: contact, company, deal, note (notes are readable only via crm_get / crm_related).
Canonical field names follow HubSpot internal names; other adapters map to them (notes: `body`, `timestamp`).

Default returned fields: contact firstname/lastname/jobtitle/lifecyclestage/hs_lead_status/company; company
name/domain/industry/numberofemployees/annualrevenue/city/state/country/lifecyclestage; deal
dealname/amount/dealstage/pipeline/closedate/dealtype. Extend with `fields={...}`; PII via `pii_fields=[...]`.

Writing (all steps required): `CrmConfig(enabled=True, writes_enabled=True, approver=ApprovalGate(), write_allowed_ids={'deal': ['123']})`,
then draft -> show the user the exact draft -> user approves (UI calls `gate.grant(draft_id, payload_sha256, action)`; the model never
sees grant) -> apply with the token. Local adapter is read-only.

Run tests: `python3 -m unittest discover -s tests -t .`

## Open issues / assumptions (estimates are labelled)

1. Real SR-179 text and the target CRM are unknown (see top). HubSpot was picked as a common default.
2. HubSpot paths, payload shapes, rate-limit headers and note->object association type ids
   (contact 202, company 190, deal 214) are from memory and UNVERIFIED live; make them configurable via assoc_type_ids.
3. HubSpot's own search also matches email/phone, so a search term can confirm whether a PII value exists even though
   it is never returned (the local adapter avoids this). Search queries are sent to HubSpot (cloud) - a privacy trade-off.
4. PII scrubbing of free text is best-effort regex, not a guarantee. Names are returned by default (needed for use).
5. No OAuth, no Salesforce/Pipedrive adapters yet (the CrmProvider interface is the extension point), no owners/tasks/emails/meetings.
6. Approver UI and G2 routines/Workspace token wiring are not built here. Sync, no handler timeouts.
7. Notes created through HubSpot are plain text escaped into HTML; rich formatting unsupported.
