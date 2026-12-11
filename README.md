# T.A.R.A — Task Automation & Reasoning Assistant

T.A.R.A is a reusable native Rust chat shell built with Rune and Rune Kit. It ships with
sample conversations, a keyboard-submittable composer, and system, light, and dark appearance.
It defaults to light appearance and offline mock mode. The desktop app saves conversations, drafts, message reactions, local workspace items, appearance,
and provider configuration in a SQLite database in the OS local application data directory.
Use `STILLROOM_DB_PATH` for a separate workspace or `--demo` for an in-memory session.

## Develop

```sh
rune dev
```

Use Command/Ctrl+N to create a chat. The conversation pane supports search, rename, and confirmed deletion. Global search (Ctrl/Cmd+F) matches titles and messages. Main chat and the local channel open independent chats. Ideas, notes, tasks and collections are persistent local workspaces. Message menus support copying, quoting, saving and creating tasks. The composer + opens the native file chooser to add UTF-8 text (up to 64 KiB) to the draft; it does not send automatically. The activity pane shows synthetic workspace events. External channels, voice, calls and invitations are not connected.

## Connect an AI provider

Set `STILLROOM_API_KEY` in the launching process environment. Open **Settings**, select
**OpenAI-compatible**, and save the provider's API base URL and model ID. The base URL
includes the version prefix, for example `https://api.openai.com/v1`. Live requests send
the active conversation to that endpoint. T.A.R.A streams the reply and surfaces connection,
HTTP, and timeout errors in the chat. **Stop** cancels the request. The timeout is 90 seconds.

Use HTTPS for remote endpoints. Loopback HTTP is available for local providers and tests.
The client follows no redirects. The API key is not stored in SQLite. See
[`.env.example`](.env.example) for supported variables. T.A.R.A does not load dotenv
files automatically.

## Verify

```sh
rune doctor
rune check
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
rune check --pins-only
```

The provider tests use only local loopback endpoints. They cover SSE streaming, cancellation,
HTTP errors, and timeout reporting.

## Export a standalone starter

```sh
cargo run --locked --example theme_gallery
scripts/export-starter.sh target/stillroom-starter
scripts/smoke-starter.sh target/stillroom-starter-smoke
```

Both export commands require a new destination. The export includes the pinned manifest and
lockfile, Rust modules, theme gallery, sample environment configuration, and a standalone
README. It uses an explicit file list.

## Headless captures

```sh
mkdir -p references/stillroom
for width in 1440 1024 390; do
    cargo run --locked -- --snap "references/stillroom/chat-${width}.png" \
        --tree "references/stillroom/chat-${width}.json" --theme light --size "${width}x900" --scale 1
done
```

## Live inspection

From the project directory, launch the debug app with a local socket dedicated to T.A.R.A.

```sh
mkdir -p target/inspect
cargo run --locked -- --inspect-socket "$PWD/target/inspect/stillroom.sock"
```

Connect from a second terminal in the project directory.

```sh
rune inspect hello --socket "$PWD/target/inspect/stillroom.sock"
rune inspect tree --socket "$PWD/target/inspect/stillroom.sock"
```

On a machine without a display, add `--realtime --duration 120` to the app arguments.
The pinned CLI also exposes a stdio MCP bridge through `rune inspect mcp --socket PATH`.

## Project structure

- `src/app.rs` owns conversation state, drafts, and submissions.
- `src/services.rs` contains the local mock and its fixtures. `src/services/provider.rs`
  implements the HTTP stream and its background worker.
- `src/storage.rs` owns schema migrations and transactional checkpoints.
- `src/theme.rs` defines appearance, semantic Rune Kit tokens, and compact and regular shell dimensions.
- `src/widgets.rs` exposes state-independent native widgets. `src/view.rs` and `src/ui/`
  assemble the application shell.
- `src/workspace.rs` defines the local workspace data model. See [DESIGN.md](DESIGN.md) and [feature inventory](references/feature-matrix.md).

The Muse URL and evidence location are in [REFERENCE.md](REFERENCE.md). See the
[visual comparison](references/muse-layout.md) for measurements and remaining differences.

## Rune pin

Pinned to Rune `dev` revision `a62f7a4f63b8`. Update `rune`, `rune-kit`, and every
`[patch.crates-io]` entry together, then run `rune check --pins-only`.

**Branding compatibility:** T.A.R.A is the new display name. The existing Cargo package, storage directory, environment variables, and saved profile names are unchanged to avoid breaking installations or losing data.
