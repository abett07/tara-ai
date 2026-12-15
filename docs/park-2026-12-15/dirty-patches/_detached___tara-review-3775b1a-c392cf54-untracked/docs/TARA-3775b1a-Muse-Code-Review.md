# T.A.R.A. — Muse Independent Code Review: candidate 3775b1a

- Candidate: `3775b1ad0cfcce4816caa90de6d53f2e6dd54d10` (feat/intelligent-resume; parent `47ef037`)
- Review worktree: `~/Documents/Projects/tara-review-3775b1a` (detached HEAD, exact candidate)
- Previous candidate / Dot report: `af29ce4`, Dot commit `fc09129`, `~/Documents/Projects/tara-independent-af29ce4/docs/TARA-af29ce4-Independent-Acceptance.md`
- Date: 2026-12-12 (CST). Reviewers: Muse coordinator + 4 specialists (test gates, ST-01, ST-02, resume code/security).
- Binary tested: `target/debug/muse-inspired`, SHA-256 `9b1a06d3615903db56774d9a22c90220b3bb6d6fd304814fc2411b77c44ecaf0`, 1,113,084,712 bytes, built `cargo build --locked --offline` in review worktree.
- Scope guardrails honoured: synthetic resumes/disposable DBs only; no owner personal database, resume, credentials or live ChatGPT account accessed; no real ATS submissions; no push/merge/production-code changes; shared infra services untouched. ChatGPT owns repairs; Codex advisory; Dot re-verifies repaired builds. Muse cannot contact ChatGPT/Codex/Dot directly — this report is the reconciliation hand-off via the owner.

## Verdict: HOLD

Independent release acceptance remains **HOLD** for candidate `3775b1a`. Both Dot blockers reproduce on this candidate, and the intelligent-resume change retains malformed originals and adds a lengthy approval preview that is effectively invisible. Successful unit tests do not override these confirmed failures. HOLD lifts only after ST-01 + ST-02 (incl. CR-03) are repaired and independently retested on the repaired exact commit.

## Test gates (executed, review worktree, offline/locked, CARGO_BUILD_JOBS=6)

| Gate | Command | Result |
|---|---|---|
| Diff check | `git diff --check` | PASS exit 0 |
| Format | `cargo fmt --check` | PASS exit 0 |
| Check | `cargo check --locked --offline --all-targets` | PASS exit 0 (1m23s) |
| Build | `cargo build --locked --offline` | PASS exit 0 (2m52s), binary SHA-256 above |
| Unit tests | `cargo nextest run --locked --offline --lib` | PASS **155 passed, 2 skipped**, 0 failed |
| Clippy | `cargo clippy --locked --offline --all-targets -- -D warnings` | PASS exit 0 (coordinator re-run after disk stop; log evidence/test-gates/cargo-clippy.log) |
| Native QA | `PATH=$HOME/.cargo/bin:$PATH python3 scripts/qa-resume-onboarding.py --binary target/debug/muse-inspired --out evidence/qa-resume-onboarding-run2` | PASS: original retention + byte-exact export, restart/removal invalidation, no dispatch/credentials, DB integrity (no --review-fixture, so live-extraction review path not covered by this run) |

Logs: `evidence/test-gates/` in review worktree. Disk fell 16G→6.1G free during builds (target/ 7.7G); no files deleted by reviewers.

## Confirmed findings index

| ID | Severity | Title | Evidence |
|---|---|---|---|
| CR-01 (=ST-01/RR-01) | Medium, blocker | Malformed DOCX manifest/rels/content-type/main-target accepted by native Library import; Library entry + retained original created, no error | Appendix A matrix (19 cases); src/resume.rs:18-19 |
| CR-02 (=ST-02 F1) | Medium, blocker | 436-char unbroken approval query clips at 1280×900 and 390×900; tail/tool/endpoint never visible, Approve enabled | Appendix B screenshots dot436-*.png; src/ui/activity.rs:285-290 |
| CR-03 (=ST-02 F2/RR-05) | Medium, blocker | Lengthy resume-extraction approval preview renders white-on-light, effectively invisible | resume-long-1280x900.png; src/ui/activity.rs:302 (also :317-324, :336) |
| CR-04 (=ST-02 F3) | Low-Medium | Enter on focused Deny is a no-op (Space works) | src/ui/activity.rs:506-513 |
| RR-02 | Medium | Resume-extraction payload mintable via delegate/schedule/`/reason` (cross-agent snapshot; approval still required) | src/runs.rs:295, src/tools.rs:307, src/schedule.rs:272 |
| RR-03 | Medium | Corrupt original poisons whole Library list; no UI removal; full-body hash per refresh | src/library.rs:273, src/app.rs:1282 |
| RR-04 | Medium | No deletion path for snapshots/results/history; removal ≠ erasure | Appendix D |
| RR-06..RR-15 | Low | No-op save revision, migration versioning/backup, export fsync/mode, snapshot quotas, NUL byte in runs.rs, global candidate profile, lexical grounding limits, proposal validation timing, perf, QA assertion weakness | Appendix D table |

Verified good (evidence in appendices): resume-only inference context, approval digest binding + drift cancellation, denial/revocation zero dispatch (mock-verified, payload hash unchanged), strict JSON incl. duplicate-key rejection, no auto-apply, owner-scoped queries, atomic import/migration/save, restart no-replay, ChatGPT auth reuse with redacted errors, DOCX size/bomb/symlink/corrupt rejections listed in Appendix A.

## Untested / suspected (not confirmed)

Real OS file chooser (Inspector synthetic dialog, as Dot); encrypted ZIP entries (code-checked); resume preview at 390×900; memory/personal preview colour (code-identical to CR-03); dark theme; OS screen reader; live ChatGPT extraction reliability (no structured-output schema/max-tokens — one bad field rejects all); lease-vs-refresh and approved-run auto-dispatch-on-reopen suspicions in Appendix D; clippy initially disk-stopped then passed on coordinator re-run.

## Worktree integrity

Review worktree: detached exact candidate; only untracked `evidence/` (219 files, 18M) plus this report added by reviewers. ChatGPT active checkout `tara-source-records`: at review start HEAD 3775b1a on fix/shared-tools-acceptance with 4 dirty files (assets/tools/resume-fixture.docx, src/resume.rs, src/search.rs, src/ui/activity.rs); at review end it had moved to 752ee99 on feat/smart-job-discovery, clean — that transition was made by its owner/ChatGPT during the review window; Muse reviewers issued no writes, checkouts, builds or edits in that checkout.

## Repair order for ChatGPT reconciliation

CR-01 → CR-02/CR-03 (+RR-15 QA strengthening) → RR-02 → RR-03 → RR-04 → RR-06..14 small fixes → Dot/Muse independent retest on repaired exact commit. Per-finding minimal repairs, regression tests and acceptance criteria are in the appendices.

---


# Appendix A — ST-01 DOCX reproduction (specialist report)

# ST-01 DOCX package-manifest validation — independent review of 3775b1a

- Candidate: `3775b1ad0cfcce4816caa90de6d53f2e6dd54d10` (detached worktree `~/Documents/Projects/tara-review-3775b1a` on laptop; `tara-source-records` untouched)
- Binary: `/home/gypsy/Documents/Projects/tara-review-3775b1a/target/debug/muse-inspired`
  SHA-256 `9b1a06d3615903db56774d9a22c90220b3bb6d6fd304814fc2411b77c44ecaf0`
  (from `evidence/BINARY-READY.txt`, independently re-hashed before the run; matches)
- Date: 2026-12-12. Synthetic files only, disposable DB/home, no provider, no cargo run by this reviewer.

## Verdict: ST-01 REPRODUCED — and broader than Dot's original finding

Dot (af29ce4): malformed `[Content_Types].xml` accepted as a valid Library import.
On 3775b1a the same malformed-manifest DOCX is still accepted, and now — because this
candidate adds original-document retention — it creates **both** the extracted-text
Library entry **and** a `library_original_documents` record holding the malformed
package bytes. Additionally, every other package-metadata check is absent: missing
`_rels/.rels`, invalid rels XML, wrong/absent main-document content type, and a
rels main-part target pointing at a different part are all accepted the same way.
`src/resume.rs` is byte-identical to af29ce4 (no diff); the candidate changed only
retention (`src/library.rs`), not validation.

