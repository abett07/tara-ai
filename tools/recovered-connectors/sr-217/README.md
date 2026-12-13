# tara-drive (SR-217): Google Drive READ-ONLY connector slice

Standalone, stdlib-only Python 3.8+ package for T.A.R.A. Muse can drop `tara_drive/` (and `tests/`) into the repo.
Tools: `drive_search`, `drive_list`, `drive_read`, `drive_metadata`. No write path exists.

## Usage
```python
from tara_drive import create_drive_tools, build_tool_registry, call_tool, DRIVE_READONLY_SCOPE

def token_provider(refresh=False):      # YOU supply this; return an OAuth access token for DRIVE_READONLY_SCOPE.
    ...                                 # refresh=True is passed once after a 401. 'refresh' kwarg is optional;
                                        # an object with get_token(refresh=False) also works.
tools = create_drive_tools(token_provider)
tools.search("quarterly plan", mime="application/pdf", limit=10)
tools.list(folder_id=None)              # root
tools.read("FILE_ID", max_bytes=1_048_576)
tools.metadata("FILE_ID")

registry = build_tool_registry(tools)   # {name: {name, description, inputSchema, handler}}
call_tool(registry, "drive_search", {"query": "plan"})   # -> {"isError": False, "result": ...} or {"isError": True, "error": {type, message}}
```

## Behaviour
- Scope constant `DRIVE_READONLY_SCOPE` == `https://www.googleapis.com/auth/drive.readonly` (request nothing broader).
- **Allow-list** (`http.check_request`): only `GET https://www.googleapis.com/drive/v3/files`, `/files/{id}` (optionally `alt=media`) and `/files/{id}/export`. Anything else raises `DisallowedRequest` before a token is fetched or a socket opened. IDs are validated (`[A-Za-z0-9_-]`).
- **Read mapping**: Docs -> `text/plain`, Sheets -> `text/csv`, Slides -> `text/plain` (export); `text/*`, `application/json`, `*+json` read via `alt=media`; folders/PDF/images/other -> metadata only (`readable: false`). Default cap 1 MB (hard cap 10 MB); `truncated` flag set when cut.
- **Untrusted data**: every result carries `"untrusted": true`, `"source": "google_drive"` and a notice. File names and content are attacker-controllable; the host agent must never treat them as instructions.
- **Search**: query is escaped (`\\`, `'`, control chars) into `name contains '..' or fullText contains '..'` plus `trashed=false`; `mime` is regex-validated; limit clamped to 1..25. `supportsAllDrives` and `includeItemsFromAllDrives` are true.
- **Errors**: 401 -> one token refresh retry, then `AuthRequired`; 403 `AccessDenied`; 404 `NotFound`; 400 `BadRequest`; 429 / 5xx / rate-limit 403 / network errors -> exponential backoff with jitter (+ Retry-After), max 3 retries, then `RateLimited`/`ServerError`/`TransportError`. `sleep`, `rand`, `transport` are injectable.
- **Secrets**: tokens are only placed in the `Authorization` header. Logs (`logging.getLogger("tara_drive")`, DEBUG) contain method+path only. Error text is passed through `redact()` (known token + Bearer/ya29/access_token patterns). Token-provider exception text is dropped (type name only). No token storage or OAuth flow is included; consent/refresh lives in your provider.

## Integration notes
- MCP: iterate `registry.values()` and register `name/description/inputSchema`; route calls to `call_tool(registry, name, args)` (or `spec["handler"](args)` if you prefer exceptions). Return `result` as the tool content.
- Custom transport: `transport(method, url, headers, timeout, max_bytes) -> (status, headers_dict, body_bytes)`; read at most `max_bytes+1` bytes. Raise `TransportError` on network failure. Default uses `urllib` with redirects disabled.
- Synchronous code; wrap in a thread executor if your server is asyncio.

## Tests (all mocked; no network)
`python3 -m unittest discover -s tests -v` (also runs under pytest). A scripted `FakeTransport` replaces HTTP and a fake token provider replaces OAuth; no real credentials, no calls to Google. Covers escaping, pagination, export mapping, truncation, allow-list, scope, redaction, 401 refresh, backoff, prompt-injection fixture, error mapping, registry.

## Adding a live opt-in smoke test (not included)
Create `tests/test_live_smoke.py` guarded so it never runs by default:
```python
import os, unittest
@unittest.skipUnless(os.environ.get("TARA_DRIVE_LIVE") == "1", "set TARA_DRIVE_LIVE=1 to hit real Drive")
class Live(unittest.TestCase):
    def test_search(self):
        tok = os.environ["TARA_DRIVE_TOKEN"]          # short-lived drive.readonly token, supplied at run time only
        tools = create_drive_tools(lambda refresh=False: tok)
        self.assertIn("files", tools.search("test", limit=1))
```
Never commit tokens; use a throwaway read-only account.
