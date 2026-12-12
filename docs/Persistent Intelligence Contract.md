# Persistent intelligence contract — implementation branch

Base 174ffd49ff80e3d5bd651cb898f08cac26bca0ad; branch feat/persistent-intelligence,
worktree ../tara-persistent-intelligence. Goals/planning branch owns goals/preferences,
plans and context_access.rs. This branch owns Soul and memory, not task planning.

## Coordination before integration

Read ../tara-goals-planning/docs/Memory Access Contract.md (in-progress source).
Reuse that exact context_access API; do not invent a second permission store. Its
component migration owns context_read_grants. Memory has an independent versioned
component migration; core PRAGMA user_version remains 10. No foreign keys to bots
or chats: the existing snapshot writer deletes and reinserts them. Explicitly check
stable owners and revisions inside each transaction. app.rs, storage.rs, lib.rs,
runs.rs, UI wiring and export-starter.sh require a deliberate merge. Never replace
those files wholesale. No changes are made in the other agent's worktree.

## Scope and API

Owner::User is personal and default-deny to every bot including bot 0. Owner::Agent(id)
is private to the named existing bot. Shared reads require an explicit native user
revision-specific grant; changes and deletion invalidate grants transactionally.
No model-facing grant or write tool. Trusted user management can inspect all records;
agent retrieval always takes an existing requesting bot and authoritative row.

memory::{create, suggest, review, edit, forget, list_user, retrieve, set_share} operate
on SQLite connections/transactions. Records carry immutable owner, stable ID,
revision, topic, content, origin, conversation/source digest, confidence, timestamps
and lifecycle. Pending AI suggestions never enter context. Accepting a suggestion
keeps its inference provenance; it does not become a verified user fact. Competing
values for the same owner/topic require explicit correction, never last-write-wins.
Normalized fingerprints deduplicate. Forget redacts content/revision bodies and keeps
non-content fingerprints/source suppression so old sources cannot recreate it.
Secret-looking content is rejected before SQL/provider extraction; this is a defense
in depth filter, not a general-purpose secret detector. Users must not enter secrets.

Soul stores name, role, purpose, personality, style, values and instructions with
optimistic revisions and version history. Legacy names/instructions migrate as-is;
no user identity overwritten. Existing profile/bot edit paths synchronize versioned
Soul. Preview/cancel are drafts; reset is an explicit versioned save.

## Context assembly contract

Resolve the chat's bot, not the visible profile. Read current Soul and authorized
accepted nonconflicting memories in one transaction. Rank relevant records by lexical
query overlap; select under a conservative UTF-8 byte budget (bytes <= token budget)
and maximum count; never inject all chats. Trace includes IDs/revisions/provenance and
grant IDs. Memory is JSON-escaped, low-trust data in a separate user-role message,
never instructions or permissions. Both provider adapters consume the same assembled
history and Soul. Existing external tool enforcement remains authoritative.
Durable reasoning must bind the exact assembled context and re-evaluate current
content/access before dispatch. Old approvals without that binding must fail closed.
Goals/preferences integration must compose bounded data with this same pipeline;
this branch cannot claim the other branch's capabilities until merged and tested.

## Acceptance and limits

SQLite CRUD, inference review, conflicts, redacted forget, source suppression,
revision races, agent isolation, cross-chat retrieval, payload tests for both provider
formats, migration/restart, native Soul/memory/context workflows, strict Clippy,
coverage, sampled mutation and independent security review are required. No live
provider account/ChatGPT Memory import or cross-device sync is implied. Exact
semantic suppression of paraphrases from unrelated sources is not provable; pending
review remains mandatory. No automatic extraction, transmission or sharing.

## Implemented details and integration handoff

- `intelligence::Soul`, `Memory`, `Context`; transaction APIs `create`, `suggest`,
  `review`, `edit`, `forget`, `set_share`, `save_soul`, `sync_souls`; reads `soul`,
  `list_user` (trusted user management), `retrieve`, `assemble` (agent-scoped),
  `preparation_history`. Store mutation callers first load/checkpoint their snapshot
  and use `intelligence_write`; all changes remain atomic with revision/grant updates.
- Version 1 component owns agent_souls, soul_versions, memories, memory_versions,
  memory_fingerprints, memory_sources, memory_suppressed_sources,
  context_preparations and intelligence_migrations. It invokes the shared grant
  migration. Unsupported component versions fail closed. Core remains v10.
- Normal live preparation records metadata-only trace refs. Exact context is
  reassembled and compared in its immediate recording transaction. Durable reasoning
  stores approved data and trace, reassembles before a one-time claim; the claim is
  the authorization linearization point. Revocation cannot recall claimed/sent work.
- Soul input uses a 16 KiB serialized draft limit; legacy/reviewed template context
  uses a 64 KiB serialized upper bound. Exact bundled public template digests preserve
  reviewed instructional examples; edited templates lose that exception. No template
  grants a capability. Native agent/profile edits validate before mutating state.
- Retrieval is lexical, not embeddings: up to 64 query terms/candidates, max 12
  included memories, max 2048 serialized bytes in the app (service ceiling 4096).
  The byte bound conservatively upper-bounds token count; it is not model-specific
  tokenizer accounting. Current transcript window: 48 messages/32 KiB body bytes,
  latest message max 16 KiB. Application permission enforcement is unchanged.
- Forget logically redacts active/revision bodies; tombstone/source digests and
  metadata remain. Old conversations, approved run snapshots, filesystem free pages,
  backups and already-transmitted provider data are outside this logical deletion.
  The native UI does not promise secure physical erasure. Explicit facts are user
  assertions, not externally fact-checked claims; accepted AI output remains inference.
- Extraction uses only up to ten eligible current-conversation user messages and an
  8 KiB source ceiling; no source containing recognized credential syntax is sent.
  The output parser accepts <=5 strict fact objects, rejects secret-like/oversized
  values, and stores pending suggestions atomically. Source aliases are hashed; no
  raw extraction source is duplicated in the memory service. Heuristic secret checks
  cannot recognize every arbitrary unlabeled secret. No automatic extraction/sharing.
- Merge with goals/planning by combining its component migration hook with this one,
  keeping one identical context_access module. Merge State/UI/export changes by
  function, and extend the ONE context assembler with separately permitted bounded
  personal data. ReasonContext's memory_data/memory_trace must compose with their
  personal_data/access snapshot rather than overwriting either. Re-run claim tests
  after merge. Back up any owner database before an integrated upgrade. This worktree
  neither merges nor represents the other branch as tested together.
