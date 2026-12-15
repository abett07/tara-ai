# T.A.R.A. — Task Automation & Reasoning Assistant

A local-first, native AI companion workspace built in Rust with Rune and Rune Kit. T.A.R.A. brings conversation, personal assistance, specialist agents, reviewed task automation and domain workflows into one application rather than separate app-like products.

> **Development preview — RELEASE HOLD.** The build-first integration branch contains substantial working local functionality, but it is not an independently accepted, production-ready release. External authority remains default-deny.

## Parked 2026-12-15 — resume from here

**Status: PARKED by owner Abett on 2026-12-15. Release HOLD, not release-ready. Resume from exactly this point; do not restart from scratch.**

- Lead branch: `integration/build-first` (park commit on top of `8963c4308ff4ea8d25affc67595d535cf98bd5d0`), tag `park-2026-12-15`.
- Production branch: `feat/p1-phase1-completion` at `3c1153c` (untouched). Candidate pin: `ddfdc2a`.
- Coordination snapshot: `docs/park-2026-12-15/STATE.md`, STATE rev 1610 (2026-12-15 05:01 CST by Muse2 (coordinator, parity100 inventory done credit0, strictP0 4/10, RELEASE HOLD)), snapshot sha256 `262587fbe45a2ec4cd931010e8bbcadc5a9f8d619b2cc00a78c5abb4ae38dd0c`. Task files: `docs/park-2026-12-15/tasks/` (77 files). Evidence index (names/sizes only, 4246 entries; full evidence stayed on the Gypsy workstation frr drive): `docs/park-2026-12-15/EVIDENCE-INDEX.md`.
- Strict P0: **4/10 (M1+G2+G3+M4)**, credit only with dual-verdict evidence. Requirements (req262): Completed 29 / Partial 118 / Missing 102 / Deferred 13.
- Sole heavy-build order: **M2 -> G1 -> A1 -> M3/I2**. One heavy build at a time; host guard PASSx2 before any heavy claim.
- Blockers at park: M2 admission 0/2 (repin-dualclose + release-final absent); I1 env6 0/6, D5 0/2; A1 screenshots 0/3, restore FAIL, provenance unproven; M3/I2 live receipts absent (env provisioned mode600, re-pin required before execute).
- M2 signer/Brave grant: **APPROVED by owner 2026-12-15 04:57 CST** (STATE rev1607). Scope: serial integrate `8db3311 -> bc7137b -> 3970919`, sole-heavy requal, Brave pin only in isolated HOME/config, native + GUI rotation receipts, dual adjudication before credit. Signer private material is never read/printed (stat/mode only).
- Reference parity owner rule (2026-12-15, STATE rev1609, avatar excluded): parity acceptance must be **100%** for credit; partial parity = credit 0; threshold never lowered. Parity inventory rev1610: 31 non-avatar functions graded 53.7% baseline, PASS-with-evidence 0/31, 395 controls PASS proven on lead 0/395, 240 render cells NOT_RUN. Frontend figures ~90/100 implementation and ~65/100 integrated+QA-accepted are **estimates, not acceptance**.
- Dirty worktrees at park: 89 of 499. Every uncommitted diff was saved as a patch in `docs/park-2026-12-15/dirty-patches/` with `dirty-inventory.md` / `dirty-inventory.json` (branch, head, changed counts). Reapply a patch only on its recorded branch/head.
- Owner queue: signing-key removal/rotation and Composio key rotation (metadata only, never read/print secrets), OAuth/live receipts, art approval, Dot visual QA.
- Muse2 coordinator cron was paused at park; re-enable only on owner instruction.

### Resume steps

```bash
git clone git@github.com:abett07/tara-ai.git
cd tara-ai
git fetch --all --tags
git checkout integration/build-first   # or: git checkout park-2026-12-15
# read docs/park-2026-12-15/STATE.md (rev 1610) and docs/park-2026-12-15/tasks/MUSE2-CODING.md first
cargo fmt --check
cargo check --locked --offline --all-targets
cargo test --locked --offline
```

Then continue the sole order M2 -> G1 -> A1 -> M3/I2 under the host-overload guard, with dual verdicts before any P0 credit. No merge/push/deploy/production touch without explicit owner approval.

## Development checkpoint

As of 2026-12-14 (CST), the integrated source checkpoint is `5031e09` on `integration/build-first`; README-only checkpoint follows the qualified source. Release remains HOLD.

