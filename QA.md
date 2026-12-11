# Native frontend quality gates

## How to run
```sh
scripts/qa-frontend.sh --quick
scripts/qa-frontend.sh
```
The quick run checks representative scenes at mobile and desktop widths. The full run inventories all registered scenes at 390, 1024 and 1440 px in Light and Dark. Output is local in target/frontend-qa. Fixtures are synthetic and do not use the real user's database or provider credentials. Screenshots and semantic tree inventories are not interaction-test coverage.

## Layers
- Rust unit and Runtime pointer/keyboard tests: state transitions, callbacks, persistence, provider loopback and errors.
- Rune Inspector: live semantic tree/action/input, screenshots, and revision-fenced action verification.
- Cargo check, fmt, Clippy, Rune pin check, reproducible lockfile, Git diff check.
- Optional nextest, cargo-llvm-cov and cargo-mutants for test process isolation, code coverage and test strength respectively. No code coverage percentage is claimed. External AT-SPI tools such as dogtail/waydriver need a verified accessibility bridge and environment first.

## Current scope and coverage gaps
| Area | Current verification |
|---|---|
| Chat navigation, search, send, replies, reactions, message actions | Runtime interactions and persistence tests; clipboard OS confirmation not yet tested |
| Feed, Ideas, Goals, Spaces, artifacts | Representative native workflow tests; generated content is synthetic; not all category/item permutations exercised |
| Bots, profile, avatar studio, library and computer navigation | Representative Runtime interactions and restart persistence; native upload/export chooser still needs an OS-level test |
| Settings, appearance, shortcuts, responsive shell | Runtime interactions and scene render audit; visual pixel-diff acceptance thresholds not set |
| Call, invite, voice, email | Setup/unconnected UI states only; no real service actions |
| Computer, routines, notifications, agent instructions | Local preview/preference only; execution, scheduling, delivery, model behavior deferred |
| Attachments | Text-file import test; actual OS file picker and permission/error paths not exhaustively tested |
| Integration and regression | Test suite and render inventory; every remaining untested control must get an explicit scenario or an external-dependency disposition before full acceptance |

Keep a test alongside each bug fix. Never assert 100% functional coverage from a render count or successful compilation. Use feature branches and small commits; exclude local DBs, credentials, private reference captures and generated exports.

## Recorded integration pass (2026-12-11)
- Full test suite: 26 passed, no failures; cargo fmt, strict Clippy and Rune pin checks passed.
- 174 headless render/semantic-tree combinations: 29 scenes (including base chat) × 3 widths × 2 themes, no render errors. Original sweep was taken before final selector/lint changes; scoped reanalysis in target/frontend-qa/scoped-summary.json found no duplicate scoped keys. 195 distinct bare control keys were inventoried, not all exercised. Unkeyed instances remain an explicit audit item.
- Added semantic interaction tests for all 15 categorized idea save actions, five feed save/like controls, and seven goal category create/toggle/remove flows. Other workflows test bot switching, separate chat ownership, profile edits, computer/library navigation, spaces, search, message/reply actions and settings.
- Fixed feed preference persistence (schema v8), stale navigation/search state, bot edit return path, call/invite/voice setup controls, stable test selectors and build/lint regressions.
- Complete functional coverage is not certified. Next gates: record per-control exercised/not-exercised coverage, OS-level file/clipboard tests, visual baseline diff thresholds, external service setup/dependency tests. External computer execution, live notifications and scheduling remain intentionally deferred.

## Integration pass results (2026-12-11)
- 26 Rust tests passed, including all 15 idea-save actions, 5 feed item save/like actions, 7 goal category creation/completion/removal flows, bot switching/editing, chat reply persistence, and provider loopback.
- First visual inventory: 174 scene/viewport/theme renders, no render failures. The first run treated repeated Rune Kit component-internal input keys as global duplicate keys; the audit now resolves those through their public parent component. The original render sweep spanned iterative builds, so it is not a final single-commit visual baseline.
- Explicit disconnected-service setup dialogs replace generic feedback for voice/call/invite. Real integrations remain out of scope.
- Feed prompt/likes/generation persist (schema v8); duplicate spaces are rejected; bot editor saves name/instructions; computer viewer returns to its origin. Failed/stopped stream text is not committed as a completed assistant message, allowing retry without a duplicate user message.
- Local Git checkpoint precedes the QA changes; the QA branch is separate from master. The Git repository has no configured remote. No changes were pushed.

## Advanced QA tools (2026-12-11)
Installed checksum-verified upstream Linux release binaries into ~/.cargo/bin: cargo-nextest 0.9.152, cargo-llvm-cov 0.9.4, cargo-mutants 27.1.0. Installed Rust llvm-tools-preview. Release metadata and logs are under target/qa-tools (ignored by Git).
- Nextest: 26/26 pass, 6.43 s test execution.
- Live Rune Inspector: 11/11 navigation transitions pass on an isolated workspace; snapshots saved. Run scripts/qa-live.py --socket PATH only against a dedicated test instance; it changes the current screen. The script retries revision races but asserts each destination.
- scripts/qa-advanced.sh runs Nextest, instrumented LLVM coverage, and HTML report generation. Initial instrumented build is expensive. No coverage percentage established at time of writing.
- Mutation testing: five candidates selected in a disposable detached worktree; baseline passed. No final mutation score established at time of writing. See target/qa-tools/mutation.log and mutation/mutants.out.
- WayDriver/Dogtail: system dependency/download confirmation pending; the GNOME accessibility setting is off and a read-only AT-SPI probe did not identify Stillroom by name. No OS-level UI test with these tools claimed.
