# Stillroom native architecture and design system

Stillroom is a clean-room native Rust application inspired by an observed chat workspace. It is not a copy of the reference's code, private data or service.

## Navigation
- Chat: main conversation, channel-like local conversation, side conversations.
- Search: matches conversation title or message content and opens the result.
- Activity/details: local preview timeline, profile and detail tabs.
- Ideas, tasks, collections: native, persistent local workspace destinations.
- Notes and global search are reachable from Settings; Ctrl/Cmd+F also opens Search.
- Settings: appearance, live/mock provider, endpoint and model.
- Narrow widths: single content surface, six-icon bottom rail; use history to create or switch chats.

## Modules
| Module | Role |
|---|---|
| theme.rs | Palette, typography, layout breakpoints and surface styles |
| widgets.rs | Native outline icons, avatar, rich message bubbles and interaction affordances |
| ui/ | Rail, grouped history, chat, composer, details, dialogs, workspaces |
| app.rs | App state, navigation, drafts, message actions, provider request lifecycle |
| workspace.rs | Local section and item model |
| storage.rs | SQLite versioned migrations, transactional checkpoint and revision protection |
| services/provider.rs | Cancellable OpenAI-compatible SSE adapter with timeout and error handling |
| services.rs | Deterministic offline provider and synthetic visual fixtures |

## Data and trust
The v4 SQLite schema stores chats, message reactions, local items, drafts and nonsecret settings. API keys stay in process environment. Text attachments use a native picker; UTF-8 text under 64 KiB is inserted into the current draft, not automatically transmitted. A user presses Send to submit it. External calls, invitations, voice and third-party connections are not connected; their preview affordances do not initiate network actions.

## Reuse and visual QA
Update semantic tokens rather than scattering colors. Keep original artwork and synthetic data. Use headless Rune snapshots and element trees at 1440, 1024 and 390 px and native Runtime tests for interaction paths. Compare observable structure, typography and spacing; mark unknown reference behaviors explicitly. Export only allowlisted source, configuration templates and documentation. Never include databases, credentials, authenticated screenshots or reference account content.

## Frontend reference expansion
The newer screenshot set adds Feed, Ideas, Goals, Spaces and artifact detail as full-width native destinations, with a compact global search overlay, mobile chat drawer, an anchored profile menu and four companion detail tabs. The blue dark palette is centralized in theme.rs. profile.rs imports and crops user-selected avatars to bounded local pixel data; SQLite schema v5 persists the display name and avatar. Backend expansion is deferred; all service-dependent surfaces use explicitly local preview content or setup states.

## Bot profiles and computer frontend
SQLite v7 introduces bot profiles and conversation ownership. Existing chats migrate to the primary bot (id 0), and the existing profile name and avatar are retained. Additional bots have independent names, portraits, instructions, conversations, routine drafts and notification preferences. Search and sidebar history are scoped to the active bot. General workspace data remains shared. The provider remains shared and bot instructions are not yet injected into model requests. The computer view is an explicitly disconnected frontend state, not a real remote computer. Routines and notifications are preferences, not running jobs. The keyboard shortcuts screen is a full-page keycap layout reachable from Settings and the app menu.