| Item | Verified status |
|---|---|
| Rust library regression | **1399 passed**, 0 failed, 7 ignored; exact prior test identities retained, unique names, locked offline full regression. |
| Locked offline Cargo / Node / native build | fmt/check and full regression PASS. Four exact source pins qualified with fresh package-clean lib+bin provenance and Node39/39 each; final archive SHA-256 19e2e1d71aa11ad6827564acfdc8391ec86903b890795e9a6e1beeb660c2c66e. Independent runtime acceptance pending. |
| M1 / I1 | Actual old-pin Strata wire fully framed terminal, DONE and EOF at 0.651s while app stalled after first delta. New terminal-before-runtime-shutdown and 100ms active drain, HTTP1.0 regression PASS. Historical exact 0bfa707 native Retry persisted 19 with two claims, closed receipt and cold reopen PASS; current-pin retest pending. |
| M2 | Reliable custody acknowledgments, 44px stacked controls, release focus and active drain implemented. Historical exact 0bfa707 native synthetic verdicts: {'1440': {'PASS': 7}, '390': {'PASS': 7}}; current-pin retest pending. No real external account, reviewed semantic input or egress acceptance. |
| A1 | Host reduced-motion/visibility wiring retained, portal actual reduced-motion value0, enable-animations true; physical preference toggle and minimize not qualified. Actual compositor probe: {"binary_sha256":"4da6bb4f90b95e1894848eb230c81483b360ad4465c0bc4a7f0837986a6b7ed4","actual_wayland":true,"physical_minimize_restore":false,"system_preference_changed":false,"active":{"duration":3.0,"cpu_seconds":2.17,"rss_kib":296816,"threads":19},"paused":{"duration":3.0,"cpu_seconds":0.21,"rss_kib":296912,"threads":19},"actual_native_pause":true,"scope":"Actual compositor and app-local animation pause/resource samples; not physical OS setting toggle or minimize."} |
| M3 / Gmail / I2 / Orbit | No dedicated test account binding or key in current environment; prior Gmail consent returned no grant, Groq Free plan confirmation retained but no verified actual route or cost, native Composio read/revoke and real persistent Orbit login unverified |
| M4 / G1 | Prior exact 9bd0f1c independent Dot PASS (G1 core); Muse1 has not awarded second independent full verdict. Formal strict credit remains 0/10 |
| G2 / G3 | Combined G2 interval/cron unknown-outcome and historical recurrence fences: 3/3 regression tests PASS; unknown outcomes pause, block replay and deny ordinary resume. Prior G3 builder approval/create remains; fresh native/Dot interval retest and real login remain open. |
| Recovered originals | 26 inactive packages, 703 unique parts, 682 file hashes verified; 4832 mocked passes, 5 skipped |
| SR106 | Original-preserving inactive overlay 307/307 mock tests |
| Missing originals | SR108 14/36, parts15–36 missing; SR106/107/125/225/226/229 originals absent |
| Production | `3c1153c` clean, unchanged |
| Release | **HOLD** |

**Integration gate status:** LOOPBREAK-0016 exact serial source stack 47e8854 → a125bb7 → 7196dbc → 5031e09 qualified; Option A source checker PASS, fresh production lib/bin provenance and Node39/39 all four pins, final Rust 1388/0/7, fmt/check PASS. README-only checkpoint; no independent runtime credit inferred. Evidence: `evidence/owner-loopbreak0016/`. Strict P0 0/10; production untouched; release HOLD.

Research: exact installed Strata server framing compared to native receiver, Rune headless/event timer and native viewer queue reviewed. Custody acknowledgments are reliable rather than best-effort frame traffic. Active timer drains only while asynchronous work is present; idle timer canceled. Current repairs do not prove the exact original app stall cause unless the actual local model rerun succeeds. Official Composio account and revoke, Google desktop OAuth/PKCE, Groq Free quota/billing, and Playwright isolated authenticated state contracts reviewed; no credential, consent or billing guard bypass. Dedicated test identity and real authorization are external prerequisites, not simulated completions. See evidence/owner-mega-rev531/research/official-contracts.md and native-summary.json. Previous exact-pin positive runtime and defect evidence preserved under evidence/owner-mega-rev520/ and evidence/dot-qa/q9bd.eFCH/. Current independent all-lane dual acceptance not established. Planning register C29/P118/M102/D13, Batch10 2/10, strict P0 0/10.

