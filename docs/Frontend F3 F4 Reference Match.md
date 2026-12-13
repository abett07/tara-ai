# Frontend F3+F4 — Activity + Identity/Soul/Memory (2026-12-13)
Branch feat/muse2-frontend-f3-f4 rebased onto integration 9bdb43d (combined gate INTEGRATED rev433). Unique hunks only vs coordinator F3-F6 in 3657e5c/9bdb43d; duplicate intelligence-back dropped (coordinator TOUCH_TARGET retained). Production untouched, release HOLD, no credit.
- F3 Activity inspector: close 32->44, edit-avatar 34->44 (radius/offset adjusted), tab bar 36->52 with tabs 28->44 + pressed(selected) state per activity_tab, collapse toggle 26->44.
- F4 Identity/Soul/Memory: Soul text inputs 40->44 height (intelligence back already TOUCH_TARGET in coordinator head, not redone). Memory scope pressed state already present, verified not redone.
- Blockers: screenshots 390/1024/1440 light/dark + Dot/Muse1 QA pending; coordinator F5/F6 already in base. Counts unchanged.

## Touch remainder vs Dot rev434 (base 8c25472)
Dot rev434 undersize remainder after 8c25472 (tab 28->44, Soul input 40->44 already integrated; Timeline next card PASS all six, M4 cold-cron dc61cb1 integrated): mobile history launcher 38->44 (radius 22, unread dot offset adjusted), Identity Soul/Memory/context links 24->44 height, Memory search/topic fields 28->44 height, Memory save/cancel 24->44 height. Native accessibility-bounds test dot_touch_remainder_targets_at_least_44 (fail-first: history 38). Soul/Memory reference-Markdown document, unified toolbar and export/delete menu remain Partial; screenshots/Dot retest pending; counts unchanged, release HOLD.
