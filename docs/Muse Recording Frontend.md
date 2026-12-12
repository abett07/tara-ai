# Muse recording frontend scope

Reference: user-supplied 130749.mp4, approximately 2m47s. Visual workflow reference only; no private account content, copied imagery, or audio included in source. Use native Rust/Rune, existing application surfaces, original icons and avatar art.

| Observed workflow | Current implementation |
|---|---|
| Profile tabs, avatar/header, computer entry | Native profile; five visible access points, computer remains unconnected |
| 0–33s Avatar creation, animation and agent mail | Native animated 3D pack added on feat/native-3d-avatars; sharing deferred by owner. Agent mail and dance/introduction flows not connected. |
| 72–108s Goals, Library Files/Media, drawer and connectors | Mobile drawer/navigation revised; persistent per-agent text imports and resized image previews; available/connected connector directory with unavailable states; goals branch awaiting integration |
| 120–141s Settings and Appearance | Grouped native settings, preview, five chat palettes, three avatar sizes, three backdrops, Light/Dark/System and reset |
| Data controls, archive | Archive and restore active agent conversations; keep original ID, messages, draft and owner; exclude from active history, search and bot library |
| Permissions, secure store, devices, voice, app lock, notification preferences | Existing permission/credential foundations only; no invented device or connector management |
| Soul and Memory | Separate Codex branch; not merged, no duplicated implementation |

Library constraints: saved workspaces only, 48 imports per agent, UTF-8 text <=64 KiB, PNG/JPEG/WebP input <=12 MiB/4096 per edge; image stored as a bounded resized RGBA preview <=384 pixels per edge, not original media. No automatic file reads or upload; explicit selection and add-to-draft, then separate Send. Removal deletes only the local library copy, not historic messages/drafts. Symlink and nonregular-file rejection on Linux. Archive is organizational only; does not revoke permissions or delete historical data. File chooser OS interaction itself still needs independent verification.

Schema additions use transactionally created component tables without changing core v10. Integration must preserve existing core snapshot fields, component migrations, and memory/plan ownership rules. Review archived-chat context policy during merge; no silent cancellation or memory deletion implied.

Verification: 82/82 library tests, strict all-target Clippy, formatting, Rune pin check. Captures and logs in ignored target/muse-qa. Native test coverage includes semantic mobile controls, appearance/reset, archive/restore, library import/attach/remove/restart, and agent scoping. This is a frontend checkpoint, not a release acceptance or complete Muse parity.
