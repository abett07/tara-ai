# Frontend F1+F2 — reference match (2026-12-13)

Branch `feat/frontend-f1-f2` from integration `a9c4895`. Production untouched, release HOLD, no credit claim.

## References checked
- Owner recording `~/Videos/Screencasts/Screencast From 2026-12-13 09-07-31.webm` via audit `evidence/muse-owner-recording-20261213-090731/function-audit.tsv` (F01 composer/header, F02 mic, F03/F04 Activity/subagent, F06-F08 Identity/Soul/Memory, F10 searchable sidebar/SideChats, F15/F18 Library split-pane, F20/F24 grouped settings/permissions, F30 animated avatar, F31 scheduled tasks).
- Craft Anything deep rev280: 390 layout 71.30/detail 49.10, 1024 81.17/51.28, 1440 79.26/50.96; tokens light #fcfcfc/#f3f4f5/#e9eaeb/#b8dbfe, 8/16 spacing.

## Component map (src/ui)
activity.rs, bots.rs, catalog.rs, chat.rs, components.rs (composer/starters),
dialogs.rs (avatar studio/settings), intelligence.rs (Identity/Soul/Memory),
library.rs (split-pane/Library), product.rs, sidebar.rs (history/SideChats),
workspace.rs, mod.rs. Theme tokens in src/theme.rs.

## This slice
- F1: spacing/radius/touch/contrast tokens in theme.rs; light muted #77797e (4.25:1)
  -> #5f6368 (>=5.0:1 on page/layer01/layer02/white); icon-button contrast
  #0878eb -> #0866d9 (white 5.37:1). A1 checked-radio already present in
  dialogs.rs (integrated 843f260 lineage), verified, not redone.
- F2: composer attach/mic/cancel-reply 24/30 -> 44 touch target (F01/F02);
  sidebar history rows 37 -> 44 with selected fill + a11y_selected, menu/search/
  history/new-chat/Link/drawer/settings -> 44 (F10).

## Not in this slice / blockers
- Today/Yesterday grouping: Conversation has no timestamp field; needs schema slice.
- Activity inspector (F03/F04), Identity/Soul/Memory editor (F06-F08),
  split-pane/Library (F15/F18), grouped settings/permissions (F20/F24),
  scheduled-task cards (F31), animated avatar preview (F30): existing surfaces
  in activity/intelligence/library/dialogs; F3-F6 slices next, not claimed here.
- Screenshots 390/1024/1440 light/dark + Dot/Muse1 QA pending before credit.

## Tests
Focused `cargo test --locked --offline theme::tests` under heavy-build flock:
2/2 PASS. Full regression pending lead integration gate.