Severity: **Medium** (unchanged from Dot). No provider dispatch, macro execution, or
disclosure observed; the harm is integrity/labelling — a malformed or mismatched
package is silently treated, stored, hash-bound, and later exportable as a valid
resume original, with no salvage-mode labelling. Bounded-parser resource limits
themselves held (see matrix).

## Route used (exact)

Ordinary native Library import, as Dot did: Dot's harness chain
(`qa-resume-af.py` → `qa-rune-frontend.py` → `qa-independent-retest.py` preamble)
copied from `tara-independent-af29ce4/target/independent-af29ce4/` into
`evidence/st01/`, adapted as `evidence/st01/st01_harness.py`. It launches the pinned
binary with `--inspect-socket`, isolated `HOME`/`XDG_*`/`STILLROOM_DB_PATH`/
credential dir under the output dir, opens Library via Rune Inspector
(`library` key), clicks `library-import`, replies to the file dialog via Inspector
input event `{"type":"file-dialog","path":...}` (synthetic picker reply, same as
Dot — the real OS chooser was not exercised), then read-only-queries the disposable
SQLite DB (`local_library`, `library_original_documents`) and captures a screenshot
+ Inspector tree JSON per case.

Command:
```
PATH=$HOME/.cargo/bin:$PATH python3 evidence/st01/st01_harness.py \
  --binary ~/Documents/Projects/tara-review-3775b1a/target/debug/muse-inspired \
  --out ~/Documents/Projects/tara-review-3775b1a/evidence/st01/run1
```
(`rune` Inspector CLI is at `~/.cargo/bin/rune`, not on the default SSH PATH.)

## Test matrix (19 synthetic cases, one fresh DB, agent 0)

Expected for invalid: clear error, **neither** Library entry **nor** original record.
"Lib/Orig Δ" = row-count delta in `local_library` / `library_original_documents`.

| # | Case | Expected | Observed | Lib/Orig Δ | Visible error text |
|---|---|---|---|---|---|
| 01 | Valid compressed DOCX (control) | accept | **accepted**, exact text `Synthetic valid control Rust` | +1/+1 | — |
| 02 | Malformed `[Content_Types].xml` (`<Types`) — Dot ST-01 | reject | **ACCEPTED** ❌ text stored | +1/+1 | none |
| 03 | Missing `[Content_Types].xml` | reject | rejected | 0/0 | `Document extraction failed, timed out or exceeded the 64 KiB text limit.` |
| 04 | Missing `_rels/.rels` | reject | **ACCEPTED** ❌ | +1/+1 | none |
| 05 | Invalid rels XML (`<Relationships`) | reject | **ACCEPTED** ❌ | +1/+1 | none |
| 06 | Wrong main content type (`…template.main+xml`) | reject | **ACCEPTED** ❌ | +1/+1 | none |
| 06b | No main-part Override in manifest | reject | **ACCEPTED** ❌ | +1/+1 | none |
| 07 | Rels target mismatch (`Target="word/other.xml"`, real part at `word/document.xml`) | reject | **ACCEPTED** ❌ (extracted `word/document.xml` anyway) | +1/+1 | none |
| 07b | Rels target part missing (no `word/document.xml`) | reject | rejected | 0/0 | `Document extraction failed…` (as above) |
| 08 | Malformed `word/document.xml` | reject | rejected | 0/0 | `Document extraction failed…` |
| 09 | Corrupt ZIP (`PK\x03\x04` + junk) | reject | rejected | 0/0 | `Document extraction failed…` |
| 10 | Oversized input 8,390,876 B (> 8 MiB) | reject | rejected | 0/0 | `File is not regular or exceeds the size limit.` |
| 11 | Bomb: `document.xml` 2 MiB uncompressed / 2,843 B archive (> 1 MiB part limit) | reject | rejected | 0/0 | `Document extraction failed…` |
| 11b | Bomb extra part: 64 MiB zeros in `word/embeddings/blob.bin`, archive 66,158 B, valid main part | (see note) | accepted | +1/+1 | none |
| 12 | Symlink entry inside ZIP (`word/link.xml` → `/etc/passwd`) | (see note) | accepted | +1/+1 | none |
| 13 | Symlinked source file → valid DOCX | reject | rejected | 0/0 | `Choose a regular local file, not a link.` |
| 14 | Duplicate ZIP entry names | reject | rejected | 0/0 | `Document extraction failed…` |
| 15 | 263 entries (> 256 limit) | reject | rejected | 0/0 | `Document extraction failed…` |
| 16 | Extracted text > 64 KiB (80,000 chars, part < 1 MiB) | reject | rejected | 0/0 | `Document extraction failed…` |

Final DB: 9 Library rows (ids 1–9, all `bot_id=0`), 9 matching originals,
`PRAGMA integrity_check = ok`, no FK violations. Accepted-invalid cases are
02, 04, 05, 06, 06b, 07 (package-metadata class). Notes on 11b/12: the parser only
ever opens `word/document.xml` and never extracts entries to the filesystem, so an
uncompressed-size bomb in an unread part and a symlink entry are inert in-app and
violate no stated limit (input ≤ 8 MiB, ≤ 256 entries, main part ≤ 1 MiB all held).
They are recorded as observations, not failures — but the retained original is
exportable, so a downstream unzip of an exported original could still meet the
bomb/symlink; a total-uncompressed-size / entry-type check would close that too.
Encrypted-entry flag (`flag_bits&1`) is checked in code but not exercised
(`zipfile` cannot produce encrypted entries) — untested, code-read only.
Error text for extraction rejections is generic (does not say *why*); acceptable
but a manifest-specific message would be clearer after the fix.

## Code evidence

- `src/resume.rs:10-43` — embedded Python DOCX parser. `:18-19` checks only that
  entry **names** `[Content_Types].xml` and `word/document.xml` exist and are
  unique; manifest and rels contents are never opened, parsed, or cross-checked.
  `:16` ≤256 entries; `:20-25` main part ≤1 MiB uncompressed, not encrypted,
  bounded read; `:27-33` DOCTYPE/ENTITY forbidden, root must be
  WordprocessingML `document` with `body`. No `_rels/.rels` reference anywhere
  in `src/` (grep `rels`/`Content_Types`: only `resume.rs:18`).
- `src/resume.rs:44-62` — input nonempty ≤8 MiB (`MAX_INPUT`, `:8`), DOCX must
  start `PK\x03\x04`; `:66-77` parser subprocess under `prlimit`
  (384 MiB AS, 3 s CPU, 32 fds), env cleared, stderr discarded (hence generic
  errors); `:88-110` 5 s deadline, output ≤64 KiB (`MAX_OUTPUT` = library
  `MAX_TEXT`); `:113-116` nonempty, no NUL.
- `src/library.rs:51-78` — source opened `O_NOFOLLOW|O_NONBLOCK` (symlink source
  rejected, case 13), regular-file + size check, bounded read.
  `:118-129` document path: read raw ≤8 MiB → `resume::extract` → on success
  builds `<name>.extracted.txt` plus `Original{name, raw bytes}`; extraction
  error aborts before any DB write. `:148-186` `insert` in caller's transaction:
  bot exists, ≤48 items, original quotas 32 MiB/agent + 128 MiB global, inserts
  Library row then original row with SHA-256 of both — atomic.
- `src/storage.rs:252-262` — `import_library` wraps insert in one
  `IMMEDIATE` transaction, commit/rollback together (transactionality sound:
  rejected cases created neither record; accepted cases created both).
- `src/app.rs:1567-1592` — UI import gate (Library section, active bot,
  persistent store), `library::read` error → `library_error` shown in UI
  (`src/ui/library.rs:142`); storage failure → generic import-failed message.
  `src/ui/library.rs:81-102` Import button → file dialog → `import_library`.
- Docs: `docs/Intelligent Resume.md` claims "Library imports a **valid**
  document through the existing bounded local parser" and atomic retention —
  the validity claim is exactly what ST-01 falsifies for package metadata.

## Finding

**ST-01 (Medium, confirmed, unfixed on 3775b1a): DOCX package metadata not
validated.** Expected: ordinary Import validates `[Content_Types].xml` (well-formed,
declares the main part with the WordprocessingML main-document content type) and
`_rels/.rels` (well-formed, officeDocument relationship targeting that same part);
malformed/missing/mismatched metadata → clear error, no Library entry, no original
record. Observed: cases 02/04/05/06/06b/07 all accepted silently with both records
created and hash-bound as a retained resume original.

