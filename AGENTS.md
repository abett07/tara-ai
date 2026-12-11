# Native app boilerplate

Use Rust, the pinned anomalyco/rune revision and rune-kit. No React, Electron, HTML UI, or WebView. Use the Craft Anything MCP in clean-room mode for authorized reference app inspection only. Use original branding and licensed assets. Keep any live API keys outside source control.

Read the installed Rune source at ~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/a62f7a4 (README, examples/hello, rune and rune-kit docs). Check actual APIs and keep all Rune pins consistent. Use semantic theme tokens and separate app state, UI, components, and services.

First build and verify the scaffold, then prepare a reusable native AI chat shell with mock data and a theme system. Do not claim Muse visual fidelity until the user provides the exact reference URL or screenshots and evidence is captured. Keep reference artifacts in references/, and render screenshots and element trees with Rune headless tooling. Run cargo fmt, cargo check, and cargo test; document remaining problems. Check the installed Rune inspector API and use a project-specific socket when an app is running. Do not weaken sandbox or approval settings.

## Development discipline and Obsidian
Read docs/Home.md, docs/Master Spec.md, the relevant requirement IDs and docs/Napkin.md before changes. Read docs/Development Process.md for the workflow; these Markdown notes are the Git-backed Obsidian vault. Keep docs/Progress.md current with verified results and explicit blockers at each commit. Apply the reviewed Karpathy guidelines: surface assumptions, use the smallest correct change, avoid unrelated edits and define measurable success criteria. Use 100x-style finite state/transition checks for critical workflows and keep the Napkin runbook curated; see docs/Skills and Tools.md for pinned sources. Do not introduce unreviewed hooks or replace native QA with browser-specific UI tests. Stage only relevant files, verify before commit, and do not push or merge without authorization.

## Shared capability packs
Job Buddy and other reference products supply functionality to the existing companion and authorized agents, not separate app-like navigation. In particular, do not build a standalone Jobs workspace, dashboard, or mandatory Job Buddy bot. Prefer typed service commands and events, existing chat and contextual cards, approvals, activity, computer viewer, Spaces and shared settings. Follow docs/JOB_BUDDY_PARITY.md; preserve functional scope without copying the reference product's UI organization.

All reference products: adopt only explicitly needed capabilities, not their interfaces. A new UI surface requires a functional need. Add official Sign in with ChatGPT plan authorization in shared provider settings according to docs/ChatGPT Provider.md; no private endpoints or copied login tokens, no silent paid fallback. Provider authorization is not tool authorization.
