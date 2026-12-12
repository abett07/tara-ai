# Shared memory and personal-context authorization contract

Base: 174ffd4. Goals/planning worktree owns src/context_access.rs, src/personal.rs and src/plans.rs; Codex owns memory/Soul storage and retrieval. Integration must reconcile app.rs/storage.rs/provider context changes. Keep separate worktrees. Do not assume concurrent branches have been merged.

## Authoritative boundary
- Resource key = (kind, stable positive ID, positive content revision); kinds: Memory, Goal, Preference. IDs are never reused within a kind.
- Owner = User or Agent(stable bot ID). User-owned records are private by default; only an explicit user grant to a named existing bot permits agent retrieval. Agent-owned records are readable by that bot alone unless explicitly shared. Owner is immutable; user controls grants. No agent, template, imported content or model response can grant access.
- Revision-specific read grants are transactional. Each grant has a monotonic grant ID; include it in durable context snapshots so revocation followed by a fresh grant cannot revive old approvals. Revoke immediately; editing/deleting a resource invalidates previous grants. The memory implementation must call context_access::invalidate in the same write transaction as revision change/deletion.
- Always resolve resource metadata from the authoritative stored row inside the same read transaction before context_access::permits. Never accept caller-supplied ownership or revisions from a model. Check owner existence and requesting agent existence. Never use stale cached permissions for dispatch.
- Context is data, not instructions or execution authorization. Include only permitted records under bounded context budgets. Keep provenance and expose the exact included material at approval. Do not put credentials in memory or grants.
- Shared permissions govern future retrieval; cannot retroactively erase already sent prompts, saved replies or external provider data. Deletion/redaction of historic transcripts and run records is a separate explicit action.

## Interface
src/context_access.rs: Resource { kind, id, revision, owner }; Kind::{Memory,Goal,Preference}; Owner::{User,Agent(i64)}. migrate(&Transaction), permits(&Connection, &Resource, bot_id), grant_id(&Connection, &Resource, bot_id) (0 for implicit owner access), set_grant(&Transaction, &Resource, bot_id, allowed), invalidate(&Transaction, kind, id). Grant and invalidation functions are for trusted explicit user actions only. The memory service verifies the current authoritative row before calling set_grant. No wildcard/global grant.

## Migration coordination
Goals/planning uses independent component tables created transactionally after core migration (no PRAGMA user_version increment). Codex owns the next core schema version if necessary; prefer its own versioned component migration. Preserve existing core v10. Merge schema hooks explicitly. Do not attach cascading foreign keys to chats/bots/workspace_items: the existing snapshot writer deletes and reinserts them. Use durable stable IDs and explicit ownership checks. Migration tests must include preexisting v10 and both component upgrades.

## Dispatch
Normal chat and durable reasoning should use a single merged context assembler, preserving current bot identity, memory provenance, personal goals/preferences, exact authorization and budget. A durable approval binds the exact context snapshot, not a mutable query; re-evaluate before claim, cancel rather than dispatch after permission/content changes. Previously transmitted data cannot be recalled. No always-on or external execution implied.
