# T.A.R.A. codebase / test-evidence audit (read-only)

- **Source:** laptop `~/Documents/Projects/tara-authorized-tools`, HEAD `f6e7734`, baseline `79778b4`; verified diff baseline..HEAD is docs-only (2 files, +23: `docs/Home.md`, `docs/Parallel Development Handoff.md`).
- **Worktree:** created `~/Documents/Projects/tara-analysis-worktrees/codebase` on branch `analysis/codebase` at `f6e7734`. Analyzer scripts were uploaded there, run, then removed; worktree was clean before this report was uploaded as `ANALYSIS-codebase.md`.
- **Method / evidence label:** **READ only.** No `cargo build/test/check/clippy`, no installs, no prod/install/credential/push/merge changes. All pass/fail numbers below are *documented executed evidence* quoted from docs, not re-executed in this audit. Test counts/names/LOC/schema are *read/inventoried* from source at HEAD.
- **Package:** `muse-inspired` v0.1.0, edition 2024, `#![forbid(unsafe_code)]` in `src/lib.rs`/`src/main.rs`. No `[[bin]]` section: default binary from `src/main.rs` (5 LOC, calls `muse_inspired::run()`), plus same binary's headless `--scheduler-worker [--once]` mode in `src/lib.rs:run()` (requires `STILLROOM_DB_PATH`, ticks schedules every 2s, creates approval proposals only, never executes tools/providers).

## 1. Architecture map

Single-crate native desktop app (Rune/Rune-Kit GUI, not web). `src/lib.rs` declares 21 top modules; only `jobs`, `theme`, `widgets` are `pub` (rest crate-private), so most capability is app-internal, not a reusable library API. `State` in `app.rs` is the god-object/controller; `view.rs`+`ui/*` render; `storage.rs:Store` is the persistence façade over SQLite; domain modules (`intelligence`, `personal`, `plans`, `runs`, `schedule`, `tools`, `context_access`, `library`) operate largely as free functions taking `&Transaction`/`&Connection`.

### src/ modules + LOC (38 .rs files, 21,525 LOC total; includes inline tests)

| File | LOC | Role (read) |
|---|---:|---|
| src/app.rs | 2788 | `State`, dialogs/settings/bots/feed/goals/library/plan/schedule/run dispatch, provider context, checkpoint/retry |
| src/ui/dialogs.rs | 1713 | overlays, profile/app menus, settings/provider dialogs |
| src/storage.rs | 1608 | `Store`, SQLite open/migrate (user_version→11), load/save, façade to runs/plans/schedule/personal/library |
| src/runs.rs | 1161 | durable default-deny runs: `Operation` (10), `Status`, approval receipts, claim/execute/finish, events |
| src/intelligence.rs | 1084 | Soul (7-field, versioned), memories CRUD/review/forget, grants, context assembly/trace |
| src/view.rs | 1063 | root view composition + most UI Runtime tests |
| src/services/chatgpt/identity.rs | 1053 | verified identity, JWKS/ID-token validation, credential `Vault` (descriptor-relative) |
| src/ui/product.rs | 998 | Feed/Ideas/Goals/Spaces/artifact screens |
| src/services/chatgpt/runtime.rs | 890 | ChatGPT auth job, model catalog, Responses inference/streaming, launcher env |
| src/services/chatgpt.rs | 859 | OAuth/PKCE/callback/token exchange contract, URLs/scopes |
| src/services/provider.rs | 781 | OpenAI-compatible provider, SSE/JSON completion rules, endpoint/key binding, mock dispatch |
| src/tools.rs | 631 | authorized tool executors: public HTTPS fetch, website/app launch, loopback MCP client, export, delegate snapshot |
| src/intelligence_app.rs | 594 | Soul/memory UI state, /remember, extraction suggestions, context preview |
| src/ui/sidebar.rs | 573 | sidebar/rail |
| src/ui/activity.rs | 567 | activity/approvals/schedules panel |
| src/jobs.rs | 506 | Job Buddy application lifecycle state machine (**standalone: only `pub mod jobs` in lib.rs; no app/storage wiring found**) |
| src/ui/bots.rs | 428 | bot directory/create/details/computer/routine |
| src/ui/library.rs | 381 | library/files + connectors directory UI |
| src/plans.rs | 364 | ordered task plans, typed steps, dispatch gating/reconcile |
| src/widgets.rs | 348 | public chat bubbles/avatars/badges |
| src/schedule.rs | 307 | one-shot/recurring scheduled proposals, tick/coalesce/pause/cancel |
| src/ui/chat.rs | 304 | chat pane |
| src/theme.rs | 266 | public palette/layout/typography, appearance |
| src/ui/intelligence.rs | 251 | Soul/memory/trace screens |
| src/profile.rs | 246 | profile/avatar studio, bot profile type |
| src/library.rs | 231 | local library import (bounded text/image), owner-scoped |
| src/ui/workspace.rs | 217 | workspace section page |
| src/ui/components.rs | 215 | message/starters/composer components |
| src/ui/catalog.rs | 213 | marketplace/divisions/review UI |
| src/personal.rs | 207 | goals/preferences records, legacy migration, context |
| src/context_access.rs | 161 | revision-specific read grants (memory/goal/preference), default-deny `permits/set_grant/invalidate` |
| src/lib.rs | 148 | module tree, `run()`, scheduler-worker, ~29 named Rune scenes |
| src/catalog.rs | 117 | bundled agent catalog parse/search (`Catalog`, `Template`, PAGE_SIZE/REVISION) |
| src/services.rs | 93 | `Message/Role`, `MockChat` scripted replies, demo STARTERS/ACTIVITY fixtures; `#[allow(dead_code)] pub mod chatgpt` |
| src/workspace.rs | 83 | `Section` enum (11 sections) + `Item` |
| src/workflows.rs | 54 | 7 editable starter plans (`STARTERS`: Job Buddy, Scout, Groovy, Orbit, Xboard, Crusoe, JARVIS) |
| src/ui/mod.rs | 17 | 11 UI submodules |
| src/main.rs | 5 | binary entry |
| src/services/chatgpt/identity-fixtures.json | — | synthetic JWKS + valid/negative ID-token fixtures (keys: jwks, valid, wrong_issuer/audience/nonce/azp/key, expired, tampered) |