The historical independent source-requirement reconciliation (2026-12-12) classified 22 completed, 125 partial, 108 missing and 7 deferred out of 262 original requirements. Owner scope reconciliation moved six excluded IDs from Missing to Deferred (249 active). The owner planning roll-forward after Batch A/B and two accepted Batch 10 credits (SR-138, SR-204) is **29 completed, 118 partial, 102 missing, 13 deferred**; Batch 10 **2/10** and primary lane closure **0/10**. These are planning counts, not a newly reconciled independent per-ID ledger. No additional credit is inferred from the integrations or engineering test totals. The separate 34-point Job Buddy matrix is not added to the original requirement count.

See the [Master Spec](docs/Master%20Spec.md), [requirements register](docs/Requirements.md), [Job Buddy parity matrix](docs/JOB_BUDDY_PARITY.md), [Progress](docs/Progress.md) and [current build-first queue](docs/Build-first%20Queue%20rev180.md).

## Implemented capabilities and boundaries

The following are integrated capabilities with varying levels of local, synthetic or separately authorized live evidence. They are not claims of full reference-product parity.

| Area | Current implementation |
|---|---|
| Native workspace | Agent-owned chats, search, linked side chats, archives, replies, themes, avatars, responsive navigation, Goals, Activity, Library and Spaces. Demo data is explicit and separate from saved workspaces. |
| Agent catalog and builder | Offline specialist catalog, editable identities and Soul, hidden agents, reviewed local and AI-assisted drafts, durable versioned template library and reviewed historical restoration, portable templates and reviewed sharing with source-side provenance retirement (recipient copies retained). |
| Team coordination | Explicit recipient handoffs, group discussion and membership with immutable audience lifecycle receipts, reviewed result sharing and local excerpt withdrawal, ordered plans with reviewed permanent stop receipts, supervised dependency batches, bounded retries, synthesis and permanent batch stop. Independent recipient work is not recalled. |
| Memory and personal context | Scoped private memory, reviewed suggestions, explicit sharing and expiry, grant inventory, revision history and reviewed restoration, private goals/preferences and goal-item histories with reviewed restoration, and project revision restoration and scoped status grants. No automatic sharing or resurrection of suppressed memory. |
| Jobs | Saved public source records and discovery, candidate/resume preparation and reviewed resume selection history/restoration, local match evidence, candidate revision restoration, reviewed shortlists, reviewed visibility history, local application tracking, reviewed local preparation cancellation and synthetic ATS review/receipt workflows. No automatic employer submission or real authenticated browser acceptance. |
| Scheduling and routines | Reviewed scheduled proposals and exact pause/resume/cancel receipts, finite local note/checklist routines, durable occurrence and replacement history, future-only routine hold/resume, local event routing and reviewed permanent milestone-trigger and synthetic fixture source stops, briefing and dashboard refresh lifecycle, reviewed local deadline inbox and generic desktop alert policy/claim history. Scheduling does not confer approval for external actions. |
| Connectors | Trusted loopback MCP with exact endpoint/tool restrictions; Gmail metadata and Calendar read-only lifecycle/history with bounded receipt checks; synthetic Drive/Sheets projection, synthetic Composio discovery and tested local backend receipt boundaries. No live Composio or Notion integration, general write permission, automatic cloud sync or broad live connector parity. |
| Artifacts and dashboards | Reviewed local Library copy removal/dependency receipts, plain-document revision history/restoration, local structured documents/decks, tables and formulas with immutable history and reviewed restoration, reviewed copies and exports, bounded revision history and restoration, dashboard metrics, filters, reviewed layout and configuration restoration, and refresh history. Native PDF/Office export paths have bounded implementation; independent acceptance remains open. |
| Domain workflows | Reviewed local evidence reports, meetings, content plans, budgets, invoices, prospect and product comparisons, grocery aggregation, bill comparisons, travel itineraries, campaign performance, exact-source sales performance, customer-response preparation, order/return observations, event logistics drafts, insurance term organization, learning plans, meal/grocery plans, fitness activity observations, gift/occasion plans, appointment preparation, travel option observations, inventory observations, expense observations, household responsibilities and habit observations using explicitly supplied inputs. No automatic live monitoring, outreach, bookings or purchases. |
| Permissions and security | Default-deny registered operations, exact one-use approvals, immediate workspace pause and reviewed resume receipts, selected-agent operation/resource restrictions, reviewed local preflight policy transitions and durable queue evidence. These are not an OS sandbox or independent security-agent attestation. |
| Computer/browser | Synthetic fixture session leases/history and isolated HTTP/TLS mediator prototypes with deny tests. Real external browser/OS isolation, enforcing profile acceptance, public egress and credential custody remain blocked. |

