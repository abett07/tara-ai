# Stillroom master specification

## Product decision
One cohesive native companion workspace, not eight applications. Rust + pinned Rune + Rune Kit; no React/Electron/WebView frontend. Shared command/state, profile, memory, permissions, provider, computer, workflow and connector services; specialized packs consume those same contracts. Desktop first, responsive layout. Original branding and licensed assets.

## User experience
Muse-style chat, search, feed, ideas, goals, spaces, artifacts, activity, identity, approvals and inbox. Neutral charcoal dark palette and blue accent; light/system variants. Individual bots, editable names and avatars, independent histories, bot directory, Activity/Library and computer viewer. Current avatars are locally rendered static 3D-style portraits, not animated 3D meshes.

## Platform boundaries
- UI renders validated typed commands and state; agents do not execute arbitrary UI code.
- Shared coordinator dispatches tasks to explicitly authorized agents; independent and selectively shared context.
- Tool, credential, browser, worker, and storage boundaries are explicit. Default-deny capabilities; preview consequential actions, record approvals and stop/revoke.
- Local SQLite now; durable authenticated workers and hosted tenant isolation only when implemented. Do not present preview states as live service connections.
- Job Buddy is a full workflow pack (see [[JOB_BUDDY_PARITY]]), not just a chat agent. Retain all reference capabilities; hosted billing is optional and does not gate the personal local app.
- Agency Agents templates are data, not executable permissions. Catalog pin and source attribution in [[AGENT_PLATFORM]].

## Requirements and verification
[[Requirements]] preserves 262 source features. [[JOB_BUDDY_PARITY]] adds a detailed job-specific acceptance matrix. These overlap and must not be added together as unique functionality. Each implementation slice must identify requirements, command/event contract, tests, and actual evidence. No blanket claim of parity or coverage based on screenshots. [[Development Process]] is mandatory.

## Delivery order
Stabilize integration and permissions; native agent catalog and teams; Jobs profile/search and durable applications; memory and scoped context; computer/browser workers; scheduling; connector hub; artifact and domain packs; optional hosted features. Preserve the QA branch until validated integration.
