# Frontend F3+F4 — Activity + Identity/Soul/Memory (2026-12-13)
Branch feat/muse2-frontend-f3-f4 rebased onto integration 9bdb43d (combined gate INTEGRATED rev433). Unique hunks only vs coordinator F3-F6 in 3657e5c/9bdb43d; duplicate intelligence-back dropped (coordinator TOUCH_TARGET retained). Production untouched, release HOLD, no credit.
- F3 Activity inspector: close 32->44, edit-avatar 34->44 (radius/offset adjusted), tab bar 36->52 with tabs 28->44 + pressed(selected) state per activity_tab, collapse toggle 26->44.
- F4 Identity/Soul/Memory: Soul text inputs 40->44 height (intelligence back already TOUCH_TARGET in coordinator head, not redone). Memory scope pressed state already present, verified not redone.
- Blockers: screenshots 390/1024/1440 light/dark + Dot/Muse1 QA pending; coordinator F5/F6 already in base. Counts unchanged.

## Touch remainder vs Dot rev434 (base 8c25472)
Dot rev434 undersize remainder after 8c25472 (tab 28->44, Soul input 40->44 already integrated; Timeline next card PASS all six, M4 cold-cron dc61cb1 integrated): mobile history launcher 38->44 (radius 22, unread dot offset adjusted), Identity Soul/Memory/context links 24->44 height, Memory search/topic fields 28->44 height, Memory save/cancel 24->44 height. Native accessibility-bounds test dot_touch_remainder_targets_at_least_44 (fail-first: history 38). Soul/Memory reference-Markdown document, unified toolbar and export/delete menu remain Partial; screenshots/Dot retest pending; counts unchanged, release HOLD.
- QUEUED-1540 remainder: Memory scope (Agent/Personal private), Suggest/Stop extraction and Inspect context-grant buttons 24->44 height, native bounds assertions. Search/topic/content a11y bounds 16px are the text line, not the control box (heights 44/44/60, pitch-proven); no fake fix.
Soul reference slice (muse2-soul-memory-reference, base a93bcb6): Preview now renders a Markdown document (`Soul::markdown()`, `# name` + `## Role/Purpose/Personality/Communication style/Values/Behavioral instructions`, `_Not set._` for empty) instead of raw POLICY+JSON context; Soul toolbar Preview (pressed state)/Reset draft/Cancel/Save Soul 24->44. Export/delete menu and Memory Markdown document remain Partial; screenshots/Dot retest pending; counts unchanged, release HOLD.

Coordinator rev466: Soul preview renders the same six fixed Markdown document sections as styled native title/headings and plain text values; arbitrary user text is not parsed into links/HTML/actions. Existing Markdown serialization is retained, not a full general-purpose Markdown editor. Memory Markdown, export/delete menu, resize and full video parity remain open.

Memory Markdown slice (muse2-memory-markdown, base d63bb5e): per-record Preview Markdown (44px, pressed) renders the exact listed revision as a structured document (title, revision/owner/status/origin/confidence/updated meta, plain body; user text not parsed into links/actions) from Memory::markdown(); Export Markdown inside the preview writes that exact snapshot via export_new (new file only, never overwrite, stale/unpreviewed snapshot rejected). Reviewed withdrawal already covers delete/forget. General Markdown editor/rich toolbar, screenshots/Dot retest remain Partial; counts unchanged, release HOLD.

Rev490 scoped Dot touch remainder: Timeline Review schedules/Inspect approvals, Goals category/toggle/remove and personal grant/edit/remove/archive controls raised to 44px outer hit areas; avatar export disabled copy now describes saved preset or custom image. No broader reference parity or hardware AT claim.

Rev490 integrates Muse2 9a3ebe7: exact stored record revalidated under BEGIN IMMEDIATE through exclusive new-file creation. Settings revision fenced, not advanced. Existing export non-overwrite and owner/dialog scope retained. Actual stale picker retest required; no full parity claim.

