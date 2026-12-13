# tara_browser - T.A.R.A. SR-044 (ASSUMED SCOPE): real-browser automation

**ASSUMPTION.** Muse never defined SR-044 in the mailbox. The only hint is the ranking message "044 browser nav" /
"real browser". This package is my reading of it: let the assistant drive a *real local Chromium* (open pages,
read them, find elements, click, type, screenshot, tabs) safely. Please map it to the real SR-044 text and tell me
what to change. No other requirement IDs are invented.

Stdlib only (Python >= 3.9). No telemetry, no cloud, no accounts. Off by default.

## Design
- `ws.py` minimal RFC 6455 client (loopback ws:// only, masked frames, ping/pong, fragments, size cap).
- `cdp.py` `CDPClient` (request/response, event queue, method **allow-list**) and `CDPDriver`
  (tabs, navigate, isolated-world evaluate, mouse, insertText, PNG screenshot). `playwright_driver.py` is an optional
  adapter over a Playwright context YOU create (fakes in tests; Playwright is not a dependency).
- `launcher.py` starts Chrome/Chromium with a dedicated profile (chmod 700), loopback debugging port 0, sync/extensions
  off, a minimal environment (no T.A.R.A. tokens). `session.launch(config)` wires launcher + ws + CDP + tools.
- `ops.py` fixed JavaScript templates (read text, snapshot, resolve, focus, submit). No tool runs arbitrary script.
- `tools.py` `BrowserTools`; `registry.py` 16 tool specs (9 read, 7 draft/apply).
- `fields.py` sensitive-field detection; `urls.py` URL policy; `drafts.py` draft store + reference ApprovalGate.

Tools: browser_open_url, list_tabs, new_tab, switch_tab, close_tab, read_page, snapshot, find, screenshot (read);
draft_click, draft_type, draft_submit, draft_navigate, show_draft, discard_draft, apply_draft (state-changing).

## Safety model
- Off unless enabled=True. State changes need a second switch writes_enabled=True. Only literal True enables.
- **Domain allow-list** (entry matches itself + subdomains; empty = nothing). http/https only; no userinfo; localhost,
  private/link-local/metadata IPs, .local/.internal blocked (allow_private_hosts opt-in). Redirects or clicks that land
  off-list park the tab on about:blank; reads/actions on an off-list tab are refused.
- **Read** actions (open allow-listed URL, read, snapshot, find, screenshot, tabs) are direct. **Click, type, submit and
  off-allow-list navigation** are LOCAL drafts first; apply_draft needs the approver to return the literal True.
  Reference ApprovalGate tokens: 600 s, single use, bound to draft id + content hash + action, not consumed by a
  mismatching attempt. Uncertain outcomes (CDP timeout, crash) are state unknown and never auto-retried.
- At apply time the element is **re-resolved live** (structural path), its fingerprint (tag, type, role, name) must match
  the draft, the page host must match, and click targets are hit-tested (hidden/covered/off-screen = refused).
- **Password / card / one-time-code / secret fields are never typed into**: type=password, autocomplete tokens
  (cc-*, one-time-code, *-password), and name/id/placeholder/aria/label patterns (cvv, otp, 2fa, pin, ssn, api key...).
  Checked at draft time AND live at apply time. Text that passes Luhn (13-19 digits) or looks like a US SSN is refused.
  Buttons/submit of forms containing such fields are refused too (the user does login/payment themselves).
  Field values are never read; snapshots return labels only.
- **Untrusted content**: every page-derived result is wrapped (untrusted:true + notice), invisible/bidi characters stripped,
  size-capped, injection_suspected flag (best effort only).
- **Downloads denied** (Browser.setDownloadBehavior deny); allow_downloads needs a download_dir. No upload, no file chooser.
- **Dedicated profile**; everyday profile paths are refused. **No cookie export**: no cookie/storage/network CDP methods
  are on the allow-list, no tool reads document.cookie, no tool evaluates caller-supplied script.
- Scripts run in a CDP **isolated world** so page JavaScript cannot spoof element descriptions (Playwright adapter: main world, weaker).
- Screenshots go to a chmod 600 file; only the path is returned, never image data. Logs/errors: URLs cut to
  scheme://host[:port]/path, tokens/cards/e-mail/approval tokens redacted. Navigation rate cap, tab cap, text/element/typing caps.

## Wire into T.A.R.A.
```python
from tara_browser import BrowserConfig, ApprovalGate, launch, build_tool_registry, call_tool
gate = ApprovalGate()                      # the approval UI calls gate.grant(...); the model never sees it
cfg = BrowserConfig.from_env(approver=gate)    # TARA_BROWSER_ENABLED=1, _WRITES=1, _DOMAINS=a.com,b.org
session = launch(cfg)                      # real Chrome, dedicated profile
registry = build_tool_registry(session.tools)
call_tool(registry, "browser_open_url", {"url": "https://a.com/"})
session.close()
```
Tests: `python3 -W error -m unittest discover -s tests -t .` (135 mocked tests; nothing starts a browser).
Optional real-browser check against a local 127.0.0.1 server: `TARA_BROWSER_E2E=1 TARA_BROWSER_NO_SANDBOX=1` (passed once here with Chrome 157).

## Open issues
1. SR-044 text unknown; scope is an assumption. Not integrated with other packages (approver UI, G2 routines, Drive).
2. Debug port is local TCP; any local process of the same user could connect. --remote-debugging-pipe would be tighter (not done).
3. Shadow DOM, iframes, canvas, file pickers, drag/drop, keyboard shortcuts, scroll-to-load are not supported.
4. Allow-list is enforced on main-frame navigation after the fact (post-check + park), not by request interception; a page
   can still load off-list subresources, and a GET to an off-list URL may already have been sent before parking.
5. Clicking an allow-listed page element can still cause side effects there; that is exactly why it needs approval.
6. DNS rebinding is not handled (hostnames are not resolved before navigation). Name-based sensitive-field rules over-refuse
   (e.g. "pin" fields) and can be evaded by an unlabeled field; the user must still review drafts.
7. injection_suspected is a heuristic; reads of hostile pages are still hostile data.
8. Verified only with Chrome 157 on Linux, headless, local page; Windows/macOS, headful and Playwright adapter are untested for real.
9. Screenshots may contain private content and are not encrypted at rest.