Selected agent instructions and authorized context are data for the configured provider, not execution authority. The offline mock is scripted. Native previews and synthetic fixtures do not establish live service connections.

### Recent integrated slices

| Slice | Feature | Code commit | Full Rust regression |
|---|---|---|---|
| #67 | Reviewed local campaign performance | `2407976` | 761/761 |
| #68 | Permanent team-batch stop | `a8b9daa` | 774/774 |
| #69 | Candidate revision history and restore | `0f3c18b` | 768/768 |
| #70 | Scoped memory revision history and restore | `c27c5b2` | 781/781 |
| #71 | Finite routine hold and future-only resume | `d32c1e1` | 789/789 |
| #72 | Structured artifact revision history and restore | `121cea3` | 795/795 |
| #72 follow-up | Exact artifact/chat restoration callback fence | `b47b69f` | 795/795 |
| #73 | Reviewed preflight policy transitions and exact queue history | `696de13` | 796/796 |
| #75 | Resume selection history and reviewed restore | `1ae8a2c` | 805/805 |
| #78 | Immutable table and formula revision history | `565ac9a` | 817/817 |
| #76 | Private personal record history and reviewed restore | `16685e0` | 825/825 |
| #74 | Reviewed group discussion lifecycle and audience history | `742e79f` | 832/832 |
| #77 | Reviewed scheduled-proposal lifecycle and receipts | `7db2f0d` | 842/842 |
| #79 | Reviewed local Library removal and dependency receipts | `c42eab2` | 845/845 |
| #82 | Reviewed saved-job visibility history | `f434e4c` | 852/852 |
| #80 | Reviewed project revision restoration | `831bb97` | 858/858 |
| #81 | Reviewed permanent ordered-plan stop | `92a63df` | 867/867 |
| #83 | Reviewed dashboard configuration restoration | `18b1b09` | 879/879 |
| #84 | Reviewed historical agent-template restoration | `9d7b441` | 888/888 |
| #85 | Immediate workspace pause receipts and reviewed resume | `b4215f7` | 892/892 |
| #87 | Reviewed shared handoff excerpt withdrawal | `21d94f4` | 902/902 |
| #88 | Plain-document revision history and restore | `5ff2de5` | 910/910 |
| #86 | Reviewed permanent milestone-trigger stop | `37fb424` | 922/922 |
| #89 | Reviewed dashboard layout revision restoration | `db335eb` | 939/939 |
| #90 | Reviewed local application preparation cancellation | `e067dad` | 946/946 |
| #91 | Reviewed exact-source local sales performance | `0b637d2` | 950/950 |
| #92 | Reviewed permanent synthetic source stop | `ed84074` | 953/953 |
| #93 | Reviewed private goal item revision history | `7c84bd2` | 956/956 |
| #94 | Reviewed local deadline inbox lifecycle | `b5bae97` | 958/958 |
| #95 | Reviewed desktop alert policy and delivery history | `872a64d` | 961/961 |
| #96 | Reviewed source-side template provenance retirement | `14204eb` | 963/963 |
| #97 | Reviewed local customer-response preparation | `9c72147` | 964/964 |
| #98 | Reviewed local order and return observations | `09020d7` | 965/965 |
| #99 | Reviewed local event logistics draft | `1cdea50` | 966/966 |
| #100 | Reviewed local insurance term organization | `c2d8358` | 967/967 |
| #101 | Reviewed local learning plan | `8ec265a` | 968/968 |
| #102 | Reviewed local meal and grocery plan | `97fbed9` | 969/969 |
| #103 | Reviewed local fitness activity observations | `328a6be` | 970/970 |
| #104 | Reviewed local gift and occasion plan | `c6e20c0` | 971/971 |
| #110 | Reviewed local appointment preparation | `401fcf9` | 972/972 |
| #111 | Reviewed local travel option observations | `ba155d3` | 973/973 |
| #112 | Reviewed local inventory observations | `af7e864` | 974/974 |
| #113 | Reviewed local expense observations | `5b6e2ed` | 975/975 |
| #114 | Reviewed local household responsibilities | `deb176c` | 976/976 |
| #115 | Reviewed local habit observations | `43cc038` | 980/980 |
| #116 | Reviewed local report historical provenance | `5dfc4a2` | 981/981 |
| #117 | Reviewed planning integrity | `c82e01c` | 981/981 |
| #118 | Reviewed planning historical provenance | `3338a0f` | 981/981 |
| #119 | Grounded evidence brief review integrity | `e05f891` | 981/981 |
| #120 | Grounded evidence brief historical provenance | `9145375` | 981/981 |
| #121 | Reviewed budget report integrity | `77fb788` | 981/981 |
| #105 | SR-138 native pitch decks | `3f14418` | 988/988 |
| #106 | SR-151 reusable calculator | `1c2eed8` | 994/994 |
| #107 | SR-203 local grocery/cart draft | `76adaf6` | 1005/1005 |
| #108 | SR-204 recipe revisions and weekly plans | `03d98a2` | 1011/1011 |
| #109 | SR-207 private fitness goal tracking | `0edc3eb` | 1018/1018 |
| #122 | SR-141 interactive dashboard selections | `832f448` | 1031/1031 |
| #123 | SR-210 local itinerary planning | `cce6a6a` | 1040/1040 |
| #124 | SR-216 personalized learning plan | `43b9df0` | 1050/1050 |
| #125 | SR-164 typed GitHub review contract | `3579d80` | 1054/1054 |
| #126 | SR-045 semantic browser action contract and native deny gate | `0a9bf83` | 1069/1069 |
| #127 | SR-142 living pages and reviewed refresh | `e967c90` | 1082/1082 |
| #128 | SR-144 personalized dashboard arrangements | `6bad331` | 1096/1096 |
| #129 | SR-122 local event planning | `303fea8` | 1109/1109 |
| #130 | SR-238 bounded custom denial rules | `c0743af` | 1120/1120 |
| #131 | SR-049 reviewed browser handoff contract and native denial | `fa2deba` | 1128/1128 |
| #132 | SR-153 native reviewed inventory dashboard | `a76f987` | 1139/1139 |
| #133 | SR-209 native reviewed travel research and source receipts | `4c40968` | 1150/1150 |
| #134 | SR-236 independent review requirement and approval fence | `13d59a9` | 1159/1159 |
| #135 | SR-029 bounded specialist dispatch and claim receipts | `72c6e50` | 1166/1166 |
| #136 | SR-055 reviewed local skill inventory and invocation denial | `9ac0811` | 1175/1175 |
| #137 | SR-207 exact private fitness binding recovery | `7ed048a` | 1176/1176 |
| #138 | SR-215 reviewed one-shot local occasion reminder | `8d537cd` | 1177/1177 |