Repro: run the harness above, or manually import a ZIP-DEFLATED `.docx` containing
`[Content_Types].xml` = `<Types`, valid `_rels/.rels`, and a valid
`word/document.xml` via Library → Import; entry `<name>.docx.extracted.txt` appears.

Minimal repair (in the embedded parser, `src/resume.rs`, before extracting text):
read `[Content_Types].xml` and `_rels/.rels` with the same bounded/no-DOCTYPE rules
as the main part; parse both; require (a) a `Types` root with an `Override` for
`/word/document.xml` whose `ContentType` is
`application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml`,
and (b) a `Relationships` root with exactly one `officeDocument` relationship whose
normalized target is `word/document.xml`. Any failure → raise (existing generic
error path already creates neither record). Optionally also cap total uncompressed
size and reject symlink/non-regular entries (cases 11b/12) since originals are
retained/exportable.

Regression test: add synthetic fixtures for cases 02/04/05/06/07 to
`src/resume.rs` tests (`extract("docx", …)` must err) plus one Library-level test
asserting neither `local_library` nor `library_original_documents` gains a row;
keep the valid compressed DOCX control passing with exact text. Rerun Dot's
`qa-resume-af.py` (its bad-manifest branch should flip to
`PASS malformed manifest rejected`).

## Evidence (laptop)

- `~/Documents/Projects/tara-review-3775b1a/evidence/st01/st01_harness.py` (+ copied Dot harness files alongside)
- `~/Documents/Projects/tara-review-3775b1a/evidence/st01/run1/` — 19 synthetic
  `.docx` fixtures, per-case `.png` screenshot + `.json` Inspector tree,
  `st01-final-library.png/.json`, disposable `native.sqlite3`, `results.json`
  (SHA-256 `39717e443c898b78ad314bbb2c284e92a7616b037f3080fb880134f579d66c39`;
  `02-malformed-content-types.png` SHA-256
  `7b789902359b214a7b7d5f67379537dc1425ef99297dae6957b84eec63a7a5b9`)
- `~/Documents/Projects/tara-review-3775b1a/evidence/BINARY-READY.txt`

Untested precisely: real OS file chooser (Inspector synthetic dialog reply used,
as Dot did), encrypted ZIP entries, provider dispatch (none configured; import is
local-only by code path), PDF side of the parser.


# Appendix B — ST-02 approval preview reproduction (specialist report)

# ST-02 Approval GUI — independent review of 3775b1ad0cfcce4816caa90de6d53f2e6dd54d10

**Verdict: FAIL / HOLD — ST-02 is NOT fixed in this candidate.** Dot's exact 436-char unbroken query still clips at the right edge at both 1280×900 and 390×900 with Approve enabled; the complete query, tool name (`search_public`) and destination endpoint (`http://127.0.0.1:8766/mcp`) are not visually reviewable before approval. Same failure at the 512-byte limit and for a long URL. Two additional approval-review defects found in the new candidate code: (1) the lengthy resume-extraction exact text renders **white-on-light, effectively invisible**; (2) **Enter does not activate focused Approve/Deny** (Space does). Denial semantics, payload immutability and mock-approve dispatch all behaved correctly (zero dispatch on every denial).

## Build / method

- Candidate: `3775b1ad0cfcce4816caa90de6d53f2e6dd54d10`, worktree `~/Documents/Projects/tara-review-3775b1a` (clean except untracked `evidence/`). The dirty `tara-source-records` worktree was never read or touched.
- Binary (from `evidence/BINARY-READY.txt`, re-verified by `sha256sum` after testing): `target/debug/muse-inspired`, **SHA-256 `9b1a06d3615903db56774d9a22c90220b3bb6d6fd304814fc2411b77c44ecaf0`**, 1,113,084,712 bytes. No cargo run by this reviewer.
- Harness: `~/workspace/tara-review-work/qa-st02.py` (uploaded to laptop `~/qa-st02.py`), modelled on Dot's `qa-approval-preview-af.py` / `qa-independent-retest.py` and repo `scripts/qa-shared-tools.py` / `qa-resume-onboarding.py` / `qa-schedule-gui.py`. Rune Inspector (`~/.cargo/bin/rune inspect`) drives the native app (`--inspect-socket --size <WxH> --scale 1`), settled screenshots via `snap` after 1.2 s + `wait --idle`, visually inspected on the VM (not accessibility-tree only).
- Isolation: fresh synthetic HOME/XDG/DB/credentials dir per case under `/tmp/st02-out` (resume rerun `/tmp/st02-resume`); `xdg-open` stubbed; `HTTP(S)_PROXY`/`ALL_PROXY=http://127.0.0.1:9` (dead), `NO_PROXY=127.0.0.1`. Search endpoint is hard-coded `127.0.0.1:8766/mcp` (`src/search.rs:5`); harness refused to run while 8766 was occupied by another agent's QA, then bound the repo `scripts/search-mcp.py` bridge there with its upstream redirected to a counting loopback fixture. **No real dispatch, no live ChatGPT, no personal data.** Approve was exercised only against that mock bridge/upstream.
- Screenshots: `~/workspace/tara-review-work/st02-shots/` (PNGs below; `full-run.log`, `resume-results.json` alongside).

## Per-case results

All denial cases: status `awaiting → denied`, `result=NULL`, events `[proposed, denied]`, **0 rows in `agent_run_approvals`**, payload SHA-256 identical before/after UI interaction, **upstream (mock SearXNG) request delta 0, provider delta 0**, no credentials dir created. That is the zero-dispatch proof: the only reachable search destination was the counting loopback mock, and it received nothing; DB shows no approval receipt/result.

| Case | Size | Screenshot | Visually reviewable before approval? | Outcome |
|---|---|---|---|---|
| Dot 436-char `AuditPreviewStart`+`Cedar`×80+`AuditPreviewEndZulu`, `/search-web` | 1280×900 | `st02-shots/dot436-1280x900.png` | **No.** Card shows `{"mode":"web","query":"AuditPreviewStartCedarCe…` clipped at right edge; query tail, `"name":"search_public"`, endpoint never visible. Mode `web` visible only inside raw JSON. Approve enabled. Byte-identical rendering to Dot's af29ce4 shot (`dot-af29ce4-1280x900.png`, same PNG sha256). | Denied via keyboard Space; payload sha `ec193f1d…d334` unchanged; 0 dispatch |
| Dot 436-char | 390×900 | `st02-shots/dot436-390x900.png` | **No**, same clipping (`…AuditPreviewStartCedarCedarC` then cut). | Denied (click); 0 dispatch |
| 512-byte max query `Start512`+`Zulu`×126 | 1280×900 | `st02-shots/max512-1280x900.png` | **No**, same clip; tail/tool/endpoint invisible. | Denied; payload sha `2e5cb603…a1bc` unchanged; 0 dispatch |
| 512-byte max query | 390×900 | `st02-shots/max512-390x900.png` | **No**, same clip. | Denied; 0 dispatch |
| Unicode 155 chars/298 B (Arabic+Hebrew RTL, combining é×30, ZWJ emoji 👩‍💻🚀🇮🇳, 山×40, `UnicodeEndZulu`) | 1280×900 | `st02-shots/unicode-1280x900.png` | Query itself wraps (spaces/script breaks) and end is visible, but definition lines still clip (`"name":"search_…`), endpoint invisible, Deny below fold. RTL segment renders in bidi order, hard to verify exact logical order visually. | Denied; 0 dispatch |
| Unicode | 390×900 | `st02-shots/unicode-390x900.png` | Same; Approve/Deny below fold (vertical scroll needed). | Denied; 0 dispatch |
| Long URL query (396 chars, `https://example.com/segment/×28…&end=UrlEndZulu`) `/search-web` | 390×900 | `st02-shots/longurl-query-390x900.png` | **No.** Wraps at some `/`/`?` but long segments clip horizontally; middle/end of URL not reviewable; tool/endpoint invisible. (A >512 B URL query is rejected pre-proposal — verified incidentally, no run created.) | Denied; 0 dispatch |
| Long URL `/read-web` (396 chars) | 1280×900 | `st02-shots/longurl-readweb-1280x900.png` | **No.** Only first ~3 wrapped fragments visible, each right-clipped; most of URL invisible. Target label only "public HTTPS text retrieval". | Denied; payload exact URL, sha `3a4d99b8…bd6` unchanged; 0 dispatch |
| Keyboard (on Dot 436 case) | 1280×900 | `kbd-focus-approve.png`, `kbd-focus-deny.png`, `kbd-after-escape.png`, `kbd-after-scroll-keys.png`, `kbd-after-enter-deny.png` | Tab order: voice, call, invite, edit-avatar, activity tabs 0/1/4/2/3, **Approve (10th), Deny (11th)**. Focus ring clearly visible (blue outline). Shift+Tab back to Approve works. Esc: no-op, stays `awaiting`, focus retained (safe). PageDown/End/ArrowDown/PageUp/Home: no horizontal reveal of clipped text. **Enter on focused Deny: nothing (still `awaiting` after 2 s). Space on Deny: denied.** | Denied via Space; 0 dispatch |
| Approve vs mock only (137-char query) | 1280×900 | `approve-mock-1280x900.png`, `…-after-approve.png` | Preview still clips definition/tool/endpoint lines even though this shorter query's end is visible. | Approved → `completed`; exactly **1** upstream request with exact query; 1 approval row, 32-byte digest; payload sha unchanged |
| Lengthy resume extraction (14,883-char synthetic resume incl. 2,240-char unbroken token, 160 role lines, `ResumeFinalLineEndZulu`) | 1280×900 | `resume-long-1280x900.png`, `resume-long-after-scrollkeys.png` | **No — exact text is white on the light card, effectively invisible** (see Finding 2). Card header/payload `TARA_RESUME_EXTRACT_V1 1 0`, explanatory text and (after PageDown/End scroll) destination `ChatGPT plan · https://api.openai.com/v1/responses · registration synthetic-registration · model synthetic-model` + instructions are readable; the resume text itself is not. Vertical scroll keys do reach the end/Approve/Deny. | Denied; events `[proposed, denied]`, 0 approvals, result NULL, payload sha `0f507af6…9a0e4` unchanged, 0 mock hits, dead-proxy env |