Concentration risk: top 5 files = 8,354 LOC (39%); `app.rs`+`ui/dialogs.rs`+`storage.rs` alone 6,109 LOC. UI total (view+ui+widgets+theme) ≈ 6,900 LOC.

### Cargo dependencies (direct; Cargo.lock has 554 packages)

| Dep | Version | Purpose (from usage) |
|---|---|---|
| base64 | =0.22.1 | PKCE/JWT encoding (chatgpt, identity) |
| ring | =0.17.14 | crypto digest/signature primitives (identity/runs/intelligence paths) |
| rustix | =1.1.6 (fs, process) | descriptor-relative vault file ops, process/launcher safety |
| zeroize | =1.9.2 | secret buffer clearing (OAuth/identity) |
| directories | 6 | OS local data/config paths (storage, vault) |
| image | =0.25.10 (png/jpeg/webp, no defaults) | avatar/library image decode/crop |
| reqwest | =0.12.28 (json, rustls-tls, no defaults) | provider/ChatGPT/tools HTTP(S) |
| rusqlite | =0.32.1 (bundled) | SQLite persistence everywhere |
| serde_json | 1 | JSON payloads/context/catalog (note: **no `serde` derive dep**; manual `Value` handling) |
| tokio | 1 (rt, time, sync, macros) | async runtime for provider/tools/ChatGPT transport |
| rune | git anomalyco/rune rev a62f7a4f… | native GUI framework/AppSpec/scenes/Inspector |
| rune-kit | same git rev, no defaults | GUI components/theme kit |
| [patch.crates-io] wgpu-hal, naga, winit, sctk-adwaita, parley_engine | same git rev | Rune's patched graphics/windowing/text stack — supply-chain/pin risk, must move together |
| feature `hot` = rune/hot; profile `rune-hot` | — | hot-reload dev profile (patch list in rune.toml: view.rs, ui/**/*.rs) |

No anyhow/thiserror/tracing/log/env_logger, no web framework, no ORM, no proptest/rstest. Exact-pin (`=`) style for most crates; `directories 6`, `serde_json 1`, `tokio 1` are the loose ones (lockfile pins actuals).

### starter/, scripts/, examples/, assets/, references/, docs/