All listed full regressions had seven opt-in tests skipped. The #69 patch was integrated before #68. The #74–78 batch is shown in actual integration order: #75, #78, #76, #74, #77.

### Current batch — integrated, independent acceptance pending

Previous five Codex slices: [SR-138 pitch decks](docs/SR-138%20Pitch%20Deck%20Closure%20Evidence.md), [SR-151 calculator](docs/SR-151%20Calculator%20Closure%20Evidence.md), [SR-203 local grocery/cart](docs/SR-203%20Grocery%20Cart%20Closure%20Evidence.md), [SR-204 recipe/weekly plans](docs/SR-204%20Recipe%20Plan%20Closure%20Evidence.md) and [SR-207 fitness goals](docs/SR-207%20Fitness%20Goal%20Closure%20Evidence.md). External merchant cart, broader custom interfaces, physical UI/file-picker and stale fitness goal recovery remain open.

Batch A: [SR-141 interactive reports](docs/SR-141%20Interactive%20Report%20Evidence.md), [SR-210 itineraries](docs/SR-210%20Itinerary%20Evidence.md), [SR-216 learning plans](docs/SR-216%20Personalized%20Learning%20Plan%20Evidence.md), [SR-164 GitHub](docs/SR-164%20GitHub%20Contract%20Evidence.md) and [SR-045 browser input](docs/SR-045%20Browser%20Action%20Contract%20Evidence.md). First three have disposable native headless lifecycle and independent export inspection; GitHub is a synthetic claim/receipt workflow, not provider execution; browser input contract is integrated with native fail-closed denial, not a functioning automated browser worker. External GitHub identity/private/ref/write access, trusted semantic browser worker evidence and enforcing security remain blocked. Dot subsequently accepted the three local native slices as Completed; the GitHub and browser slices remain Partial. Batch B and C integrated as described below. [Owner scope exclusions](docs/Owner%20Scope%20Deferrals%20rev204.md) apply to all active queues.