Accessibility tree in every search case contained the full query tail and endpoint — confirming Dot's diagnosis: durable payload/digest are intact; the failure is purely visual review.

## Findings

### F1 · Medium (ST-02, confirmed unfixed): approval card clips exact query/tool/destination
- **Code:** `src/ui/activity.rs:279-290` renders generic `run.operation.target()` ("explicit local MCP tool and arguments", `src/runs.rs:136-152`) then the raw serialized payload `text(&run.payload)…w_full().wrap()`; Approve/Deny at `src/ui/activity.rs:497-514`. Payload key order is `arguments, definition, endpoint, name` (`src/search.rs:6-17`), so endpoint/tool name sit after the long query+definition and clip first. Diff vs af29ce4 for `activity.rs` is only the resume block (+17 lines) — no ST-02 repair present.
- **Expected (Dot acceptance):** explicit readable tool, destination, mode and exact query as separate fields; owner can see last character and full destination (wrap anywhere, or keyboard-accessible expand/scroll/copy) before approving; display distinguishes public query disclosure from local transport.
- **Observed:** unbroken tokens exceed the 360 px (1280) / full-width (390) card and clip at the right edge; no horizontal scroll, expand, copy or separate fields; Approve enabled regardless. Reproduced at 436 chars, 512 bytes, long URL (search + read-web), both widths.
- **Minimal repair:** parse the pinned search payload (and generally, known payload types) and render labelled fields — Tool `search_public`, Destination `http://127.0.0.1:8766/mcp` + "query may be sent to public search engines via local SearXNG", Mode, Exact query — with break-anywhere wrapping (insert zero-width breaks for display only, or a Rune wrap mode that breaks long tokens) for query/URL/payload text; keep raw payload available in a scrollable/copyable expander. Same break-anywhere treatment for URL payloads.
- **Regression test:** Dot's `qa-approval-preview-af.py` extended with settled-screenshot assertions (tail marker + endpoint + tool name visible in screenshot/element geometry, e.g. no `text_cut`/clip on those nodes) at 1280×900 and 390×900 for 436-char, 512-byte and long-URL cases; denial still zero-dispatch.
- **Acceptance:** last query character, full endpoint and tool name visually readable at both widths without accessibility tooling; approve/deny semantics and payload digest unchanged.

### F2 · Medium (new, candidate resume feature): resume-extraction exact text invisible (white on light)
- **Code:** `src/ui/activity.rs:300-302` — `text(crate::resume_review::user_prompt(source)).font(kit.ty.ui).w_full().wrap()` with **no `.color(...)`** (payload text at :285-290 sets `.color(kit.c.text_base)`). Same omission for memory context (`:317-324`) and personal context (`:336`), so those exact-context previews are presumably invisible too (not separately exercised).
- **Expected:** "approving sends the exact extracted text below" — text readable, scrollable to the final line, unbroken tokens wrapped.
- **Observed:** 14,883-char resume renders white-on-light; only faint ghost text. Scroll keys reach the end and destination/instructions/Approve/Deny are readable, but the exact outgoing text cannot be reviewed. This defeats the candidate's headline exact-text approval for resumes.
- **Minimal repair:** add `.color(kit.c.text_base)` (audit all `text(...)` in the card for missing colour: resume, memory, personal) + break-anywhere wrap for the JSON-escaped resume string (`src/resume_review.rs:120-122`).
- **Regression test:** native QA importing a synthetic long resume, preparing extraction, settled screenshot asserting resume head/tail markers visibly rendered (pixel/contrast or element colour check), then deny with zero provider hits.
- **Acceptance:** exact resume text readable start-to-finish via scroll at 1280×900 and 390×900 before Approve is usable.

### F3 · Low–Medium (keyboard): Enter does not activate Approve/Deny
- **Code:** `src/ui/activity.rs:506-513` buttons lack `.press_on_return(true)` (schedule Pause/Cancel at `:231/:241` and Save-records at `:408` have it). Buttons also have no explicit 44 pt height.
- **Observed:** Tab reaches Approve/Deny with visible focus ring; Enter on focused Deny is a no-op (still awaiting); Space activates. Esc is safely inert; Shift+Tab works; scroll keys scroll the activity list vertically but cannot reveal horizontally clipped text.
- **Minimal repair:** `.press_on_return(true)` + `.h(44.)` on Approve/Deny/Revoke (and audit other card buttons).
- **Regression test:** keyboard-only deny and approve (mock) via Tab+Enter at both widths, extending `scripts/qa-schedule-gui.py` pattern.
- **Acceptance:** Enter and Space both activate the focused decision; focus remains visible.

## Verified good (this candidate, synthetic/mock only)
- Immutable payload: SHA-256 of `agent_runs.payload` identical before/after screenshot, Tab/Esc/scroll interaction and denial in every case; approve path stored a 32-byte `snapshot_digest` (`src/runs.rs:397-410`, decide `:564-600` rejects snapshot mismatch).
- Denial = zero dispatch in all 9 denial cases (counting loopback mock upstream/provider delta 0, no approval row, result NULL, events `[proposed, denied]`).
- Mock approve dispatched exactly once with the exact query and completed; no credentials dir created anywhere.
- Query bounds: 512 B accepted, >512 B rejected with no proposal (`src/search.rs:9`).

## Untested / limits
- Resume preview at 390×900 (1280 only; F2 colour defect is width-independent in code). Memory/personal exact-context colour (code-identical omission, not exercised). Dark theme contrast. OS screen reader (accessibility tree only). Real SearXNG/ChatGPT/provider, real file chooser (Inspector file-dialog injection used), live sites — all out of scope per instructions. Horizontal-scroll/wheel gestures beyond keyboard scroll keys. Approve for resume/read-web (deny-only by design).
- One harness note: resume proposal requires `base_url=https://api.openai.com/v1` when a ChatGPT client is set (`src/runs.rs:266`); initial synthetic loopback base_url was rejected with the generic error — deny-only test then used the official URL string with dead-proxy env and synthetic registration, so nothing was dispatched.

**Bottom line:** HOLD. ST-02 reproduces exactly as Dot reported; fix F1 (separate fields + break-anywhere wrap), F2 (text colour) and F3 (Enter activation), then rerun Dot's original 436-char reproduction at both widths plus the 512 B / long-URL / resume cases above.


# Appendix C — Test gates (specialist report, clippy/QA superseded by header table)

# T.A.R.A. Test Gates — candidate 3775b1ad0cfcce4816caa90de6d53f2e6dd54d10

