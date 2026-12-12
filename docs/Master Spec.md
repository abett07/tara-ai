# T.A.R.A master specification

**Task Automation & Reasoning Assistant.** Former working name: Stillroom. Preserve storage compatibility and existing saved identities.

## Product decision
One cohesive native companion workspace, not eight applications. Rust + pinned Rune + Rune Kit; no React/Electron/WebView frontend. Shared command/state, profile, memory, permissions, provider, computer, workflow and connector services; specialized packs consume those same contracts. Desktop first, responsive layout. Original branding and licensed assets.

All reference projects are capability sources, not interface templates. Adopt only what is explicitly needed for a requirement or an approved use case. Reuse chat, existing surfaces and contextual native UI; new screens require a concrete functional reason. No mandatory duplicate dashboards or isolated application shells.

## User experience
Muse-style chat, search, feed, ideas, goals, spaces, artifacts, activity, identity, approvals and inbox. Neutral charcoal dark palette and blue accent; light/system variants. Individual bots, editable names and avatars, independent histories, bot directory, Activity/Library and computer viewer. Current avatars are locally rendered static 3D-style portraits, not animated 3D meshes.

## Platform boundaries
- UI renders validated typed commands and state; agents do not execute arbitrary UI code.
- Shared coordinator dispatches tasks to explicitly authorized agents; independent and selectively shared context.
- Tool, credential, browser, worker, and storage boundaries are explicit. Default-deny capabilities; preview consequential actions, record approvals and stop/revoke.
- Local SQLite with transactional proposals, one-use approvals, durable events and claims for registered checklist, note and text reasoning operations. Expired remote claims become outcome unknown, not automatic retries. No always-on daemon, hosted worker, tenant isolation or unapproved tools. Do not present preview states as live service connections.
- Persistent workspaces start empty; synthetic demonstration content belongs to explicit demo mode. Existing saved data is preserved.
- Job Buddy is a full shared capability pack (see [[JOB_BUDDY_PARITY]]), not a separate screen, workspace, app or mandatory specialist. The existing companion can invoke job discovery, matching, candidate profile/resume, saved jobs, application preparation, browser work and tracking from chat; reuse existing contextual cards, approvals, activity, Spaces, computer viewer and settings. Retain all reference capabilities; hosted billing is optional and does not gate the personal local app.
- Agency Agents templates are data, not executable permissions. Catalog pin and source attribution in [[AGENT_PLATFORM]].

- Add official ChatGPT subscription authorization as a shared provider option, subject to eligibility and explicit consent. See [[ChatGPT Provider]].

## Requirements and verification
[[Requirements]] preserves 262 source features. [[JOB_BUDDY_PARITY]] adds a detailed job-specific acceptance matrix. These overlap and must not be added together as unique functionality. Each implementation slice must identify requirements, command/event contract, tests, and actual evidence. No blanket claim of parity or coverage based on screenshots. [[Development Process]] is mandatory.

## Delivery order
Stabilize integration and permissions; native agent catalog and teams; Jobs profile/search and durable applications; memory and scoped context; computer/browser workers; scheduling; connector hub; artifact and domain packs; optional hosted features. Preserve the QA branch until validated integration.

## Recording-derived frontend refinement
The mobile shell exposes Chat, Feed, Ideas, Goals and Library; drawer provides connectors, Spaces, history and Settings. Appearance is workspace-local. Local library records are agent-owned, explicit user imports, bounded text/image previews, never automatically included in provider context. Archived conversations retain their original ID, owner and contents; archive is not deletion, revocation or cancellation. Connected-status UI must be evidence-based. See [[Muse Recording Frontend]].

## Persistent intelligence implementation contract

See [[Persistent Intelligence Contract]] and [[Persistent Intelligence Verification]].
Soul is versioned user configuration, never tool authorization. Personal memory is
private to the user until explicitly granted to a selected agent; agent memory is
private to its owner. Pending AI suggestions cannot enter reasoning. Both provider
adapters consume scoped JSON data and a trace. Durable approval is invalidated by
changed content or grants before the claim boundary. External services, cross-device
sync and imported ChatGPT Memory remain separate, unverified capabilities.

## Personal context and ordered planning
Private-by-default user goals/preferences, stable revisions, explicit per-agent read grants, and a durable ordered plan use the existing Goals and Activity surfaces. Every plan step requires review and an exact contextual snapshot. See [[Memory Access Contract]] and [[Personal Goals and Planning]]. The separate Soul/memory implementation must integrate this same policy and revalidate memory and goal/preference context before dispatch.

## Verified subscription integration refinement
Official SIWC account authorization, account-specific model discovery, subscription-backed text inference and native process-restart recovery now pass with the owner-authorized isolated workspace. No API-key fallback or hosted-tool grants. Catalog and stream parsing are independently bounded; no incomplete response is persisted as successful. Actual renewal/revocation and independent acceptance are separate gates. See [[Integrated Acceptance]].

## Authorized tools checkpoint

See [[Authorized Tools and Scheduling]] for the implemented v11 execution contract. Default-deny, exact approval, no automatic replay, recipient-private context and non-authoritative model output remain foundational. Headless scheduling produces proposals only. Real interactive browser/computer control, adaptive orchestration, external domain adapters and independent acceptance remain separate gates.

## Reviewed action suggestions
Explicit model-action requests produce inert typed suggestions; user review creates independently approved child runs with durable lineage and no replay. Selected MCP definitions are bound into the reviewed request and revalidated before calling the trusted local server. See [[Reviewed Model Actions]]. Browser worker must fail closed without verified sandbox/egress isolation.

## Independent integrity repair
Malformed schedule records are quarantined without changing original data or blocking healthy reminders. Only pending schedules advertise due times. MCP result structure is validated before completion; unknown outcomes block plans and never replay. See [[Schedule and MCP Integrity]] and [[Independent Audit Reconciliation]].
## Native avatar direction
Avatar sharing is deferred by owner request. Use a single bounded animated viewport with bundled local GLB geometry and static cached picker tiles. Persist stable per-agent avatar ID and palette; all avatar-bearing surfaces use the same identity. Four shared clips and facial morphs; optional socket nodes, not a skeletal rig. Arbitrary custom images remain static until an explicit sprite/rig pipeline is implemented. Do not imply a live call or external generation service. See [[Native 3D Avatars]].