Batch B: [SR-142 living pages](docs/SR-142%20Living%20Page%20Evidence.md), [SR-144 personalized dashboards](docs/SR-144%20Dashboard%20Arrangement%20Evidence.md), [SR-122 local events](docs/SR-122%20Local%20Event%20Planning%20Evidence.md), [SR-238 custom deny rules](docs/SR-238%20Custom%20Safety%20Rule%20Evidence.md) and [SR-049 browser handoff](docs/SR-049%20Browser%20Handoff%20Evidence.md). B1/B2 local native lifecycles and independent export inspection; B3 local event receipts, no provider write; B4 bounded denial on registered durable tool operations only, no new grants or OS enforcement; B5 typed handoff contract and native denial only, no trusted worker or real handoff. Dot subsequently accepted B1/B2 as Completed; B3/B4/B5 remain Partial. No deployment. Physical native acceptance remains outstanding. Owner future provider/CLI and adaptable local inference plans remain parked.

Batch C: [SR-153 inventory dashboard](docs/SR-153%20Inventory%20Dashboard%20Evidence.md), [SR-209 travel research](docs/SR-209%20Travel%20Research%20Evidence.md), [SR-236 independent review](docs/SR-236%20Independent%20Review%20Evidence.md), [SR-029 specialist dispatch](docs/SR-029%20Specialist%20Execution%20Evidence.md) and [SR-055 installed skills](docs/SR-055%20Installed%20Skill%20Evidence.md). C1 local native inventory lifecycle; C2 supplied/approved-page evidence only; C3 independent review requirement and fail-closed approval, no independent executor; C4 exact shared claim/finish/cancel receipts with synthetic outcomes, no overlapping live provider work; C5 explicitly reviewed local inventory inspection and invocation contract fixtures, no accepted local runner or durable invocation ledger. Actual live execution/installed-worker acceptance remains outstanding. No Batch C completion claim; independent acceptance pending.

Lead follow-ups: [SR-207 fitness binding recovery](docs/SR-207%20Fitness%20Goal%20Closure%20Evidence.md) retains exact observation values and only rebinds an unchanged verified source to the same private goal; changed/missing source and Space-bound recovery remain denied. [SR-215 occasion reminder](docs/Reviewed%20Local%20Gift%20Plan.md) saves a separately reviewed one-shot fixed-offset local Activity reminder from an original gift-plan snapshot; due worker tick creates an awaiting-approval note proposal only. No notification delivery, purchase or external effect claimed. Batch D (SR-031/069/137/152/167) was dispatched to five isolated Codex sessions; all hit the CLI usage limit, no deliveries imported, D3/D4 incomplete work preserved. These IDs are independently desk-evidenced Partial candidates, not verified membership in the newer P120 ledger. No classification change.

## Evidence and release gates

The evidence below describes earlier specific checkpoints, not a rerun of live or native acceptance on the current code.

- Official ChatGPT subscription authorization: owner-authorized sign-in, eligible catalog, subscription inference and process-restart recovery verified previously. No paid API-key fallback; broader refresh/revocation acceptance remains open.
- Gmail: separately authorized native grant adoption, restart and bounded metadata-only inbox read passed. No message bodies or send permission. Calendar: separately authorized exact read-only scope, restart and successful bounded empty-window read passed; nonempty projection and additional lifecycle acceptance remain open.
- SkillLens: six authorized synthetic-context live comparison arms passed. Independent rubric totals tied (30/30 versus 30/30), with assisted token usage about 28% higher. The activation threshold was not met; the skill remains inactive.
- Earlier disposable native routine/systemd acceptance demonstrated finite local-output receipts with the GUI closed, restart deduplication and supervised root proposals awaiting separate approval. This is not installation acceptance of the current integration binary.
- Synthetic browser-boundary tests exercised isolated sessions, HTTP/TLS denial, exact pinning, deadlines and credential-mount exclusion. Actual enforcing AppArmor attachment and Chromium/public-egress acceptance remain blocked.

See [Integrated Acceptance](docs/Integrated%20Acceptance.md), [Read-only Connector Integration](docs/Read-only%20Connector%20Integration.md), [SkillLens Live Acceptance](docs/SkillLens%20Live%20Acceptance.md), [Reviewed Routine Coordination](docs/Reviewed%20Routine%20Coordination.md), [Isolated Browser Boundary](docs/Isolated%20Browser%20Boundary.md) and [Synthetic TLS Boundary](docs/Synthetic%20TLS%20Boundary.md).

**Release blockers:** independent code, native interaction, accessibility, security and performance acceptance; enforcing computer/browser isolation and credential custody; current matched app/worker migration, rollback and packaging verification; broader data-rights/retention and remaining requirements. Do not deploy the integration branch or expand live permissions as a consequence of a passing test suite or repository push.

