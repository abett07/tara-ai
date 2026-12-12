# T.A.R.A

**Development checkpoint — HOLD, not release-ready.** See [cross-branch requirements and integration status](docs/Development%20Checkpoint.md). Persistent intelligence and ordered goals/plans are integrated on `integration/core-intelligence`; advanced avatars are deferred. See [integrated acceptance](docs/Integrated%20Acceptance.md) for local verification and remaining live/independent gates.

**Task Automation & Reasoning Assistant**

*A native AI companion with a unified interface and modular capabilities.*

T.A.R.A is an experimental, local-first AI workspace built in Rust using Rune and Rune Kit. It aims to make conversation, personal assistance, specialist agents and task automation part of one cohesive application. Reference products inform useful capabilities when needed; T.A.R.A does not aim to reproduce their individual interfaces.

> **Development preview:** The native frontend and local workflows are functional. Several agent capabilities and provider integrations are still in development. This repository is not a production-ready release.

## Current capabilities

| Capability | Status |
|---|---|
| Native chat, drafts, conversation search, rename and delete | Implemented locally |
| Light, dark and system appearance; chat palettes, avatar size/background, responsive layout | Implemented locally |
| Archived conversations and local data controls | Archive/restore with preserved conversation IDs and drafts |
| Agent Files/Media Library | Local text imports, bounded image previews, explicit text attachment and removal |
| Connector directory | Search/status UI; approved trusted loopback MCP discovery and calls |
| Message replies, reactions, collections, local tasks and text attachments | Implemented locally |
| Bot profiles, avatar customization and independent chat histories | Implemented locally |
| Specialist marketplace: 268 templates across 18 divisions | Offline discovery, review and import implemented |
| Feed, ideas, goals and Spaces | Local workflows; sample content restricted to demo mode; live feed incomplete |
| SQLite persistence | Implemented for supported local state |
| OpenAI-compatible provider | API-key streaming, error handling and cancellation implemented |
| Job application capability | Tested in-memory application lifecycle; resume parsing, discovery and submission not connected |
| Sign in with ChatGPT | Verified-account and credential-vault implementation wired to Settings and streaming; owner-authorized live catalog, subscription inference and process restart verified; refresh/revocation remain unverified |
| Personal goals and preferences | Editable, persistent, private by default; exact revision-specific sharing |
| Ordered task plans | User-authored steps, per-step review, durable progression and restart protection |
| Shared approvals and durable execution | Typed local and external operations; persisted review, deny, revoke, stop, restart and expired-claim recovery |
| Persistent intelligence | Versioned Soul, scoped memory CRUD/review/retrieval and provider context; see verification below |
| Authorized tools | Imported text reads, result export, public HTTPS text retrieval, fixed desktop/browser launchers and trusted loopback MCP |
| Durable scheduling | One-time and recurring review proposals, pause/resume/cancel, explicit headless scheduler |
| Agent handoffs | Explicit recipient-scoped tasks, separate approval; parallel execution not implemented |
| Workflow starters | Seven editable local plans; specialized external adapters remain incomplete |

Imported specialist instructions are stored locally and editable. The selected conversation’s bot instructions are passed as system context to the configured OpenAI-compatible provider in live mode. Import does not grant tool access. The offline mock remains scripted. Activity, inbox, calls, voice and computer views include local previews; they do not establish a connection to an external service.

## Architecture

```mermaid
flowchart TD
    UI["Native Rune interface"] --> State["Application state and commands"]
    State --> Storage["Local SQLite"]
    State --> Provider["Mock, API key or ChatGPT plan provider"]
    State --> Catalog["Offline specialist catalog"]
    State -. planned .-> Coordinator["Shared agent coordinator"]
    Coordinator -. planned .-> Capabilities["Capability services"]
    Capabilities -. planned .-> Tools["Memory, computer, browser and connectors"]
    Capabilities -. planned .-> Jobs["Job discovery and application workflows"]
    State --> Runs["Durable runs and approvals"]
    Runs --> Storage
    Runs --> Provider
```

Solid connections describe current implementation; dotted connections represent the intended platform. External capabilities will use existing chat, contextual native UI, approvals, activity, Spaces and computer controls where appropriate. No separate app-like dashboard is required unless a demonstrated use case demands it.

## Getting started

