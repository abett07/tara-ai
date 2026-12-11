# Stillroom Native Starter

A reusable Rust desktop chat shell with Rune and Rune Kit pinned to the same git revision.
It includes a mock chat, a live provider adapter, SQLite storage, and a small native widget
gallery. The default mode runs without network requests or credentials.

## Run

```sh
cargo build --locked
cargo run --locked
cargo run --locked --example theme_gallery
cargo run --locked -- --tree starter.json --scene empty --size 390x900 --scale 1
```

The normal app saves changes in the OS local application data directory for Stillroom.
Set `STILLROOM_DB_PATH` to isolate workspaces. `--demo` and the headless snapshot commands
start from the mock fixtures in memory. Command/Ctrl+N creates a conversation. Use the
conversation pane to search, rename, and delete chats. Delete requires confirmation.

## Configure a live provider

Export `STILLROOM_API_KEY` in the environment you use to launch the app. In **Settings**,
select **OpenAI-compatible**, enter the provider base URL including its API prefix (for
example `https://api.openai.com/v1`), and enter a supported model ID. Save. When you send
a message, the app sends the active chat to the configured endpoint. **Stop** cancels a
request, and the provider timeout is 90 seconds. Mock mode uses no key. Settings store
the provider mode, base URL and model ID in SQLite. The API key is read from the environment.

Use HTTPS for remote endpoints. HTTP is accepted on loopback for local development only.
The request follows no redirects. `.env.example` documents the environment variables.
Stillroom does not load dotenv files automatically.

## Reuse the theme and widgets

- `src/theme.rs` holds the layout breakpoints, typography, semantic Rune Kit palette,
  and chat surfaces. Use `Kit::from_palette_focus` to supply your own palette and focus
  color, and pass the resulting `Kit` to the widgets.
- `src/widgets.rs` exposes stateless, native chat bubbles and status labels. The
  `examples/theme_gallery.rs` example builds directly from these public modules.
- `src/ui/` assembles the application shell. `src/app.rs` connects that shell to
  `src/storage.rs` and `src/services/provider.rs`.

Run `cargo fmt --check`, `cargo check --locked --all-targets`, and `cargo test --locked`
before changing the template. Provider tests start a local loopback HTTP server.
Update Rune, Rune Kit, and the manifest patches together. Check pins with
`rune check --pins-only` if the pinned Rune CLI is installed.

## Local workspace features

Use Ctrl/Cmd+F to search message content and conversation titles. Ideas, tasks, notes and collections are local SQLite-backed workspaces. Message menus support copy, reply, local reaction, saving to collections and creating tasks. Use the composer plus icon to select a UTF-8 text file (up to 64 KiB) and add its content to the draft; it is only sent if you explicitly submit the draft. Calls, voice, invitations and external channel integrations require separate adapters and are not connected. See DESIGN.md for the module map and data model.

## Frontend reference screens
The native frontend includes Feed, Ideas, Goals, Spaces, artifact detail, search overlay, chat drawer, companion detail tabs and an editable avatar/name. Use the profile pencil to upload a PNG/JPEG/WebP or reset the avatar. Appearance supports Light, Dark (blue-tinted), and System. Try `--scene feed --theme dark` or the other named scenes to render or inspect the local mock interface. Network-dependent content and services are intentionally not implemented as real integrations.

## Multi-bot workspace
Open Bots from the desktop rail or app menu. Create a bot with a name and local instructions, then open its separate chat. Bot profiles include Activity, Library, a disconnected computer viewer, local routine descriptions, and notification preferences. These UI controls do not start autonomous tasks or deliver notifications; the real computer and agent backend is deferred. Shortcuts has its own full-page keycap layout.