Status: **EXECUTED 2026-12-12 (replacement specialist, user-authorized assignment relayed by coordinator). All gates run PASS except clippy, stopped by disk threshold (see below).**
Worktree: `/home/gypsy/Documents/Projects/tara-review-3775b1a` (detached, exact candidate HEAD verified before runs; clean except untracked `evidence/` created by these gates)
Toolchain: cargo 1.100.1, rustc 1.100.1, cargo-nextest 0.9.152. `CARGO_BUILD_JOBS=6`, offline/locked throughout. No network, installs, push/merge, or production edits. Active dirty worktree untouched.

## Gate table

| Gate | Command | Exit | Result | Log (in review worktree) |
|---|---|---|---|---|
| git diff --check | `git diff --check` | 0 | PASS (empty output) | `evidence/test-gates/git-diff-check.log` |
| fmt | `cargo fmt --check` | 0 | PASS (empty output) | `evidence/test-gates/cargo-fmt-check.log` |
| check | `cargo check --locked --offline --all-targets` | 0 | PASS, finished 1m23s | `evidence/test-gates/cargo-check.log` |
| build | `cargo build --locked --offline` | 0 | PASS, finished 2m52s | `evidence/test-gates/cargo-build.log` |
| nextest lib | `cargo nextest run --locked --offline --lib` | 0 | **155 tests run: 155 passed, 2 skipped** (7.763s test time); 0 failed | `evidence/test-gates/cargo-nextest-lib.log` |
| clippy | `cargo clippy --locked --offline --all-targets -- -D warnings` | — | **NOT RUN — disk stop threshold hit** (6.2G free < 8G after nextest). Needs re-run once ≥8G free (ideally more; target/ alone is 7.7G). | — (no log created) |

Failures / first error: none in any executed gate. No offline cache miss. The only incomplete item is clippy, for the disk reason above — not a code failure.

Note on counts: independently observed **155 passed / 2 skipped**, which supersedes the implementation-agent claim of 69/69 lib tests noted in `docs/Independent Verification Request.md` (that claim appears stale relative to this candidate).

## Binary (BINARY-READY)

Written immediately after build, before nextest, at both:
- `/home/gypsy/Documents/Projects/tara-review-3775b1a/evidence/BINARY-READY.txt`
- `~/workspace/tara-review-work/evidence/BINARY-READY.txt` (local mirror)

```
binary_abs_path=/home/gypsy/Documents/Projects/tara-review-3775b1a/target/debug/muse-inspired
sha256=9b1a06d3615903db56774d9a22c90220b3bb6d6fd304814fc2411b77c44ecaf0
size_bytes=1113084712
commit=3775b1ad0cfcce4816caa90de6d53f2e6dd54d10
build_cmd=CARGO_BUILD_JOBS=6 cargo build --locked --offline
timestamp=2026-12-12T06:04:38-06:00
worktree=/home/gypsy/Documents/Projects/tara-review-3775b1a
```

## Disk / RAM (df/free before/after)

| Point | Disk avail (`/dev/nvme1n1p2`, 233G) | RAM available |
|---|---|---|
| Before gates (06:00 CST) | 16G (93%) | 11Gi / 14Gi |
| After cargo check | 15G (94%) | 11Gi |
| After cargo build | 9.2G (96%) | 10Gi |
| Before nextest | 9.6G (96%) | — |
| After nextest | **6.2G (98%) — below 8G stop threshold** | 11Gi |
| Final check | 6.2G (98%), `target/` = 7.7G | 11Gi |

Per assignment ("stop if disk <8G"), clippy was not started. No files were deleted to reclaim space (not authorized; other specialists may need the binary/target). Coordinator decision needed: free space elsewhere or accept clippy deferred, then run:
`cd ~/Documents/Projects/tara-review-3775b1a && CARGO_BUILD_JOBS=6 cargo clippy --locked --offline --all-targets -- -D warnings` with log to `evidence/test-gates/cargo-clippy.log`.

## Docs / QA inventory (from prior partial report, retained)

