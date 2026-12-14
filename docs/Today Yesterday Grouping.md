# Today/Yesterday History Grouping

Pure grouping in `src/ui/history_grouping.rs`: `group_for` classifies a
supplied `updated_at_ms` against `now_ms` and a timezone offset into
Today / Yesterday / Previous 7 days / Older / Undated;
`grouped_indices` buckets display-order indices in that order,
preserving input order, non-empty buckets only.

Fail-closed: missing, negative, overflow, or future-day timestamps are
`Undated` — never guessed into a dated group.

## Schema blocker

Verified 2026-12-13 on integration `48bc169`: `chats`
(id/title/draft/named/reply_to/bot_id) and `messages` have no timestamp
column, and `Conversation` has no timestamp field. Every live
conversation is therefore `Undated` today; sidebar headers cannot show
real Today/Yesterday groups yet.

Next slice (coordinator-owned schema): additive
`ALTER TABLE chats ADD COLUMN updated_at_ms INTEGER` migration with
reopen proof, stamp on message send/rename, load into `Conversation`,
then render group headers in `src/ui/sidebar.rs` via `grouped_indices`.
No live DB was migrated by this slice.