## Architecture

```mermaid
flowchart TD
    UI["Native Rune interface"] --> State["Typed application state and commands"]
    State --> Store["Local SQLite and versioned evidence"]
    State --> Catalog["Agent identities and templates"]
    State --> Context["Scoped memory and personal context"]
    State --> Runs["Durable proposals and approvals"]
    Context --> Runs
    Runs --> Store
    Runs --> Worker["Registered worker and scheduling"]
    Runs --> Provider["Mock or explicitly configured text provider"]
    Worker --> Services["Registered capability services"]
    Services --> Store
    Services -. gated .-> External["External connectors and computer/browser"]
```

The shared coordinator, job pack, artifacts and domain workflows use existing contextual native surfaces and service contracts. The external path is conditional on exact authorization and independently verified boundaries; it is not enabled merely by the diagram.

## Getting started (development only)

Linux desktop is the current development target. Other platforms are not release-validated. Install Rust stable with edition 2024 support, Git and native graphics/build dependencies. Rune and Rune Kit use pinned Git dependencies; an initial dependency fetch may need network access. See [Rune](https://github.com/anomalyco/rune).

Use a disposable workspace, not a production database:

```sh
cargo build --locked
cargo run --locked -- --demo
mkdir -p target
STILLROOM_DB_PATH="$PWD/target/tara-dev.sqlite3" cargo run --locked
```

Demo mode uses synthetic data and in-memory state. Normal saved workspaces start empty. The historical binary and environment variable names are retained for compatibility. Do not point a development binary at an existing deployed workspace without a separately reviewed migration and backup.

### Provider and execution boundaries

## Native 3D avatars

Open the companion profile → change avatar. Characters uses one animated native viewport and a cached static thumbnail grid; select a character and palette, preview idle/talking/happy/thinking clips, pause/resume preview, and save or cancel. Create offers local shape/color variations; Custom imports a static image. The avatar ID and color persist per agent, and the same selection appears in chat/profile and the explicitly unconnected full-screen call preview. Nine original local GLB assets (~1.5 MiB total) are bundled; no CDN or generation API is needed. The native Rust renderer uses actual mesh geometry, depth and morph animation with Rune pixel surfaces. It is a bounded bundled-asset renderer, not a general GLB importer, GPU 3D engine or voice lip-sync implementation. Avatar sharing, external generation, accessory swapping and animated arbitrary custom images are deferred. See [Native 3D Avatars](docs/Native%203D%20Avatars.md).

## AI provider configuration

The default scripted mock requires no API key. Live text generation requires explicitly configuring an eligible provider, account and model. For an OpenAI-compatible provider, use secure local environment configuration such as `STILLROOM_API_KEY`; do not put secrets in the repository. For official ChatGPT plan authorization, use the native Settings consent flow. See [ChatGPT Provider](docs/ChatGPT%20Provider.md) and [.env.example](.env.example). Provider consent is never tool authorization.

In a saved development workspace, commands such as `/note Record this decision`, `/checklist inspect; verify`, `/reason Summarize this issue` and `/delegate <bot-id>/<chat-id> <task>` create reviewable proposals. Activity exposes the exact review, deny/revoke and relevant stop controls. Model output cannot approve itself. Unknown remote outcomes are not automatically replayed; stopping or revoking does not recall prior effects.

Registered local library, trusted loopback MCP, launcher and retrieval operations have additional exact scope and restriction checks; public browser access and real consequential actions remain gated. See [Authorized Tools and Scheduling](docs/Authorized%20Tools%20and%20Scheduling.md), [Registered Operation Restrictions](docs/Registered%20Operation%20Restrictions.md) and [Reviewed Preflight Policy History](docs/Reviewed%20Preflight%20Policy%20History.md).

## Development and verification

The current Rust checkpoint used:

```sh
cargo fmt --all --check
cargo check --locked --offline --all-targets
cargo nextest run --locked --offline --all-targets --no-fail-fast
```

These commands assume dependencies have already been cached. Use an isolated build target and disposable SQLite data. Optional live tests require separate explicit authorization and must not be enabled as part of routine regression. Independent native inspector, visual, security and performance gates are additional to these commands.

See [QA.md](QA.md), [Development Process](docs/Development%20Process.md) and [Progress](docs/Progress.md). Keep screenshots, private data, databases, generated evidence and credentials outside Git.

## Project structure

| Path | Responsibility |
|---|---|
| `src/app.rs`, `src/ui/`, `src/view.rs` | Native application state, controls and surfaces |
| `src/storage.rs` | SQLite migrations and persistence |
| `src/runs.rs`, `src/backend_worker.rs` | Default-deny proposals, claims and durable worker events |
| `src/services/` | Provider integrations and protocol contracts |
| `src/catalog.rs`, `assets/agency/` | Offline specialist catalog |
| `src/job_store.rs`, `src/jobs.rs` | Shared Jobs capability and local preparation lifecycle |
| `docs/` | Git-backed Obsidian specification, progress, and evidence notes |
| `scripts/` | Development and verification utilities |

Rune and Rune Kit pins must be updated together. See [Agent Platform](docs/AGENT_PLATFORM.md) and [Development Process](docs/Development%20Process.md). The project uses pinned Rune revision `a62f7a4f63b86546a8995bb592b8581bbe18a95e`.

## Privacy, provenance and distribution

T.A.R.A. is independently implemented and is not affiliated with or endorsed by referenced products or AI providers. Never commit private reference captures, workspace data, credentials or generated personal artifacts. Local logical deletion, revocation and suppression cannot recall already transmitted data and do not constitute physical erasure.

The bundled [Agency Agents](https://github.com/msitarzewski/agency-agents) templates are sourced from revision `dca2ec4dfad654e7e0b355786aa79566ecdeb7d1`; the upstream [MIT notice](assets/agency/LICENSE) applies to that template content, not automatically to the whole project.

**Private development repository; project-wide distribution license not selected. Release HOLD.** Any distribution requires separate licensing, branding, security and release review.

## INTEGRATE-7-0301 — owner-directed engineering integration

Seven ordered sibling deltas: menu adcbc1d, computer 71c7447, focus 1b1157c, approval 50cfa5c, custody 6a50736, catalog 6168c22, template6 983f0f6. Exact combined source commit: `c3c0ba6c834a7ea3b9789991130106efd42b3e09`. Full locked offline Rust regression 1395 passed, 0 failed, 7 ignored (1388 baseline identities retained and seven added); fmt/check PASS; Node39/39; fresh library and executable provenance PASS. Archive SHA256 `6e7e525dadcbb65c66faa2ba20244d1a9cf90578dad0a5ae3ca183c55363ea67`. Evidence retained locally in `evidence/owner-integrate7-0301/`. Independent Dot native retest and Muse1 read-only second review of all ten P0 lanes are pending; G2 seal unsigned. Strict P0 0/10, release HOLD, production unchanged. Engineering integration is not deployment or runtime acceptance.


## MONITOR-0325 — four-candidate engineering stack

Ordered exact deltas: builder cb937f9, builder review 3ea4f00, library header c46f6d7, library footer ca0979f. Combined source `a42143239a316d5c78c51f177d485b3a8712c937`. Rust1399/0/7 (1395 prior test identities plus four), fmt/check PASS, Node39/39, fresh library and executable provenance PASS. Archive SHA256 `b70a404251856059793b1c29079f68164c72d2e60092ef4120045385d0f0fd8e`. Builder legacy test viewport changed from 900 to 1200 pixels; independent 900px reachability remains pending. Independent native and strict ten-lane P0 verdicts pending, G2 unsigned, credit0, release HOLD; production unchanged. Evidence: `evidence/owner-monitor0336/`.

 
## INTEGRATE-CREDIT-0435 — qualified engineering stack

Chat/attachment/bots/catalog/workspace/connector/feed/spaces; exact source 824d2e04680a7c18cc99e34b62dfce506360093f; Rust 1407/0/7 (1399 baseline retained + 8 exact new tests), Node 39/39, fmt/check PASS, rebuilt Cargo application artifacts (fresh=false). Archive SHA-256 f676697bca078088eb54129f3a8e09af5a4500be703b60f5980415da101d7f86. Strict serial wrapper, dual locks, resource/competitor snapshots and release proof PASS. Independent native P0 verdicts pending; strict P0 credit 0/10; release HOLD. Production 3c1153c remains untouched.


## MONITOR-0527 P0 engineering stack

Source 51e5e6f531d1641846ec7b0980cdb0b5c37445af; M4 zoned rules +5, M2 offline custody ledger +8, I1 offline manifest verifier +9, Rust1429/0/7 baseline1407+22, Node39/39, rebuilt app provenance eee569c4e63d5c062415ed53fea418e5e9221554f16987032145355dc9337d29. No live worker/isolation or publisher trust root claim. Independent native lane verdicts pending; credit0; release HOLD.