- `AGENTS.md` — Rust + pinned anomalyco/rune + rune-kit, no React/Electron/WebView; run cargo fmt/check/test; Rune inspector with project socket; no push/merge without authorization.
- `docs/Development Process.md` — small testable slice, separate worktree, failing tests first, fmt/compile/targeted+full tests/Clippy/Rune Inspector/visual renders, no personal data in Git.
- `docs/Independent Verification Request.md` — gates incl. `rune check --pins-only` (not in this assignment's run list, not run here) and `python3 scripts/qa-execution.py --binary target/debug/muse-inspired --out target/dot-execution-qa-new`.
- QA scripts present (listing only, none run by this specialist): Python `qa-execution.py`, `qa-frontend.py`, `qa-integrity.py`, `qa-intelligence.py`, `qa-job-preparation.py`, `qa-live.py`, `qa-personal.py`, `qa-public-web.py`, `qa-records.py`, `qa-release-hold.py`, `qa-resume-onboarding.py`, `qa-schedule-gui.py`, `qa-shared-tools.py`, `qa-suggestions.py`, `qa-tools.py`, `qa-workflow-starter.py`; shell `qa-advanced.sh`, `qa-browser-isolation.sh`, `qa-frontend.sh`, `launch-live-acceptance.sh`, `smoke-starter.sh`, `export-starter.sh`; other `build-agent-catalog.py`, `search-mcp.py`.


# Appendix D — Intelligent-resume code/security review (specialist report)

# T.A.R.A. Intelligent Resume — independent code/security review

- Candidate: `3775b1ad0cfcce4816caa90de6d53f2e6dd54d10`
- Base: `47ef0379cc23d63a46463ae516c0828a485ad4e1` (verified: candidate's sole parent)
- Worktree reviewed read-only: `~/Documents/Projects/tara-review-3775b1a` (detached, clean)
- Method: diff + surrounding-code reading over SSH. No cargo run, no production edits,
  no personal DB/resume/credentials, no live ChatGPT. Runtime claims in docs are
  treated as claims, not re-verified here.
- Prior Dot report read: `tara-independent-af29ce4/docs/TARA-af29ce4-Independent-Acceptance.md`
  (HOLD; ST-01 malformed DOCX, ST-02 approval-preview clipping).

## Verdict

**HOLD.** No Critical/High defect found in the new extraction boundary — approval,
claim revalidation, resume-only context, strict JSON parsing, grounding, explicit
human save and owner scoping are substantially well built. But Dot's ST-01 is
unfixed and now retains the malformed original, ST-02's clipping pattern is
reused for up-to-64 KiB resume approval text, the extraction payload namespace
can be minted by delegate/schedule/`/reason` paths (including cross-agent),
a corrupt original locks the whole Library UI, and retention/deletion (JB33)
remains open. Live extraction quality is untested by design.

## Diff stat (47ef037..3775b1a, 1 commit)

24 files changed, 1141 insertions(+), 44 deletions(-). Code: `src/resume_review.rs`
+374 (new), `src/ui/library.rs` +109, `src/library.rs` +96, `src/app.rs` +88,
`src/storage.rs` +54, `src/job_store.rs` +50, `src/runs.rs` +37, `src/ui/activity.rs`
+17, `src/resume.rs`/`src/records.rs`/`src/lib.rs` trivial. New QA script
`scripts/qa-resume-onboarding.py` +207, `docs/Intelligent Resume.md` +114.
`Cargo.toml`/`Cargo.lock`: `serde =1.0.230` (derive) promoted to direct dependency;
already in lockfile, no version change. **Provider files unchanged**
(`src/services/**` empty diff) — ChatGPT authorization is genuinely reused, not forked.

## Doc claims vs code

| Claim (docs/Intelligent Resume.md) | Code verdict |
|---|---|
| One atomic SQLite tx stores text + original + filename + independent SHA-256s | True. `library::insert` src/library.rs:148-186 inside Immediate tx src/storage.rs:257-262. Hashes at insert; verified on every `original()` read src/library.rs:200-208 and on export via expected-info compare src/app.rs:1608-1613. |
| Quotas 8 MiB doc / 64 KiB text / 32 MiB per agent / 128 MiB global / 48 items | True for originals src/library.rs:161-168, MAX_ITEMS :8, schema CHECK :44-49. But run context snapshots (full resume text per proposal) have **no quota** — see RR-09. |
| Original retrievable only for owning agent, rechecked on export, new 0600 file, no overwrite | Mostly true: owner join src/library.rs:200, `create_new`+mode 0600 unix :226-238. Caveats RR-08 (umask, non-unix, no parent fsync, partial file). |
| Removal removes original, invalidates resume, preserves draft IDs | True src/library.rs:278-288; resume row remains, `available=false` src/job_store.rs:160-170. History/snapshots remain (disclosed) — RR-04. |
| Not encrypted, no secure erasure, parser not a certified sandbox | Honest and accurate. No `secure_delete`/`journal_mode`/`synchronous` pragma anywhere (only `foreign_keys=ON` src/storage.rs:96); defaults apply. |
| Context = only exact extracted text + fixed instructions; no history/memory/grants/binary/tools | True for the legitimate path (proof below). **Not** true that only `/resume-extract` can create such a context — RR-02. |
| Only live selected ChatGPT plan accepted; no paid fallback | Configuration-shape only at proposal (live + client id + `https://api.openai.com/v1` + nonempty model src/runs.rs:248-267). Registration existence/scope/model availability checked only at dispatch src/services/chatgpt/runtime.rs:608-622. Fail-closed before send, but proposal-stage wording overclaims — RR-13. |
| Exact outgoing text + destination visible in Activity before approval; denial = no dispatch | Destination + instructions + JSON-escaped text rendered src/ui/activity.rs:300-362; denial/revoke transitions src/runs.rs:579-584, execute only `approved` :624-630. Visibility quality is RR-05. |
| Claim revalidates resume/profile/provider; stale cancels; no replay | True for settings/source/base: context equality re-derived at claim src/runs.rs:668-674. Vault session not revalidated until dispatch (fail-closed there). Expired running → `unknown`, never replayed :613-623. |
| Strict 8-key JSON; unknown/duplicate/missing/wrong-type/oversized/unsupported fail closed | True src/resume_review.rs:49-89. Duplicate keys: serde derive rejects duplicate fields (tested :361-373) — **not** last-wins. Unknown: `deny_unknown_fields` :54. Missing/wrong-type: required `String` fields :55-64. Body ≤100,000 B :50; each raw value ≤2048 B :80; control chars rejected after normalization :81. Trailing non-whitespace rejected by `serde_json::from_str` :65. Depth: unknown-field values go through IgnoredAny under serde_json's default recursion limit; known fields must be strings, so nested structures error immediately. No type coercion. |
| Each nonempty value a contiguous substring of whitespace-normalized resume | True :76-86, with lexical limits — RR-12. Doc honestly calls it a lexical guard, not semantic verification. |
| Review prefills, blank preserves, explicit save, lineage, recheck on save | True src/app.rs:1320-1351, src/storage.rs:363-383. No auto-apply path exists. No-op save provenance gap — RR-06. |
| Seven-field legacy arrays read with empty Summary, no rewrite/shift | True src/job_store.rs:82-86 (append at index 7 only). Downgrade not addressed — RR-07. |
| Completeness = 7 non-contact fields, rounded % | Correct src/job_store.rs:136-144. Rounding `(filled*100+3)/7` gives 0/14/29/43/57/71/86/100. Whitespace-only counts empty; contact (index 1) excluded; missing named src/ui/library.rs:442-472. |
| 155/155 tests, Clippy/fmt, native QA | Not re-run (serialized elsewhere). Test-content audit below. |
| "Valid document" import (JB02 evidence) | **False for ST-01 class**: malformed `[Content_Types].xml` still accepted — RR-01. |

## Positive controls verified by reading

- **Resume-only inference, proven**: proposal context built in
  `runs::reason_context` src/runs.rs:295-306 (fixed `INSTRUCTIONS`
  src/resume_review.rs:7, empty memory/trace/personal, `resume_data` from
  owner-scoped `source()` :31-45). `validate()` src/runs.rs:248-260 rejects any
  resume context with nonempty memory/personal, wrong instructions, non-live or
  non-ChatGPT provider, empty/>64 KiB/NUL text. Dispatch builds a single user
  message `user_prompt` = JSON-encoded string src/resume_review.rs:120-122,
  src/app.rs:2807-2824 (personal branch not taken; memory insert only if
  nonempty, which validation forbids). Provider body: model/input/store:false/
  stream/instructions, **no tools** src/services/chatgpt.rs:539-557. Original
  binary is never in history, context, or body.
- **Prompt injection containment**: instructions travel in the Responses
  `instructions` field (system-equivalent), resume as JSON-string user data;
  no tool access during extraction; output is inert until strict parse +
  grounding + explicit human save. Residual risk is planted/hidden resume text
  producing plausible-but-wrong excerpts the user must catch (RR-12).
- **Approval integrity**: digest over id/bot/chat/operation/target/payload/
  encoded context incl. full resume text src/runs.rs:397-411; decide requires
  exact snapshot equality + active bot = owner :564-600; claim re-derives
  context and cancels on any drift (provider settings, selected resume,
  availability/hash, candidate base) :656-674; review/save recheck run
  equality, bot, chat ownership, approval receipt, source, context shape
  src/resume_review.rs:90-119. Denied/revoked never claimed; running cannot be
  revoked but Stop marks uncertain/unknown src/app.rs:2680-2698.
- **Ownership/IDOR**: every new query is bot-scoped — library list/insert/remove
  src/library.rs:148-160,240-241,278-286; original join `l.bot_id=?` :200;
  resume row + library text src/job_store.rs:145-159; extraction command must
  name the bot's *currently selected* resume version, not any version
  src/resume_review.rs:36-38; Activity filtered to active bot
  src/ui/activity.rs:251; export checks section/media/active bot/live
  src/app.rs:1601-1607. Sole exception: candidate profile is global (RR-11).
- **Atomicity/crash windows**: import, migration, propose, decide, claim,
  finish, reviewed save are each single Immediate transactions
  (src/storage.rs:109-197,257-269,363-383,491-543; src/runs.rs:570-600,
  612-696,733-753). No temp-file/rename needed for BLOB storage; crash before
  commit rolls back, after commit is durable under SQLite default synchronous
  FULL (rollback-journal mode; no WAL configured). Import reads via NOFOLLOW fd
  with size recheck src/library.rs:51-78, hashes the exact bytes stored, and
  extracts from a clone of the same bytes :119-129 — no read/store skew.
  Quota check inside the Immediate tx, so concurrent imports serialize
  (second may fail busy at 250 ms timeout src/storage.rs:60-62 rather than
  exceed quota).
- **Restart recovery**: awaiting/approved proposals survive and revalidate at
  claim; running leases (300 s src/runs.rs:332) expire to `unknown` with no
  replay and late results rejected by claim+lease check :746; completed runs
  remain reviewable subject to source/base still current. Provider timeout
  90 s src/services/chatgpt/runtime.rs:628-629 is inside the lease.
- **Credential handling**: no new token storage; context/DB/activity hold only
  the registration `client_id`, model, base URL. Bearer token sent only to the
  constant `https://api.openai.com/v1/responses` src/services/chatgpt.rs:21,
  runtime.rs:637-641, https-only/no-proxy/no-redirect :623-631, after
  `session_for_inference` scope/refresh/can-infer checks
  src/services/chatgpt/identity.rs:703-725 and account model-availability
  check runtime.rs:616-622. Error bodies are bounded, discarded, and reduced
  to status/media/shape runtime.rs:502-527 — no resume echo. No logging macros
  in new code. API-key path unreachable for extraction (validate requires
  `chatgpt_client`), so no silent paid fallback.
- **Malformed rejection**: extension+magic dispatch, bounded parser subprocess
  (prlimit as/cpu/nofile, env cleared, fixed binaries, 5 s wall, 64 KiB output
  cap) src/resume.rs:44-117; DOCX duplicate-entry/entry-count/document-size/
  encryption-flag/DOCTYPE-ENTITY/root-namespace checks :14-33. ST-01 manifest
  content is the gap (RR-01).

## Confirmed defects / limitations

### RR-01 · Medium · ST-01 unfixed: malformed DOCX manifest accepted and original now retained
`src/resume.rs:18` checks `[Content_Types].xml` is *present*, never parses it or
its main-part mapping. The diff touches resume.rs only in the module comment.
Dot's reproduction (broken manifest, valid `word/document.xml`) therefore still
imports, and this candidate additionally retains the malformed original,
selects it as resume, and can send its extracted text for AI extraction.
Doc claim "imports a valid document" / JB02 evidence is overstated.
Repair: parse `[Content_Types].xml`, require the WordprocessingML main part
override for `/word/document.xml` (and relationship target if present), reject
otherwise with no Library entry; or explicitly label a salvage mode.
Regression: Dot's `invalid-manifest.docx` fixture + mismatched-content-type and
missing-rels variants; valid Word/LibreOffice/Google-export DOCX controls.

### RR-02 · Medium · Extraction payload namespace mintable by delegate/schedule/`/reason`
`runs::reason_context` src/runs.rs:295 treats *any* Reason payload starting
`TARA_RESUME_EXTRACT_V1 ` as extraction. Creators other than `/resume-extract`:
delegate child task text src/tools.rs:307 (recipient bot/chat, task approved by
sender — a task naming the *recipient's* selected resume id + candidate base
persists a snapshot of the recipient's resume text in their Activity, even if
denied, contradicting the delegate "only approved task text / no private source
context" contract), scheduled reason payloads src/schedule.rs:272 (headless
worker creates snapshots repeatedly), and literal `/reason TARA_RESUME_EXTRACT_V1 …`
src/app.rs:2372. Mitigations: proposal still needs explicit approval with the
resume text displayed, owner scoping holds, suggestions cannot create Reason
children (src/suggestions.rs:156-174) and plan payloads are prefixed
(src/plans.rs:196-204), so no silent dispatch. But origin is not authenticated.
Repair: gate context creation on an explicit origin (e.g. parameterize
`insert_proposal`/`reason_context` creation vs revalidation; reject PREFIX in
delegate/schedule/generic reason creation), or a dedicated operation variant.
Regression: delegate/schedule/`/reason` with PREFIX payload must not create
`resume_data`; legitimate `/resume-extract` still does; claim revalidation of
existing extraction runs still works.

### RR-03 · Medium · One corrupt original poisons the entire Library list; no UI recovery
`library::list` calls `original()` per entry and propagates hash-mismatch error
src/library.rs:273; `refresh_library` then clears all entries
src/app.rs:1282-1285. The corrupt item cannot be opened, exported, or removed
from the UI; unrelated items disappear too. Same path loads and SHA-256s every
original body (up to 32 MiB/agent) on every refresh just to build
`OriginalInfo`, discarding bytes — UI-thread jank (see also RR-14).
Repair: list query selects only name/sha256/size (no body, no hash verify);
surface per-entry integrity error state with Remove still available; verify
hashes on export/select/extract as now.
Regression: tamper one original's bytes/hash in a fixture DB; list still shows
other entries, corrupt entry flagged, removal succeeds, export/select fail.

### RR-04 · Medium · Retention: extraction snapshots/results/profile history have no deletion path; removal is not erasure
Every proposal persists full resume text in `agent_runs.context` (even denied),
results persist, candidate versions are immutable and capped at 200 with no
prune src/job_store.rs:15,107-112, lineage rows persist. Removing the Library
item deletes text+original rows only. No `secure_delete`, `auto_vacuum`, or WAL
checkpointing is configured, so deleted bytes remain in freelist pages and the
rollback journal until reuse; backups/VACUUM copies retain everything. Docs
and removal UI disclose this honestly, and JB33 (data rights) remains Open —
but it is a release gate for real resumes, not a footnote.
Repair: scoped delete for runs/snapshots/profile versions (with approval/audit
semantics), `PRAGMA secure_delete=ON` for the workspace or a vacuum-on-delete
flow, documented backup handling.
Regression: delete extraction history + original, then byte-scan DB file and
journal for synthetic resume markers; restart; integrity/FK checks pass.

### RR-05 · Medium · Approval "exact text" is JSON-escaped, up to 64 KiB, wrap-rendered (ST-02 pattern)
Activity renders `user_prompt(source)` — a JSON string with `\n` escapes —
in a single wrapped text element src/ui/activity.rs:301-302, with Approve/Deny
after the whole card :497-514. Unbroken tokens (URLs, base64, hidden-text
payloads) are exactly what Dot proved clips under `.wrap()` (ST-02); there is
no expand/scroll/copy affordance, and instructions are mislabeled "Exact bot
instructions" :347 although they are the fixed extraction instructions.
Hidden/white resume text is therefore easy to approve unseen.
Repair: render plain text (not JSON) in a bounded scrollable/copyable region
with character count + SHA-256 of outgoing text, separate destination/model/
registration fields, correct instruction label; ensure last character visible
at 390×900 and 1280×900.
Regression: native QA with 64 KiB resume incl. 436-char unbroken token and
hidden-text line; keyboard-only reach Approve/Deny; screenshot + tree assert
tail visible.

### RR-06 · Low · No-op reviewed save reports a new revision and records no provenance
If reviewed facts equal current facts, `save_candidate` returns Ok without a
new version src/job_store.rs:104-106; `save_reviewed_resume_profile` then skips
lineage src/storage.rs:377-380, while UI announces "Candidate revision saved"
src/app.rs:1376-1378. The same run can be re-reviewed indefinitely in this
state. Provenance also has no timestamp or per-field model-vs-user-edit record.
Repair: distinguish unchanged outcome in UI; record lineage against the
existing version or explicitly document no-op semantics.
Regression: save unchanged reviewed profile; assert notice + lineage behavior.

### RR-07 · Low · Migration is additive/idempotent but unversioned, unbacked-up, downgrade-unsafe
New tables via `CREATE TABLE IF NOT EXISTS` inside the single migration tx
src/library.rs:44-49, src/job_store.rs:51-55, src/storage.rs:170-196 — atomic
and re-runnable; component-count fast path bumped 32→34 src/storage.rs:100.
But `user_version` stays 11, no pre-migration backup is taken (Napkin rule),
schema *shape* is not validated (a wrong-shaped table with the right name
passes the count), and downgrading after an 8-field save breaks the old binary:
old `candidate()` requires exactly 7 fields, old resume hash is text-only so
combined-hash resumes read unavailable, old Library delete relies on FK cascade
for originals. Legacy 7-field read itself is correct and non-rewriting.
Repair: document downgrade as unsupported or bump a component version; take a
bounded backup before first migration on an existing DB; validate new-table
columns in the fast path.
Regression: open a populated pre-candidate DB fixture (real old schema, not
inserted 7-field row), migrate twice, kill mid-migration, verify data +
integrity; wrong-shaped table fixture fails closed with a clear error.

### RR-08 · Low · Export durability/partial-file and silent-guard edges
`export_original` src/library.rs:221-239: `create_new` correctly refuses
existing files and symlinks (O_EXCL) and syncs file contents, but does not
fsync the parent directory (directory entry may not survive crash), leaves a
partial file on write failure (error admits it; retry to same path then fails
no-overwrite), mode 0600 is subject to umask and absent on non-unix, and
`export_original_document` silently returns if bot/section/media/live changed
while the save dialog was open src/app.rs:1601-1607. Path-based parent-symlink
swap between dialog and open is not defended (local-attacker model; low).
Repair: fsync parent dir on unix, chmod 0600 after create, unlink partial file
on failure (only the file just created), surface guard failures as errors.
Regression: export to existing file/symlink/dir, simulated write failure,
umask 0777, bot switch during dialog.

### RR-09 · Low · Unbounded snapshot accumulation; quota error message omits original quotas
No cap on `agent_runs` count or context/result bytes: repeated proposals
(incl. recurring schedule via RR-02) each store up to 64 KiB text + up to
2 MiB result src/runs.rs:736. Original-import quota failure tells the user to
check "the 48-item limit" src/app.rs:1589-1591, never mentioning 32/128 MiB.
Repair: retention cap/prune for terminal extraction runs (with RR-04), specific
quota error text.
Regression: fill per-agent quota with synthetic originals; assert message;
create N denied extractions; assert retention bound.

### RR-10 · Low · Literal NUL byte in src/runs.rs makes the file binary to tooling
src/runs.rs:251 contains a raw 0x00 inside the char literal instead of `'\0'`
(compare src/resume_review.rs:41). `file` reports "data", grep treats the file
as binary — review/search/audit tooling silently skips the approval/claim core.
Repair: replace with `'\0'`; add a CI check for NUL bytes in source.
Regression: `grep -c` / file-type check in QA script.

### RR-11 · Low · Candidate profile is global across agents while resumes are per-agent
`candidate()` has no bot scope src/job_store.rs:70-93; `snapshot(bot)` mixes
global candidate with per-bot resume/drafts :544-550. Extraction approved under
agent A rewrites the profile shown under every agent and stales other agents'
pinned drafts; any agent's job panel displays the full profile. This predates
the candidate and may be intended shared-profile design (Master Spec: shared
profile service), but the extraction docs/UI ("this agent's files", "Private
local profile") do not state it.
Repair: document explicitly, or scope candidate per bot with migration.
Regression: two-bot fixture asserting intended visibility either way.

### RR-12 · Low · Grounding is lexical: wrong-section, sub-word, cross-line and planted excerpts pass
Substring check src/resume_review.rs:82 has no word boundaries ("Rust" inside
"Trust"), no section awareness (a reference's name can fill `name`, an objective
line can fill `summary`), and whitespace normalization joins lines so excerpts
can span section boundaries. Hidden text (PDF white-on-white, DOCX `w:vanish`)
is extracted and can supply excerpts; conversely DOCX headers/footers/comments
and PDF annotations are not extracted, so real contact data can be missed.
Doc discloses the lexical nature; human review is the real control, weakened by
prefill-overwrite with no per-field accept/reject or change highlighting
src/app.rs:1343-1345 (blank preserves, nonempty replaces existing facts).
Repair: word-boundary matching, per-field diff/accept UI, flag hidden-text
extraction if detectable.
Regression: parse tests for sub-word/cross-section excerpts; native review
shows changed fields distinctly.

### RR-13 · Low · Proposal accepts unusable ChatGPT configuration; failure surfaces only at dispatch
A live config with any nonempty client id/model and the fixed base URL creates
a proposal even if the registration was revoked/deleted or the model is not on
the account; the user approves, then dispatch fails in
`session_for_inference`/model check (fail-closed, no send, no fallback — good),
but the proposal error text claims an "authorized ChatGPT plan/model" is
required at creation src/app.rs:2579-2580, implying creation validated it.
Repair: validate registration presence at proposal/claim (without token use)
or reword.
Regression: synthetic revoked registration + unavailable model fixtures.

### RR-14 · Low · Performance: full-body hashing on refresh, full-text cards, UI-thread parsing
Covered partly in RR-03. Additionally Activity builds a card with full resume
text + result for every run of the active bot src/ui/activity.rs:251-515 and
`list_checked` loads all runs/contexts/results src/runs.rs:417-437; import runs
the parser subprocess synchronously on the UI thread (up to 5 s) and clones the
8 MiB original src/library.rs:120-121, src/app.rs:1574-1586. Acceptable at
personal scale, janky at quota scale.
Repair: metadata-only list (RR-03), collapse/paginate run cards, background
import.
Regression: timing fixture at 32 MiB originals / 100 extraction runs.

### RR-15 · Low · QA script assertions weaker than doc summary
`scripts/qa-resume-onboarding.py`: second export to the same target asserts
bytes unchanged :137-140 — identical bytes, so an overwrite would pass; no
error/mtime/inode check. Only 390×900, no keyboard-only path, no quota/
malformed/cross-agent/denial/stale native coverage; review fixture is
pre-completed synthetic state. Unit export no-overwrite test
(src/resume_review.rs:193-196) is sound; the native claim "exact
export/no-overwrite" rests on the weak script assertion.
Repair: export different bytes second time / assert error text + inode+mtime;
add 1280×900 and keyboard journey.

## Suspected risks (need runtime proof)

- **S1 Approval clipping**: ST-02 mechanism applied to resume text (RR-05) —
  reproduce with unbroken-token resume at both widths before release.
- **S2 Live JSON reliability**: no structured-output schema, temperature, or
  `max_output_tokens` in the request src/services/chatgpt.rs:552; markdown
  fences, one >2048 B field, or >100 KB output reject the whole extraction
  with a generic error and no repair/retry path. Long resumes (64 KiB text,
  JSON-escaped larger) may exceed model context with no pre-approval warning.
  Live quality/latency explicitly untested.
- **S3 Lease vs refresh**: 300 s lease vs token refresh + models call + 90 s
  inference timeout; a slow refresh could let a legitimate completion arrive
  after lease expiry and be discarded as `unknown`.
- **S4 Approved-run auto-dispatch on reopen**: durable approval dispatches via
  poll after restart without fresh confirmation (by design for durable runs);
  confirm this is intended for resume disclosure specifically.
- **S5 DB file/dir permissions**: DB created 0600 src/storage.rs:75-85 but a
  pre-existing DB file's mode is not tightened and the parent dir is
  `create_dir_all` default; originals inherit whatever protection exists.
- **S6 Accessibility**: completeness bar has no progressbar role (percent text
  present src/ui/library.rs:449-462); new buttons rely on default heights;
  muted detail text contrast unverified; candidate fields are single-line
  inputs for 2048-byte experience/summary values.
- **S7 Duplicate escaped JSON keys** (`"name"` vs `"\u006eame"`) in model
  output: expected rejected by serde derive, untested. Stored-context
  duplicate/unknown keys decode last-wins/ignored src/runs.rs:209-239, but
  approval digest is computed over the decoded struct, so post-approval
  tampering still mismatches at claim.

## Untested (by design or omission)

Live ChatGPT extraction quality/latency, actual renewal/revocation during a
run, real ATS upload, encrypted storage, history deletion, OS screen reader,
real file chooser, non-Linux export/import (symlink following on non-unix
src/library.rs:64-65), scanned/encrypted PDF handling beyond error text.

## Tests added in diff — what they actually assert

Three tests in src/resume_review.rs:123-374 plus a drop-table tweak
src/records.rs:634.

- `strict_grounding_and_shape` :127-140 — happy path, unsupported excerpt,
  unknown key, non-JSON. Sound but narrow.
- `duplicate_missing_and_wrong_type_are_rejected` :361-373 — duplicate key
  rejected (proves serde derive, not last-wins), missing key, null value.
- `document_originals_and_extraction_review_are_versioned_and_restart_safe`
  :143-359 — one mega-test: legacy 7-field insert → Summary empty,
  completeness (2,7,29); DOCX import, hash equality, byte-exact original,
  wrong-bot original = None; export + second-export error; select resume,
  combined hash ≠ text hash; offline provider creates no proposal/run; synthetic
  ChatGPT config proposal context exact (resume text, instructions, empty
  memory/personal/trace); deny → execute Idle; approve → claim → injected
  completion; wrong-bot suggestions error; forged result error; profile
  unchanged before save; review prefill preserves prior experience; explicit
  save → new version, Summary, completeness (4,7,57), lineage run id;
  re-review after save fails; restart preserves original + candidate; approve
  then remove original → execute Changed, run Cancelled, resume unavailable.
  This genuinely covers the doc's test claim list at unit level. Weaknesses:
  denial proves no claim, not no network (no dispatch counter); legacy shape
  is simulated inside the new schema, not an old-schema DB open; PDF original
  retention only in QA script; temp dir keyed by pid; opt-in
  `TARA_RESUME_NATIVE_FIXTURE` VACUUM INTO inside a test :264-275 (guarded by
  filename + non-existence, synthetic only).

Missing regression tests (priority order): ST-01 manifest fixture; PREFIX via
delegate/schedule/`/reason`; corrupt-original list/removal; quota boundaries
(per-agent/global/item) + concurrent import; export symlink/mode/partial/
parent-fsync; hash-tamper on select/extract/export; provider changed/revoked/
API-key config at claim; profile changed between proposal→claim→review→save
(each boundary separately); revoke before claim; interrupted running lease
expiry + late finish; restart with awaiting/approved/completed extraction;
text-only resume extraction; no-candidate (base 0) extraction save; empty-name
suggestion save failure; JSON trailing data/markdown/oversized field+body/
control chars/escaped duplicate key/sub-word excerpt; completeness all counts
0–7 + contact-only; old-schema DB migration + downgrade behavior; approval
card tail visibility at two widths, keyboard-only review/save.

## Recommended repair order

1. RR-01 manifest validation + fixture (Dot HOLD gate).
2. RR-05 approval text visibility + RR-15 QA strengthening (Dot ST-02 gate).
3. RR-02 payload-origin gating.
4. RR-03 metadata-only library list with per-entry integrity state.
5. RR-04 deletion/retention scope decision (JB33) before real-resume use.
6. RR-06/07/08/09/10 small fixes; RR-11/12/13/14 documentation or UX.
7. Independent retest on the repaired exact commit, incl. live extraction only
   with explicit owner authorization. Preserve HOLD until then.