- Catalog touch 44 (Muse2 Lane F): marketplace/divisions Back 40x40, divisions selector 40 and division rows 42 raised to TOUCH_TARGET 44; native bounds test in src/ui/catalog.rs covers Marketplace + MarketplaceDivisions. Dot remeasure/screenshots pending; Partial.
Message action menu touch targets: Reply/Copy/React/Save to Collections/Create task rows raised 38px to the 44px TOUCH_TARGET; native bounds test message_action_menu_touch_targets_at_least_44. Partial retained; Dot remeasure/screenshots pending, no full parity claim.
Bot details touch slice (muse2-bot-details-touch-44, base cc7500d): Bot settings 40x40 -> 44x44, Edit/Open chat/Activity-Library tabs 38 -> 44, bot Library rows 42 -> 44, Activity/Library tabs expose pressed state. Native bounds/toggled test bot_details_touch_targets_at_least_44. Screenshots/Dot retest and broader frontend parity remain Partial; counts unchanged, release HOLD.
Input touch remainder (muse2-input-touch-44, base cc7500d): composer message-input and global-search-input 40->44 height. TextInput a11y bounds report the 22px text line, not the control box, so the native test taps 21px below center (inside 44, outside old 40) and types; fail-first red on 40px heights. Screenshots/Dot retest pending; counts unchanged, release HOLD.
Sidebar touch targets: demo Main chat (36px) and Garden club channel (38px) rows raised to the 44px TOUCH_TARGET; native bounds test sidebar_touch_targets_at_least_44. Partial retained; Dot remeasure/screenshots pending, no full parity claim.

- Hover actions touch 44 (Muse2 Lane G5): message reaction/reply/more 24->44 TOUCH_TARGET in src/widgets.rs, parity-audit ranked sub-44; Dot remeasure pending, Partial.

Bot secondary touch targets (muse2-bot-secondary-44, base c663a2b): parity-audit ranked bot-hidden-filter, bot-soul, bot-memory and bot-suggestions default 24px heights raised to the 44px TOUCH_TARGET; native keyed-bounds test bot_secondary_touch_targets_at_least_44 (fail-first bot-soul height 24). Dot remeasure/screenshots pending; Partial retained, counts unchanged, release HOLD.

Settings secondary touch targets (muse2-settings-secondary-44, base c663a2b): parity-audit ranked settings-profile Edit and provider-settings Configure default 24px heights raised to the 44px TOUCH_TARGET; native keyed-bounds test settings_secondary_touch_targets_at_least_44 (fail-first settings-profile height 24). Dot remeasure/screenshots pending; Partial retained, counts unchanged, release HOLD.

Call/invite touch targets (muse2-call-invite-44, base c663a2b): parity-audit ranked call-control/invite-control compact 38x38 and wide h38 raised to the 44px TOUCH_TARGET; native keyed-bounds test call_invite_touch_targets_at_least_44 at 1440 and 390 widths (fail-first height 38). Dot remeasure/screenshots pending; Partial retained, counts unchanged, release HOLD.

Close/toggle touch targets (muse2-close-toggle-44, base c663a2b): parity ranked shortcuts-close 30x30 -> 44x44 and bot-notifications toggle 54x30 -> 54x44 with knob recentered; native test close_toggle_touch_targets_at_least_44 (fail-first height 30). Dot remeasure pending; Partial retained, counts unchanged, release HOLD.

Starter touch targets (muse2-starter-44, base c663a2b): parity ranked starter-0..2 h36 -> 44 TOUCH_TARGET; native test starter_touch_targets_at_least_44 (fail-first height 36). Dot remeasure pending; Partial retained, counts unchanged, release HOLD.

Back/cancel touch targets (muse2-back-cancel-44, base c663a2b): parity ranked#6 bot-back, dialog-cancel (Cancel/Close/settings close) and workspace-back h40 -> 44 TOUCH_TARGET; native test back_cancel_touch_targets_at_least_44. Dot remeasure pending; Partial retained, counts unchanged, release HOLD.

Appearance/create touch targets (muse2-appearance-create-44, base 44869f6): parity-next3 ranked appearance-light/dark/system h42 and create-bot 42x42 raised to the 44px TOUCH_TARGET (radius 21->22); appearance-mode-* already h44 untouched; native test appearance_create_touch_targets_at_least_44. Dot remeasure pending; Partial retained, counts unchanged, release HOLD.
