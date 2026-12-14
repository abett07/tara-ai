# Composio Connector Adapter

Status: **Partial, synthetic discovery only.** The adapter, review/claim fences,
mock catalog and native catalog card are implemented. No live Composio account,
API key, hosted MCP session or provider call was used.

## Contract verified

Composio's legacy standalone MCP server API is deprecated in favor of session
MCP URLs (`session.mcp.url`) or a direct-tool preset. Composio Connect also
exposes meta-tools that can discover and execute hidden or parallel remote
actions. TARA therefore accepts only a **direct tool list** from a session MCP
endpoint and denies any `COMPOSIO_*` meta-tool.

## Delivered

- `src/composio_adapter.rs`
  - supported toolkits: Gmail, Slack, Google Calendar, Google Docs, Notion;
  - strict tool-name grammar and an exact reviewed allowlist (10 tools across
    the five toolkits); access is fixed per exact name and never inferred
    from name tokens, so an unreviewed name is rejected however it reads;
  - bounded schema/argument/receipt sizes and SHA-256 schema/catalog/argument
    digests;
  - review -> explicit approval (separate `Access::Write` approval for writes)
    -> one-use claim; a changed catalog or schema invalidates the review;
    Review/Claim/Receipt are non-cloneable with private fields, so an approval
    cannot be copied to replay it or mutated into another tool/access/owner,
    and a claim parses exactly one receipt;
  - bounded redacted receipts bound to owner/agent/nonce/tool/access/digests;
    Completed requires explicit `isError: false` plus non-empty typed content
    (or a `structuredContent` object); every malformed, error or oversized
    response fails closed as an unknown outcome, never success or auto-retry;
  - deterministic fixture `tools/list` and a fixture catalog across all five
    toolkits;
  - `bind_grant` accepts only an active existing connector grant and never
    stores a token;
  - credential references are labels only (`[a-z0-9-]`, max 32), never secrets.
- Connectors UI: per-toolkit fixture counts/digest, explicit “discovery only”
  label, meta-tool/write/revocation policy text and the owner-gated live path.
- Unit tests cover catalog scoping, exact-allowlist rejection, meta-tool and
  malformed-schema rejection, schema-change invalidation, separate write
  approval, expiry, nonce validation, redacted/unknown receipts and grant
  binding.

## Not claimed / blockers

- No live Composio authentication, session MCP URL, OAuth consent or API key.
- No real Gmail/Slack/Calendar/Docs/Notion tool invocation, cancellation,
  revocation or provider-side schema mutation.
- No transport wiring to `connector_backend` execution paths; the adapter is a
  reviewed policy/catalog core plus fixture UI.
- No subscription, paid fallback, hidden remote request or model-originated
  grant was added.
- Owner approval is required for any live endpoint/credential acceptance.
