# Open-source integration phase

Base 23bb3cf, feat/open-source-integration. Reuse mature free local
components rather than replacing native Rust/Rune runtime or approval
boundaries. No new mandatory subscription, no model invocation.
Batch 08 retained: Dot 7a9a25c (21 standalone passes), Muse 3e6bf45
(20 standalone passes), ten files each; not all registered/wired.
Batch 09 prepared at 53b9109, separate SSD worktrees based on 3e6bf45;
owner dispatches agents directly. No contributor launched this turn.

## Unicode PDF and reports

Use installed system Pango, Cairo and Python GI Cairo bindings, not unsafe
Rust FFI. scripts/render-local-pdf.py embedded as fixed code in src/local_pdf.rs.
Absolute /usr/bin/timeout and /usr/bin/python3 -I -B, clean environment,
no shell or user-supplied executable/path, inert JSON via stdin, output only
PDF bytes. Input 4 MiB, output 2 MiB, max 200 pages, 18s timeout with
one-second kill grace, helper CPU/AS/core bounds, no content in error logs.
Not a sandbox for arbitrary code; trusted fixed local renderer only.
Existing validated artifact and saved table snapshot checks preserved.
Document title/heading/body/bullets and slides render shaped text using
installed fonts; unsupported glyphs/overfull slides rejected.
Saved-table reports contain title, revision and rows, wrapped measured
cells, repeated header and no split row. PDF 1.7 from native Cairo.
Old Latin-1 PDF stays available as explicit basic PDF option.
No new package installation, no remote render, no font files shared.
Synthetic report and table (Japanese, Greek, Arabic, accented Latin)
generated three pages each. Text extraction confirmed Latin/Japanese/
Greek, repeated headers and final row; visually inspected report first
page and table second page, including Arabic. Unsupported glyph test
passes. Not proof of all Unicode scripts/fonts; installed coverage governs.
Native editor visual acceptance and async export UI remain open.

## Named timezone scheduling

Adopt cached Jiff 0.2.24 with std/tzdb-zoneinfo, system IANA database;
MIT/Apache-2.0. Cargo.lock adds Jiff and its locked static helper; offline
resolution and locked all-target check. Named zone syntax e.g.
America/Chicago;earlier;skip (explicit fold and gap behavior).
Explicit dates or first date + daily N / weekly N, max 50 dates, within
365-day horizon, exact UTC instants/offsets reviewed before save.
Gaps skip only with explicit skip choice; folds earlier/later/reject;
no implicit guessing. Existing fixed-offset date input remains supported.
Persist each approved occurrence as existing one-shot schedule/briefing,
actual offset and original named local label retained. Additive nullable-free
named_label column with empty default preserves existing records.
Revalidation recomputes preview before transaction. No perpetual named
recurrence policy, automatic extension after 50 dates, daemon, calendar
sync or automatic external approval. Native Activity shows skipped dates,
local zone and UTC timestamps. DST gap/fold, saved offset/label and
existing scheduler regression pass.

## MCP

Existing local 2025-11-25 streamable HTTP reviewed runtime preserved.
Bounded catalog pagination follows opaque cursor, max eight pages,
64 valid tools, 256 KiB aggregate, 30s catalog deadline. Reject duplicate
names, malformed schemas, repeated/invalid cursor, oversized catalog,
duplicate or changed session identifiers. Exact reviewed definition
checked against entire bounded catalog before tools/call, no partial list
or automatic retry. Actual loopback tests cover definition change,
second-page match/change and duplicate before invocation.
Official SDK rmcp not present in cached dependencies; no replacement
implemented, no claim SDK integrated. Newer SDK supports current
revisions, but transport migration must preserve no-proxy, no-redirect,
bounded results, owner/approval and unknown-outcome fences.
Reference: https://github.com/modelcontextprotocol/rust-sdk
https://rust.sdk.modelcontextprotocol.io/
https://modelcontextprotocol.io/specification/2025-11-25
Stagehand local deterministic methods can run without model, intelligent
observe/extract/act need configured model/provider. No mandatory cloud
service introduced; Stagehand remains evaluation, not installed.
https://github.com/browserbase/stagehand
https://github.com/browserbase/stagehand/blob/main/packages/docs/v4/configuration/models.mdx

## Computer, Job Buddy and Gmail

Retain only committed Codex 9350944 security acceptance files and
documentation; see [[Owner Ready Security Acceptance]]. Independently
reran existing ./smoke --desktop from authorized remote session:
PostgreSQL, Redis, SearXNG, noVNC, actual Chromium namespace and
Seccomp-BPF assertions and synthetic fixture interaction passed.
Codex's local ATS, Gmail and alternate PDF implementation are still
uncommitted in its isolated owner-ready worktree at inspection;
no changes to that worktree, no cherry-pick of unfinished code.
Local ATS real fill, upload, reviewed fixture submission and verified
confirmation remain integration tasks. No real employer or website
contact. Actual local acceptance does not establish arbitrary Internet
egress safety or persistent authenticated profiles.
Gmail client setup previously verified, official desktop loopback+PKCE
design pending Codex port and owner consent. No OAuth launch or account
read in this slice. Keep existing Google config secret and do not enable
additional APIs. No new systemd service or paid service.
References: https://developers.google.com/identity/protocols/oauth2/native-app
https://developers.google.com/workspace/gmail/api/guides/configure-mcp-server

## Evidence and limitations

SSD evidence /run/media/gypsy/frr/tara-build/evidence/open-source-integration.
Final combined selected tests 20/20 passed, 366 skipped (386 discovered),
locked all-target compile clean. Prior overlapping 3/3 PDF and 17/17
calendar/PDF selections. pdfinfo/pdftotext and two rendered page PNG
checks; desktop-smoke.log. No full suite, native settled visual acceptance,
live Gmail consent, actual submission or independent certification.
No changes to provider implementation or browser server runtime in lead.
No push/merge. Release HOLD.