- **starter/**: only `starter/README.md` (83 lines) — not a code tree. `scripts/export-starter.sh` (33 lines) copies an explicit allowlist (~55 files incl. catalog, docs, QA scripts) to a new dir, renames package to `stillroom-starter`, appends `[lib] name="muse_inspired"`. `scripts/smoke-starter.sh` wraps export+smoke. Risk: allowlist drift (new src files silently omitted from export; it currently lists all current src files by inspection, but nothing enforces it).
- **scripts/** (15 files): `build-agent-catalog.py` (64; builds catalog from reviewed Agency checkout, never executes templates), `export-starter.sh`, `smoke-starter.sh`, `launch-live-acceptance.sh` (isolated owner-attended workspace, umask 077, no sign-in triggered), `qa-frontend.sh/.py` (fmt/check/clippy/test + render inventory), `qa-advanced.sh` (nextest+llvm-cov), and native-journey harnesses `qa-execution.py` (174), `qa-intelligence.py` (178), `qa-personal.py` (197), `qa-tools.py` (220), `qa-release-hold.py` (249), `qa-workflow-starter.py` (146), `qa-public-web.py` (115, opt-in real GET example.com), `qa-live.py` (39, Inspector smoke). These are the integration/native test layer — Python + Rune Inspector + loopback HTTP fixtures, disposable DBs.
- **examples/**: `intelligence_native.rs` (4 LOC, just `muse_inspired::run()` isolated binary), `theme_gallery.rs` (57 LOC, public theme/widgets preview, no storage/provider).
- **assets/**: `assets/agency/catalog.json` (4.05 MB, schema_version 1, **268 templates / 18 divisions**, source+revision+license fields) + `LICENSE`. Bundled via catalog.rs.
- **references/**: 3 clean-room Muse comparison notes (`feature-matrix.md` 22, `frontend-reference-review.md` 25, `muse-layout.md` 50 lines) — **stale** (see discrepancies).
- **docs/**: 23 Obsidian notes incl. Requirements (299 lines, 262 SR IDs), Progress (130), plus root README (222), QA.md (50), DESIGN/PHASE2/PRODUCT_RECONSTRUCTION/VISUAL_CORRECTION/REFERENCE/AGENTS.

## 2. Test inventory (read; not executed here)

**130 `#[test]` total, 0 `#[tokio::test]`, 0 proptest/rstest, no `tests/` integration-test directory, no benches.** 19 files have `mod tests` (+ extra `intelligence_tests` in runs/storage, `review_regressions` in intelligence_app, `provider_context_tests` in app, `intelligence_native_tests` in view; 30 `#[cfg(test)]` markers). **2 `#[ignore]`** — both owner-attended live ChatGPT tests in `runtime.rs` (`owner_attended_live_catalog`, `owner_attended_live_inference`). So default suite = 128 runnable + 2 ignored, matching Progress/Authorized-Tools documented "128/128 nextest, two live tests skipped". Fixtures: inline synthetic DBs/loopback servers in test modules + `identity-fixtures.json`; catalog test validates bundled 268-template data. Native/integration evidence lives in `scripts/qa-*.py`, not Cargo tests.

| File | n | Capability / test names |
|---|---:|---|
| src/view.rs | 22 | UI Runtime: chat_routes_keyboard_and_button_submissions…, starter_prompt_and_appearance…, history_search_rename_delete…, workspace_tasks_and_content_search…, message_actions_and_attachment_draft…, reference_pages_profile_and_goal_flows…, reply_is_sent_with_original_reference_and_avatar_studio_saves, shortcuts_panel…, shortcut_keys_route…, bots_create_switch_computer_and_separate_chats, integration_setup_controls…, feed_and_spaces_cross_screen_workflows, bot_edit_return_and_new_conversation_stays_in_bot, computer_returns_to_the_origin_and_bot_library_routes, feed_and_idea_actions_preserve_source_and_open_drafts, duplicate_space_is_rejected…, semantic_controls_across_all_suggestion_categories, marketplace_review_cancel_filter_and_import, native_appearance_controls_update_preview_and_reset, native_archive_and_restore…, mobile_library_and_connector_navigation_and_filtering, native_identity_soul_memory_search_correct_forget_and_context_trace |
| src/storage.rs | 21 | persistence/restart/migration: chats_drafts_and_nonsecret_settings_survive_restart, provider_settings_save_model_and_reject_invalid_configuration, message_reply_and_pending_reply_survive_restart, multiple_bots_profiles_and_chat_ownership_survive_restart, feed_preferences_persist, imported_agent_preserves_provenance_and_independent_edits, fresh_workspace_is_empty_and_demo_remains_synthetic, command_submission_and_draft_clear_are_atomic_across_restart, unreadable_run_does_not_hide_saved_chats, presentation_preferences_survive_restart_and_reset, archive_retains_transcript_owner_and_draft_after_restart, library_import_attach_remove_and_restart_are_local_and_scoped, current_schema_opens_during_a_short_writer_lock_and_deleted_chat_cancels_pending, personal_permissions_and_ordered_plan_survive_restart, revoking_goal_cancels_queued_plan_and_no_stale_approval, revoke_then_regrant_never_revives_approved_context, memory_grant_policy_survives_restart_without_cross_agent_leak, component_upgrade_restart_preserves_user_data_soul_memory_and_grants, migration_seeds_original_identity_before_legacy_first_edit, combined_context_binds_memory_and_personal_grants_to_same_approval, future_component_schema_is_rejected_without_downgrading_it |
| src/runs.rs | 11 | approvals/execution: durable_approval_scope_replay_revoke_and_restart, note_operation_is_bound_and_committed_once, reasoning_claim_is_single_use_and_interrupted_runs_never_repeat, reasoning_context_is_immutable_and_completion_is_claim_bound, stopped_dispatched_reason_is_unknown_and_never_replayed, approval_receipt_rejects_post_approval_payload_tampering, memory_edits_and_revoke_regrant_invalidate_exact_durable_context, imported_read_is_owned_immutable_and_requires_approval, external_claim_is_single_use_and_demo_is_default_deny, delegated_task_creates_one_unapproved_recipient_run, v11_migration_keeps_receipts_and_events_and_running_claims |
| src/services/chatgpt.rs | 11 | OAuth contract: authorization_uses_official_public_client_contract, callbacks_fail_closed, identity_alone_does_not_enable_plan_and_payload_uses_responses, pkce_matches_rfc7636_vector, fresh_attempts_bind_distinct_random_values_and_exact_loopback, invalid_callback_preserves_attempt_and_terminal_callbacks_cannot_replay, denied_and_expired_attempts_close_listener, callback_http_rejects_wrong_host_path_method_and_duplicate_host, real_loopback_callback_accepts_only_matching_attempt_and_never_reflects_code, token_request_is_pinned_and_token_response_is_not_a_verified_session, optional_refresh_token_must_be_absent_or_nonempty_string |
| src/intelligence.rs | 10 | Soul/memory: preparation_metadata_is_scoped_and_does_not_retain_memory_bodies, trace_write_rechecks_grants_without_relying_on_global_revision, reviewed_catalog_identity_policy_prose_is_not_a_secret_value, serialized_soul_budget_and_new_identity_secret_values_are_rejected, soul_revisions_preview_optimistic_save_reset_and_independent_identity, memory_crud_dedup_conflict_review_and_forget_preserve_tombstones, default_deny_agent_isolation_grant_revision_and_revocation, source_aliases_correction_rejection_and_inflight_extraction_suppression, malicious_data_stays_json_data_budgeted_relevant_and_not_authority, both_provider_formats_receive_same_scoped_low_trust_data |
| src/services/provider.rs | 10 | provider transport: bot_instructions_are_system_context_without_tools_or_history_mutation, rejects_insecure_or_credentialed_endpoints, receives_sse_deltas_and_done_from_local_provider, only_stop_is_an_explicit_success, sse_stop_completes_but_null_requires_done, incomplete_replies_fail_even_with_done_or_json_text, json_and_sse_require_affirmative_success, reports_status_and_timeout_without_exposing_response_body, dropping_stream_closes_live_request, key_binding_blocks_destination_changes_before_transport |
| src/services/chatgpt/runtime.rs | 8 (2 ignored) | missing_content_type_requires_sse_prefix_and_terminal, large_catalog_is_not_limited_like_identity_tokens, owner_attended_live_catalog*, owner_attended_live_inference*, model_visibility_and_unique_slugs, responses_require_completed_and_never_accept_truncated_or_failed, launcher_environment_is_allowlist_only, cancellation_and_exchange_have_exclusive_phase_boundary |
| src/app.rs | 7 | demo_soul_does_not_unlock_live_provider_or_real_library, demo_and_temporary_dispatch_are_mock_only_even_with_live_config, blocked_upgrade_reopens_without_editable_temporary_workspace, startup_storage_failure_is_explicit_and_temporary, provider_context_is_owned_by_selected_bot_and_chat, busy_database_retries_without_new_edits_and_persists_once, newer_revision_is_never_overwritten_by_automatic_retry |
| src/intelligence_app.rs | 7 | extraction_parsing_fails_closed_and_keeps_inferences_distinct, soul_cancel_save_and_immediate_request_context_use_saved_identity, remember_cross_conversation_correction_and_personal_default_deny, legacy_snapshot_edits_and_imported_instruction_text_remain_persistable, temporary_context_enforces_same_serialized_soul_limit, profile_rename_immediate_send_flushes_identity_projection, extraction_completion_keeps_unrelated_draft_and_checks_inflight_forget |
| src/jobs.rs | 6 | required_and_ai_answers_must_be_confirmed, approval_is_bound_to_exact_payload_and_consumed_once, ambiguous_submission_cannot_be_retried_or_cancelled, known_failure_restarts_detection_and_requires_fresh_review, malformed_fields_and_unreviewed_submit_rejected, lifecycle_transition_matrix_rejects_disallowed_actions |
| src/services/chatgpt/identity.rs | 5 | signed_id_tokens_validate_signature_and_binding, first_grant_marker_survives_restart_without_any_credential, verified_records_are_atomic_isolated_and_owner_only, refresh_identity_cannot_change_subject_or_nonce, descriptor_relative_vault_resists_path_substitution_and_symlinks |
| src/tools.rs | 3 | public_reader_blocks_private_network_and_non_https_targets, exported_results_never_overwrite_existing_files, destinations_and_rpc_are_strict |
| src/schedule.rs | 2 | recurring_pause_resume_coalescing_and_one_shot_are_durable, competing_workers_create_exactly_one_due_review |
| src/catalog.rs / context_access.rs / library.rs / personal.rs / plans.rs / profile.rs / workflows.rs | 1 each (7) | pinned_library_is_complete_and_searchable; memory_permissions_default_deny_scope_revision_kind_and_revoke; import_is_bounded_and_owner_scoped; legacy_goals_migrate_once_and_sharing_is_revoked_by_edit; replayed_terminal_does_not_advance_and_grant_reissue_never_restores_plan; avatar_import_is_cropped_and_can_be_reset; all_starters_are_valid_bounded_reviewable_plans |

Gaps by construction (read): thin unit coverage for tools (3), schedule (2), plans/personal/context_access (1 each) relative to their security weight — compensated in docs by qa-tools/qa-personal native scripts, which are not run by `cargo test`. No tests at all in ui/* modules, theme, widgets, workspace, services.rs, lib/main (covered indirectly via view.rs Runtime tests).

## 3. Shared capability subsystems already present (for implementation briefs)

| Subsystem | Present? | Key symbols / files | Boundary (read + docs) |
|---|---|---|---|
| Memory / Soul | **Yes, full local** | `intelligence::{Soul,Memory,create,suggest,review,edit,forget,set_share,retrieve,assemble,assemble_combined,record_preparation}`, `intelligence_app::{remember_from_chat,extract_memory_suggestions,preview_context}`, ui/intelligence | Lexical relevance (not embeddings), max 12/2048B context, pending-review inferences, tombstone forget; no sync/import, no model-facing memory-write tool |
| Goals / planning | **Yes** | `personal::{Record,create,change,context}`, `plans::{Step,Plan,parse,create,can_dispatch,terminal,reconcile,invalidate_goal}`, `workflows::STARTERS` (7) | User-authored ordered plans, step-by-step approval; goal revision/grant checked; not autonomous planning |
| Scheduling | **Yes** | `schedule::{Schedule,create,list,cancel,pause,tick}`, `lib::run --scheduler-worker`, app `/schedule` `/every` handling | Note/checklist/reason only (tools not schedulable — test asserts mcp-call rejected); proposals only, coalescing, no daemon install/triggers/notifications; GUI tick ~2s |
| Authorized tools | **Yes, typed registry** | `runs::Operation` 10 ops: draft_note, draft_checklist, reason, read_library, open_website, fetch_website, open_app, mcp_list, mcp_call, delegate; `tools::{website,valid,snapshot,local,export_new,invoke}` | User-originated only; model output is data; public-HTTPS read (pinned public IPv4, 256KiB, no redirects/cookies), allowlisted app launch (calculator/editor/files), create-new export; no shell/browser automation/file editing |
| MCP | **Yes, restricted client** | `tools::invoke` MCP path, VERSION 2025-11-25, endpoint validation (`/mcp`, loopback) | Trusted loopback Streamable HTTP only; initialize/tools-list (1 page)/tools-call; no stdio/hosted/auth/callbacks/pagination; server identity not pinned |
| Delegation | **Yes, handoff only** | `Operation::Delegate`, `tools::delegate_payload/snapshot/local`, runs test delegated_task_creates_one_unapproved_recipient_run | Recipient gets own awaiting reason proposal + own context; no private-memory transfer, no parallel/team coordinator |
| Providers | **Yes, two** | `services::provider::ProviderConfig/start/start_tool` (OpenAI-compatible, key bound to canonical endpoint), `services::chatgpt::{begin,poll_callback,verify,plan_authorized,responses_body}`, `identity::Vault/VerifiedSession`, `runtime::{AuthJob,inference,accounts}`; `MockChat` offline | No Anthropic/Ollama-specific adapter (generic OpenAI-compatible only); ChatGPT = official SIWC/Responses; credential vault is owner-only plaintext files on Linux, not OS keyring (docs explicit) |
| Frontend | **Yes, native** | `view::view`, ui/{activity,bots,catalog,chat,components,dialogs,intelligence,library,product,sidebar,workspace}, theme/widgets (public), ~29 scenes in lib.rs | Rune desktop/mobile-width responsive; connectors/voice/call/email are setup/preview UI only; computer viewer is preview, not agent-controlled |
| Approvals/permissions | **Yes, core** | `runs::{decide,execute_one,execute_one_scoped,finish_reason,insert_proposal}`, `agent_run_approvals` SHA-256 receipt, `context_access::{permits,set_grant,invalidate}` | See §5 |
| Catalog/marketplace | **Yes** | `catalog::Catalog`, assets 268/18, ui/catalog | Import grants no capabilities; no sharing/export of templates, no specialist execution implied |
| Jobs (Job Buddy) | **Partial/orphaned** | `jobs::{Application,Review,approve,begin_submission,…}` 6 tests | In-memory state machine, **not wired to app/storage/UI** (grep: only lib.rs pub mod); Job Buddy starter plan is the user-facing path instead |

## 4. Persistence (SQLite)

Single DB file (OS local data dir or `STILLROOM_DB_PATH`), `PRAGMA user_version` core schema **v11** + independent component migrations (intelligence v1, personal v1, core_reliability v1) to avoid version collisions; future/unknown component schema rejected, no downgrade path. `storage.rs` readiness check expects 22 named tables at v11. Production tables (test-fixture CREATEs excluded):

- Core: `chats, messages, settings, workspace_items, profile, bots, feed_preferences, presentation_preferences, archived_conversations, core_reliability_migrations`
- Intelligence: `intelligence_migrations, agent_souls, soul_versions, memories, memory_versions, memory_fingerprints, memory_sources, memory_suppressed_sources, context_preparations`
- Personal/plans: `personal_context, personal_context_migrations, task_plans, task_plan_steps`
- Execution: `agent_runs, agent_run_events, agent_run_approvals` (+ immutable-approval trigger per docs), `context_read_grants`
- Schedule/library: `scheduled_proposals, scheduled_occurrences, local_library`

CHECK constraints encode operation/target/status/kind enums in-schema (defense in depth with Rust enums). Credentials are **not** in SQLite (env key / vault files); settings store mode/base_url/model/chatgpt_client selection only.

## 5. Permission / approval model (in code)

Default-deny, typed, user-originated: proposal row (`awaiting`) → user decide → SHA-256 approval receipt over canonical owner/operation/target/payload/context stored atomically → one-time claim → execute → terminal status (`completed/failed/unknown/cancelled/denied/revoked`); unknown outcomes never auto-replayed; receipt mismatch or missing legacy receipt cancels. Context reads are revision-specific grants (`context_read_grants` kind memory/goal/preference × resource × revision × bot); edit/revoke invalidates, revoke→regrant never revives old approval/context. Demo/temporary (storage-failure) sessions are mock-only and cannot dispatch live provider/tools. Catalog import, memory content, tool results, and model responses confer no authority. Scheduled/delegated work only ever creates new awaiting proposals. Jobs module has its own exact-payload single-use approval, but is disconnected from this shared dispatcher (QA-004's original concern is now addressed for runs, not for jobs).

## 6. Error handling / logging / observability; code health

- **Errors:** no anyhow/thiserror. Domain code returns `rusqlite::Result` and abuses `rusqlite::Error::InvalidQuery` as generic validation error (77 `rusqlite::Error` mentions); UI/app layer uses `Result<_,String>` with user-safe messages, deliberately not leaking response bodies/secrets. Typed errors only in `jobs::Error`, `identity::IdentityError`, `chatgpt::CallbackError/ExchangeError`, `storage::SaveError`. 171 `map_err` sites. Risk: InvalidQuery conflates validation vs DB failure for callers/telemetry.
- **Logging/observability:** essentially none — no tracing/log crate; 3 `eprintln!` (scheduler-worker only) + 3 `println!` in ignored live tests. Audit trail is DB-native instead: `agent_run_events`, `context_preparations` (metadata only), memory/soul version tables. No metrics, no structured logs; docs note native debug logs show main-thread IO delays/unkeyed-sibling warnings (Rune), unprofiled.
- **TODO/FIXME/unimplemented!/todo!:** **0 / 0 / 0 / 0** in tracked source+docs (analyzer self-matches excluded). `unreachable!` ×2 (jobs.rs:447,485), `panic!` only in tests, `expect(` ×6 prod (fixed URL, checked catalog, valid theme color, validated context), `unwrap()` ≈30 prod (approx, pre-first-`#[cfg(test)]`) vs ≈868 in tests. `#[allow(dead_code)]` ×1 (services.rs chatgpt mod).
- **Dead/orphan hints:** `jobs.rs` unwired (above); demo fixtures `services::ACTIVITY/STARTERS` retained for demo; `examples/intelligence_native.rs` is a duplicate entry point; starter README still describes pre-tools feature set (see below).

## 7. Docs claims vs code — discrepancies

Documented executed evidence (not re-run here): Progress final checkpoint 128/128 nextest +2 skipped, strict Clippy/build/fmt/pins, qa-tools/qa-public-web (example.com)/qa-workflow-starter native passes, schema v11; Integrated Acceptance 116→118/118 + owner-attended live ChatGPT catalog (9 models)/inference/restart PASS, HOLD for independent retest + refresh/revocation; Persistent Intelligence Verification 92 tests, 82.70% lines/75.78% functions, 6/6 targeted mutants, starter export 31/31 file hashes (at 28b5bbe); Independent Verification baseline 46→50 tests, QA-001..006; QA.md 26 tests/174 renders; Release Hold Retest 75/75. **All docs consistently say Release HOLD, no main merge/push, no full parity** — consistent with code state.

| # | Claim (doc) | Code at HEAD | Verdict |
|---|---|---|---|
| 1 | Progress/Authorized Tools: 128/128 + 2 skipped | 130 #[test], 2 #[ignore] inventoried | **Consistent** (count read; pass status documented only) |
| 2 | Catalog 268 templates / 18 divisions | catalog.json parsed: 268 / 18 | Consistent |
| 3 | Schema v11, receipts/events preserved | user_version=11 migration in runs.rs, v11 test present | Consistent (read) |
| 4 | QA.md: 26 tests; scheduling/computer/notifications deferred; no coverage % claimed | 130 tests; schedule/tools/delegation implemented; coverage measured in other docs | **Stale** — QA.md not updated since frontend pass |
| 5 | Development Checkpoint table: no scheduler/MCP/delegation; memory+goals separate branches not integrated; ChatGPT synthetic-only; IR-01..06 open | All integrated at HEAD; live acceptance documented; superseding notes appended at doc end (§59-63) but table unchanged | **Stale/misleading if table read alone** |
| 6 | Independent Verification: QA-004 (no shared dispatcher), QA-005 (jobs in-memory), QA-006 (fresh workspace seeded) open | Dispatcher+receipts exist (runs.rs); fresh-empty test exists; **jobs still in-memory/unwired** | QA-004/006 addressed in code; QA-005 still accurate; doc follow-ups partially note this |
| 7 | Persistent Intelligence Verification: goals integration requires merge; no live ChatGPT | Both since integrated/done per later docs+code | Stale (historical branch evidence, correctly labeled at time) |
| 8 | Release Hold Retest: HOLD pending Dot retest + live OAuth | Live OAuth done (documented); independent retest of final commit still outstanding per Progress | Partially superseded; HOLD itself still consistent |
| 9 | references/feature-matrix: 10/10 tests, no memory/scheduling/automation | 130 tests, all present | **Stale** |
| 10 | starter/README: mock+provider+SQLite+gallery; routines/notifications/computer deferred; no tools/schedule/MCP/delegation mention | Export allowlist now includes tools/schedule/workflows + qa-tools scripts, but README text largely pre-dates them | **Stale export docs** — exported starter undersells/misdescribes itself |
| 11 | Progress early sections (26/35/38…92/116/118 tests, coverage 86.73%→82.70%, mutation 3/5→6/6) | Historical checkpoints | Not discrepancies, but **no current coverage/mutation % exists for HEAD** — last measured pre-tools; do not quote 82.70% as current |
| 12 | Requirements register: only SR-032 checked of 262 | Code implements far more than 1/262 | Register is formal-closure tracking, not implementation % (docs say so); still a traceability gap for briefs |
| 13 | "Headless proposal worker" / scheduling | Present but requires explicit env + manual launch; no installed daemon | Consistent with docs' own limits; briefs must not assume background service |
| 14 | Branding T.A.R.A. | Package/binary/env/DB still `muse-inspired`/`STILLROOM_*` (docs acknowledge preservation) | Known, intentional; rename is a migration project |

No claim-vs-code discrepancy found where docs assert a capability that is absent from code at HEAD, except the jobs/Job-Buddy implication: docs are careful ("foundation", "no ATS"), but a reader could assume `jobs.rs` is part of the app — it is not wired in.

## 8. Risks / notes for implementation briefs

1. **Reuse, don't rebuild:** memory/Soul, goals/plans, scheduling, approvals/receipts, MCP client, delegation handoff, both providers, catalog, and native frontend all exist with tests — briefs should extend `runs::Operation` + `tools::valid/snapshot/local/invoke` + plan-step CHECK constraints together (schema v12 migration pattern exists in runs.rs v11).
2. **Extension seams are narrow:** most modules crate-private; `State`/`Store` façades must be touched for any new capability; app.rs/dialogs.rs/storage.rs are merge-conflict hotspots (docs' parallel-branch history shows this repeatedly).
3. **No observability stack** to plug into; add tracing/logging deliberately if briefs need it. Error type is `rusqlite::Error::InvalidQuery` by convention — new domain errors should not silently follow it.
4. **Test strategy:** unit tests inline + Python native journeys; new tools need both (tools.rs has only 3 unit tests). Live ChatGPT tests are ignored/manual. No integration-test dir, fuzz, or property tests.
5. **Supply chain:** Rune + 5 patched crates from one git rev; starter export allowlist drift; 554-package lockfile for a 21.5k-LOC app.
6. **Security boundaries to preserve:** default-deny receipts, revision grants, demo containment, loopback-only MCP, public-IP-pinned fetch, owner-only plaintext vault (not keyring), unknown-never-replay.
7. **Docs hygiene:** QA.md, Development Checkpoint table, references/, starter/README need refresh before external/starter distribution; coverage/mutation need re-measurement at HEAD if quoted.

## 9. Confirmation

No production code, install, credentials, or remotes were modified. Writes were: (1) new analysis worktree/branch `analysis/codebase` at HEAD, (2) temporary analyzer scripts there (removed), (3) this report locally and uploaded to the worktree as `ANALYSIS-codebase.md`. No cargo build/test was run; all execution claims are documented evidence, labeled as such.