The current development target is Linux desktop. Other operating systems have not been release-validated. Install Rust stable (edition 2024 support), Git, and the native graphics/build dependencies appropriate to your distribution. Rune and Rune Kit are pinned Git dependencies; the first Cargo build needs network access. See [Rune](https://github.com/anomalyco/rune) for its platform setup and CLI.

```sh
cargo build --locked
cargo run --locked -- --demo
```

The demo uses synthetic conversations and in-memory state. Normal persistent workspaces start with one empty conversation, preserve existing user data, and do not seed sample conversations, activity, feed or Spaces documents. For normal local persistence, run:

```sh
cargo run --locked
```

Use a separate SQLite workspace with the existing compatibility variable:

```sh
STILLROOM_DB_PATH="$PWD/target/tara-dev.sqlite3" cargo run --locked
```

With the compatible Rune CLI installed, run `rune dev` for native development. Use Ctrl/Cmd+N to create a chat and Ctrl/Cmd+F to search. Open Bots → Discover specialist agents to browse and import templates.

The Cargo package/binary and compatibility variables retain their original internal names to avoid breaking existing installs. Existing saved profile names are not overwritten.

## AI provider configuration

T.A.R.A defaults to the local scripted mock; no API key is required to explore the interface.

For live text generation, set `STILLROOM_API_KEY` in the launching process environment using a secure local method. In **Settings**, select the OpenAI-compatible provider and configure its API base URL and model ID. The base URL includes the version prefix, e.g. `https://api.openai.com/v1`.

Live requests send a bounded window of the active conversation, its owning bot’s versioned Soul, and relevant authorized memory data to the configured provider. Responses stream into chat, and Stop cancels the local request. Remote endpoints must use HTTPS; HTTP is allowed on loopback for local providers/tests. Redirects are disabled. The key is not stored in SQLite, and dotenv files are not loaded automatically. The API key is bound to the canonical endpoint derived from STILLROOM_API_BASE_URL (default: https://api.openai.com/v1). For a custom provider, set the matching base URL and key before launching. A Settings URL change cannot send the previous key to a different endpoint. System HTTP proxies are disabled for provider requests. See [environment configuration](.env.example).

**ChatGPT subscription authorization:** In the new development build, open **Settings → Provider settings → ChatGPT subscription → Continue with ChatGPT**. Complete the official browser sign-in and plan-sharing consent yourself, then select an eligible model and save. Account registration is verified cryptographically before protected credentials are saved. This provider uses official endpoints only and never falls back to a paid API key. Account eligibility, consent, usage limits and actual remote responses are controlled by OpenAI. The integrated baseline 351b727 passed owner-authorized live sign-in, eligible-model catalog, subscription inference and restart checks. The tools branch has not repeated those live-account tests; refresh and revocation remain unverified. Linux credential records are separate owner-only files (0700 directory, 0600 files, locked and atomically replaced), not encrypted keyring entries. SQLite retains only the selected registration ID and provider settings, not tokens. See [ChatGPT provider specification](docs/ChatGPT%20Provider.md).

**Release status: HOLD.** Independent acceptance of 174ffd4 identified security and recovery issues. Later integrated development fixes passed local reproduction tests and the baseline live-account check; independent acceptance of the current commit and refresh/revocation checks remain open. Demo/temporary workspaces are offline-only. See [release hold retest](docs/Release%20Hold%20Retest.md).

## Approved execution

Enter a command in the existing chat composer of a saved workspace:

- `/checklist inspect; verify` creates a local checklist proposal.
- `/note Record this decision` creates a local note proposal.
- `/reason Summarize this issue` proposes a reasoning task using the selected provider and owning bot instructions.

Review the exact operation, conversation, payload, and (for reasoning) provider and instructions under **Activity → Approvals**. Approve or deny; revoke queued approvals and stop a running local request. The result and event history survive restart. A reasoning claim whose lease expires is marked outcome unknown, never automatically resent. A stop may not undo provider usage. Local mock responses are scripted; network tests use a synthetic loopback provider. Model output cannot authorize or dispatch commands. The registered tool commands below require individual approval. Unregistered tools remain unavailable. No service is installed automatically; hosted execution is not implemented.

Additional commands in a saved workspace:

- `/read-library <id>` reads an explicitly imported, agent-owned text snapshot after review.
- `/read-web https://example.com/` retrieves bounded public HTTPS text without credentials or rendering.
- `/open-web https://example.com/` and `/open-app calculator` request an approved system launcher, not remote control.
- `/mcp-list http://127.0.0.1:8765/mcp` and `/mcp-call {"endpoint":"http://127.0.0.1:8765/mcp","name":"echo","arguments":{"text":"hello"}}` require a trusted, separately installed local server and individual review.
- `/schedule 60 note: Review progress` and `/every 300 reason: Summarize progress` create future approval proposals, never preapproved external actions.
- `/delegate <bot-id>/<chat-id> <task>` hands off only the reviewed task to a recipient who needs separate approval.

Computer, Library, Activity and Goals provide corresponding review controls, result export and workflow starters. Run the optional headless scheduler with an explicitly selected saved database:

```sh
STILLROOM_DB_PATH="$PWD/target/tara-dev.sqlite3" cargo run --locked -- --scheduler-worker
```

Use `--once` after `--scheduler-worker` for a single scheduler pass. No service is installed automatically. Review scheduled proposals in the GUI. See [authorized tools and scheduling](docs/Authorized%20Tools%20and%20Scheduling.md) for constraints, migration, acceptance evidence and remaining gates.

## Reviewed model-generated actions

In a saved workspace, `/suggest-actions TASK` requests separately reviewed inference to draft typed actions. After completion, **Review suggested actions** creates up to four new awaiting-approval operations, never executing the model output automatically. Approve or deny each separately. For a completed local MCP discovery in this conversation, `/suggest-mcp DISCOVERY_ID TOOL_NAMES TASK` uses explicit comma-separated tool names (or `*` for a bounded catalog). The selected definition and endpoint are bound into the child review; changed definitions prevent a call. Model suggestions do not grant new permissions.

The interactive browser worker remains blocked by the installed Chromium sandbox configuration; no sandbox bypass is used. See [Reviewed Model Actions](docs/Reviewed%20Model%20Actions.md) for the contract, tests and browser acceptance gate.

## Personal context and planning

Open the existing **Goals** surface to create, edit, complete or remove goals and add personal preferences. The selected agent has no access until explicitly shared. Revoking access, editing, or completing a goal invalidates the previous grant; a new grant does not revive an old approval. Shared context is bounded, transient user data in chat requests. It does not grant tools.

Share a goal with the selected agent and choose **Create ordered plan**. Enter up to twelve typed steps separated by `|`, for example `note: gather sources | checklist: draft; review | reason: summarize progress`. Each step must be approved in Activity before execution. A successful step transaction creates the next reviewable proposal. Failure, denial, uncertain outcome, changed goal or revoked access prevents progression. A reasoning step can include an abbreviated preceding result and the exact approved personal-context snapshot. Cancel remaining steps without claiming to undo already-dispatched requests. Plans are user-authored, with editable workflow starters and additional typed tools. Soul and reviewed memory extraction are integrated. Each step requires separate approval; model-generated adaptive planning remains unimplemented.

Existing saved goals migrate to private records without losing text or completion status. Personal preferences, goal IDs, revisions, grants, plans and results persist locally. Previously sent context and completed run history are not erased by revocation.

## Development and testing

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets
```

With the matching Rune CLI:

```sh
rune doctor
rune check --pins-only
```

Native personal-context test: `python3 scripts/qa-personal.py --binary target/debug/muse-inspired --out target/qa-personal-new`. Uses disposable SQLite and a synthetic loopback provider.

Optional QA tools are Nextest, cargo-llvm-cov, cargo-mutants and Rune Inspector. Run `python3 scripts/qa-execution.py --binary target/debug/muse-inspired --out target/qa-execution-new` against a current build to exercise the native approval and recovery path with a disposable DB and no real account credentials. The QA scripts and methodology are described in [QA.md](QA.md).

Individual checkpoints passed 85 reliability, 92 intelligence and 76 goals/planning tests. See Progress for integrated acceptance.

For native rendering and live inspection, use a synthetic fixture rather than private workspace data:

```sh
mkdir -p target/inspect target/captures
cargo run --locked -- --scene marketplace --theme dark --size 1024x900 --scale 1 --snap target/captures/marketplace.png
cargo run --locked -- --demo --inspect-socket "$PWD/target/inspect/tara.sock"
```

From a second terminal, `rune inspect tree --socket "$PWD/target/inspect/tara.sock"` inspects the running native UI. Screenshots, trees, database files, and local reports should remain untracked.

## Project structure

| Path | Responsibility |
|---|---|
| `src/app.rs` | Application state and commands |
| `src/ui/`, `src/view.rs`, `src/theme.rs`, `src/widgets.rs` | Native UI and theme |
| `src/storage.rs` | SQLite migrations and persistence |
| `src/services/` | Provider integrations and protocol contracts |
| `src/catalog.rs`, `assets/agency/` | Offline specialist templates and catalog |
| `src/jobs.rs` | Guarded job application lifecycle |
| `src/runs.rs` | Default-deny operation registry, approvals, claims and durable events |
| `docs/` | Git-backed Obsidian knowledge vault |
| `scripts/` | Verification, catalog generation and starter export |

The project uses pinned Rune revision `a62f7a4f63b86546a8995bb592b8581bbe18a95e`. Update the Rune, Rune Kit and patched Git dependencies together; verify the pins before committing.

## Roadmap and knowledge base

- [Master specification](docs/Master%20Spec.md)
- [Source requirements](docs/Requirements.md) and [job capability parity register](docs/JOB_BUDDY_PARITY.md)
- [Agent platform architecture](docs/AGENT_PLATFORM.md)
- [Progress and verification evidence](docs/Progress.md)
- [Development process](docs/Development%20Process.md)

Open `docs/` as an Obsidian vault to browse these linked notes. The Git history tracks changes to requirements, code and verification evidence.

## Privacy, provenance and distribution

T.A.R.A is independently implemented and is not affiliated with or endorsed by any reference product or AI provider. Its visual design is still evolving. Private reference captures, personal workspace data, credentials and generated artifacts must not be committed or distributed.

The bundled [Agency Agents](https://github.com/msitarzewski/agency-agents) templates are sourced from revision `dca2ec4dfad654e7e0b355786aa79566ecdeb7d1`; their upstream [MIT notice](assets/agency/LICENSE) is included. That notice applies to the upstream template content, not automatically to the entire T.A.R.A project. Other dependencies retain their respective licenses.

**Repository status:** private development. A project-wide distribution license has not been selected. Public release requires a separate review of third-party licensing, trademark/branding, visual design and private reference documentation.

### Persistent intelligence (integrated)

Open **Identity → Soul** or **Bots → Soul and personality** to edit the selected
agent's name, role, purpose, personality, communication style, values and instructions.
Preview and reset affect the draft; Save creates a version. Existing bot/profile
edits also become Soul versions. These settings affect actual provider context.

Open **Identity → Memory** to remember, search, correct, review suggestions or forget.
`/remember garden: I grow basil` saves an explicit fact privately for the current
agent. **Personal private** records are excluded from every agent until you select
**Share with this agent**; switching to another agent does not share them. Corrections
invalidate previous sharing grants. **Suggest from this chat** makes an explicit
request to your configured text provider; suggestions need acceptance and remain
labeled inferences. Mock mode supports remembering and CRUD without invented AI output.

**Inspect request context** shows current selection, provenance/revisions/grants,
last prepared request and recent persisted preparation metadata. Memory is quoted
data, never tool permission. Durable reasoning revalidates its approved context.
Secret syntax is filtered, but arbitrary secret detection is inherently heuristic:
never enter credentials. Forget redacts the memory and revision bodies and suppresses
known source aliases; it cannot recall already transmitted prompts or prior chats.

Architecture, API/migration coordination and precise limitations are in
[the intelligence contract](docs/Persistent%20Intelligence%20Contract.md) and
[verification evidence](docs/Persistent%20Intelligence%20Verification.md).

Independent audit repairs: [Schedule and MCP Integrity](docs/Schedule%20and%20MCP%20Integrity.md) describes quarantine, structural MCP validation and schedule-state/keyboard fixes. [Independent Audit Reconciliation](docs/Independent%20Audit%20Reconciliation.md) records the historical requirements baseline. Release remains HOLD pending independent acceptance.

### Public job-board records

Send `/jobs greenhouse BOARD`, `/jobs lever BOARD` or `/jobs lever-eu BOARD`, approve the exact public read in Activity, then **Save job records**. Agent-owned source snapshots appear in Library Files with provenance. No automatic applications or external account actions. See [Public Source Records](docs/Public%20Source%20Records.md) for bounds, evidence and limitations.

In Library Files, edit the private candidate profile, select an imported text resume, and prepare a local application draft from a saved listing. The draft pins exact source/profile/resume versions and can be cancelled locally. No ATS submission or automatic provider sharing. See [Job Preparation](docs/Job%20Preparation.md).

Local manual field review is available inside application drafts. Confirm each entered answer, then record a local review of the pinned candidate, resume and listing. This is not ATS detection or permission to submit. See [Job Field Review](docs/Job%20Field%20Review.md). The six-product reference and separate development service stack are documented in [Six Product References](docs/Six%20Product%20References.md) and [Local Infrastructure](docs/Local%20Infrastructure.md).

Shared search, isolated desktop and local document extraction: see [Shared Search and Browser](docs/Shared%20Search%20and%20Browser.md). Start the two trusted local MCP bridges explicitly before sending /jobs search, /scout search, /search-web or /browser fixture. Browser fixture only; no real application submission.

Original PDF/DOCX retention, approved ChatGPT-plan structured resume extraction and editable profile completeness: [Intelligent Resume](docs/Intelligent%20Resume.md).

Use /jobs search QUERY for reviewed six-hour local cache reuse or /jobs refresh QUERY for a reviewed live search. See [Smart Job Discovery](docs/Smart%20Job%20Discovery.md).
