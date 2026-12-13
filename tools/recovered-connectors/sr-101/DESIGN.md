# DESIGN - tara_teams (SR-101, ASSUMED scope)

Scope assumption: see README top. Muse should map it to the real SR-101 text.

## Layers
1. scopes.py: ENDPOINTS table (name, method, path regex, allowed query names, delegated scopes, side_effect).
2. http.py GraphHTTP: match_endpoint (host/method/path/query allow-list) -> scope check -> token -> transport
   -> retry/error mapping. Transport is injectable: transport(method, url, headers, timeout, max_bytes, body).
3. core.py Core: enabled switch, writes switch, approval-gated perform() state machine, wrap() untrusted envelope.
4. tools.py TeamsTools: argument validation (ids, limits, since, chat_type), pagination, normalisation, drafts, send.
5. registry.py: tool specs (read | local | write), call_tool error envelope, register_with_routines (G2 style).

## Decisions
* One write only (teams_send_draft). No edit, delete, reaction, forward or mention tools.
* Pagination: limit is SOFT (whole pages); next_page_token is the Graph nextLink, re-validated on use.
* Retry: reads 408/429/5xx/transport with exponential backoff and Retry-After (seconds or HTTP-date, capped by
  max_retry_after = 60 s; longer waits are returned as RateLimited with retry_after). Writes: 429 only.
* Errors: Graph error body {error:{code,message,innerError:{request-id}}} -> typed errors; message redacted;
  request-id kept so a user can quote it to Microsoft support. 403 hint mentions consent/licence/membership.
* Approval: ApprovalGate is a reference; the host UI owns grant(). The model only passes a token back.

## Estimates (ESTIMATES, not measurements)
* Size (measured): about 1180 lines of source and 1300 lines of tests. Integration of a real token flow and a UI
  approver: ESTIMATE one to two days. No live testing has been done.
