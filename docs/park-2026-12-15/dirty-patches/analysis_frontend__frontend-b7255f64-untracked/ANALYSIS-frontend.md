# T.A.R.A. frontend audit — native frontend vs Muse recording (read-only)

Date: 2026-12-11 · HEAD audited: `f6e7734` (clean at first check) · Method: source/doc reading only. No GUI launched, no build/test run, nothing modified on the laptop.
Capability-level comparison only; no competitor interface copied or reproduced.

## 1. Recording availability verdict — NOT ACCESSIBLE; documented description only

- `docs/Muse Recording Frontend.md:3` names the reference: user-supplied `130749.mp4`, ~2m47s, "visual workflow reference only; no private account content, copied imagery, or audio included in source."
- The file itself is **not in the repo**: a find over the whole tree (excluding `target/`) for mp4/mov/webm/mkv/png/jpg/jpeg/webp/gif returned **zero media files**. A name search for `*130749*` under `~/Documents` and `~/Downloads` (maxdepth 4) also returned nothing.
- `references/` contains only 3 text notes: `muse-layout.md` (3,806 B), `frontend-reference-review.md` (2,624 B), `feature-matrix.md` (3,268 B). `assets/` contains only `assets/agency/catalog.json` (4,053,874 B, JSON) + `LICENSE` (1,079 B) — an agent catalog, not recording media.
- `target/` contains only `tool-qa/`; the `target/muse-reference/` screenshots and `target/muse-qa/` captures/logs cited by `VISUAL_CORRECTION.md`, `references/muse-layout.md`, and `docs/Muse Recording Frontend.md:19` are **absent** on this checkout. `ffprobe` is not installed (not installed by me, per instructions), so no duration probing was possible — and there is no file to probe.
- **Therefore every "recording" claim below rests on the written description**, which is itself partial: it time-stamps only 0–33s, 72–108s, and 120–141s of a ~167s recording. Segments ~33–72s, ~108–120s, and ~141–167s are undescribed anywhere in the repo. Parity for those segments is **unknown**, not verified.
- Doc staleness warning: the recording doc says Goals was "awaiting integration" and Soul/Memory was an unmerged branch (`docs/Muse Recording Frontend.md:9,13`), but both exist in `src/` at this HEAD (see §3). `DESIGN.md:27,33,36` still describes schema v4/v5/v7 and a "blue dark palette," while `src/theme.rs` now uses neutral `#181818` dark. Treat docs as history; source below is ground truth.

## 2. What the recording reportedly shows (documented description)

From `docs/Muse Recording Frontend.md`, `docs/Dot Frontend Handoff.md`, `DESIGN.md`, `VISUAL_CORRECTION.md`, `references/*`:

- Profile tabs, avatar/header, a "computer" entry; avatar sharing, intros/dances, agent mail (0–33s).
- Goals, Library Files/Media, drawer navigation, connectors directory (72–108s).
- Settings + Appearance (120–141s); data controls/archive; permissions, secure store, devices, voice, app lock, notification preferences; Soul and Memory surfaces.
- Screenshot-derived layout (separate from recording): desktop 72px rail + 240px history + chat + 360px details at 1440×900; 52px six-icon bottom nav on phone; near-white light canvas, gray incoming / soft-blue outgoing bubbles, floating composer pill, floating call/invite controls (`VISUAL_CORRECTION.md`, `references/muse-layout.md`).
- `docs/Dot Frontend Handoff.md` (release HOLD) lists three confirmed defects relevant here: unfinished provider reply can be saved as completed; brief SQLite contention at startup can leave app in temporary mode; **deleting a chat can leave an approval that cannot be dismissed**. It also demands visual review at 390×900 and 1440×900 in both themes incl. scroll/keyboard/touch targets — not evidenced in-repo.

## 3. Native frontend map (source evidence)

**Framework:** native Rust, no webview. `Cargo.toml`: package `muse-inspired`, deps `rune` + `rune-kit` pinned to a git rev (wgpu/winit/parley stack via patch section). No egui/iced/tauri. Entry `src/main.rs:5` → `src/lib.rs` `rune::run(AppSpec…)` with setup/poll/on_key, min size, and ~35 named headless scenes (feed, goals, soul, memory, bots, library, connectors, settings, approvals, inbox, history…) — good snapshot-test surface. `#![forbid(unsafe_code)]`.

**State/navigation model:** single `State` struct (`src/app.rs:124` ff.) — conversations, active index, appearance/presentation, search, library, connectors, bots, personal records, plans, runs, schedules, dialogs, errors. Navigation is three orthogonal axes, no router/history stack:
- `Section` enum (`src/workspace.rs:2-14`): Search, Feed, Goals, Spaces, Artifact, Notes, Ideas, Tasks, Collections, Library, Connectors.
- `MobilePane` (`src/app.rs:25-31`): Chat / History / Activity.
- `Dialog` enum (`src/app.rs:33-68`): ~35 overlays/full-pages (Settings, Appearance, DataControls, ArchivedChats, Soul, Memories, Bots, Marketplace, BotComputer, AvatarStudio, previews…), dispatched in `src/ui/dialogs.rs:6-45`.
- Activity panel tabs are a bare `activity_tab: usize` with magic indices 0/1/4/2/3 (Timeline/Approvals/Computer/Identity/Inbox) in `src/ui/activity.rs:72-99` — fragile, and tab 4 isn't a tab at all (opens BotComputer dialog).

**Screens/components:**
- Shell `src/view.rs:9-160`: handheld (<900px) = single surface + 52px bottom rail, history as 82%-width drawer with scrim; desktop = 72px rail + optional 240px history + chat/section + optional activity panel; search as floating overlay card; app-menu popover. Breakpoints in `src/theme.rs:17-27` (handheld <900, compact <1200, activity 360/288px).
- Chat `src/ui/chat.rs`: stick-bottom transcript, reply quotes, streaming text with "Waiting for the provider…" status (`:87-90`), floating Call/Invite (preview-only, labelled as such `:124-160`), mobile centered avatar header, storage/notice alerts + Retry (`:166-196`). Composer `src/ui/components.rs:88-215`: 29px-radius pill, attach menu, mic-when-empty (voice preview), Send/Stop, reply preview bar. Empty chat = starters (`components.rs:40-86`).
- Sidebar/rail `src/ui/sidebar.rs`: grouped history w/ search; desktop rail = avatar, Bots, chats, search, Feed, Ideas, Goals, Spaces, Collections, Settings, New, Activity, Menu (`:468-573`); mobile rail = Chats, Feed, Ideas, Goals, Library, Menu (`:404-467`) — note Library only on mobile rail, Spaces/Collections/Bots/Activity only on desktop rail.
- Activity `src/ui/activity.rs`: avatar header w/ edit affordance + provider status, 5 icon tabs; Timeline is **synthetic fixture data** (`ACTIVITY`, demo+bot-0 only, `:100-161`); Approvals tab is real: schedules w/ pause/resume/cancel (`:175-234`) and runs w/ approve/deny/revoke/stop/export, exact payload/context disclosure (`:236-457`); Identity tab = 3 buttons to Soul/Memory/Context (`:458-476`); Inbox = empty state + "Create an email" → preview dialog (`:477-525`).
- Product pages `src/ui/product.rs`: Feed (demo cards; honest "No live feed items yet" `:174`), Ideas, Goals (categories + personal records w/ per-agent sharing + ordered plans w/ cancel, `:426-723`), Spaces, Artifact preview. Library/connectors `src/ui/library.rs`: per-agent Files/Media, import/search/add-to-draft/remove-confirm, limits disclosed (`:241`); connectors Available/Connected tabs with honest unavailable states (`:245-381`). Bots `src/ui/bots.rs`: directory/create/details, routine draft, notification toggle, computer card "Asleep · not connected" (`:383-423`). Catalog/marketplace `src/ui/catalog.rs` over `assets/agency/catalog.json`. Soul/Memory/Context `src/ui/intelligence.rs`. Avatar: original generated shapes/colors + bounded local image import, export PNG (`src/profile.rs:60-132`, `src/ui/dialogs.rs:707-804`); explicitly "not a rigged or animated mesh" (`profile.rs:132`).

**Theming:** `src/theme.rs` — Light/Dark/System, 5 chat palettes, 3 avatar sizes, 3 backdrops, persisted presentation; light `#fcfcfc`/incoming `#e9eaeb`/outgoing `#b8dbfe`, dark `#181818` (matches sampled reference values in `references/muse-layout.md`). Body 15/22. No font-size/density/reduced-motion settings found; no animation system in `src/` (grep: no anim/transition usage).

**Accessibility/keyboard:** real labels on icon buttons (`widgets::icon_action`, `src/widgets.rs:75`), `.label()` on inputs, roles (main/navigation/complementary/alert/status/button), `.pressed()` on toggles, `a11y_hidden()` on decoration/scrims, focus restoration for mobile history and search/new-chat (`src/app.rs:638-676`). Keyboard: only Cmd/Ctrl+F, Cmd/Ctrl+N, Esc variants, Enter-to-send (`src/app.rs:646-680`; shortcuts page `src/ui/dialogs.rs:1620-1713` lists exactly those 4). No focus-visible evidence, no skip links, no documented screen-reader pass. Touch targets: rail 44px (good), but activity tabs 28px high, collapse 26px, close 32px, composer attach/mic 24px (`activity.rs:92-98,116-123`; `components.rs:124-160`) — below 44px guidance.

**Empty/loading/error:** generally honest — empty chat starters, no-results search, library empty states, inbox empty state, approvals empty state w/ command hints (`activity.rs:407`), provider-waiting status, storage-recovery full-screen state (`view.rs:12-16`), alert-role errors in chat/library/approvals/settings. Weaker: several errors render as empty-string text nodes (e.g. `intelligence.rs:54-56`, `dialogs.rs:80`) and some error text lacks `role("alert")` (`dialogs.rs:277-278,786-788`).

## 4. Parity / gaps / intentional divergences (capability level)

**At or near parity (per description):** shell layout & responsive structure; chat + composer + message actions; grouped history/search/archive-restore; appearance settings breadth (arguably exceeds: palettes/avatar scale/backdrop); library Files/Media w/ explicit attach; connectors directory honesty; goals + plans; approvals w/ exact-payload review; Soul/Memory surfaces now present; settings grouping + data controls.

**Gaps (recording capability absent or stub):**
1. **Agent presence/animation:** recording shows avatar intros/dances/sharing (0–33s); native avatar is static art + PNG export. Sharing destinations, voice, call, invite, email are preview dialogs only (`dialogs.rs:168-203`). Intentional honesty, but presence is the product's core differentiator — biggest experiential gap.
2. **Computer entry:** present in 5 access points but "Asleep · not connected," no session (`bots.rs:411-422`); only approved local launchers/MCP prep buttons.
3. **Mail/inbox:** empty state only; no agent address, sending, or reading.
4. **Notifications:** per-bot preference toggle stored locally, "No delivery service is connected" (`bots.rs:355-377`); no notification center, badges, or OS notifications. Recording reportedly has notification preferences within a fuller settings tree (devices, app lock, secure store, permissions) — native settings has none of devices/app-lock/secure-store surfaces (`dialogs.rs:905-1115`).
5. **Feed/Ideas/Spaces/Artifact:** local/demo content; feed has no live generation, artifact is a synthetic preview.
6. **Schedule surface discoverability:** schedules live inside Approvals tab and are created via chat slash-commands (`activity.rs:407` hints); no dedicated schedule/calendar surface, no create/edit UI. Routines are inert text drafts (`bots.rs:424-428`).
7. **Memory/goals depth in UI:** memory review exists, but Identity tab is a 3-button stub; goals sharing/plan UI is dense form-like cards vs recording's category-first flow (per description).
8. **Known defect (HOLD):** orphan approval after chat deletion cannot be dismissed (Dot handoff) — approvals UI offers approve/deny/revoke only, no dismiss/archive for stale runs (`activity.rs:430-445`). Unfinished-reply-saved-as-completed and startup-contention items also remain open per handoff; `view.rs:12-16` recovery screen suggests partial work, unverified.
9. **Navigation consistency:** mobile vs desktop rail destination sets differ (Library vs Spaces/Collections/Bots/Activity); Notes/Tasks reachable only via Settings/app-menu; no back stack — Esc/dialog-close semantics vary by surface.
10. **Docs/evidence drift:** recording doc + DESIGN.md stale (see §1); cited QA captures absent; 82/82-test claim not re-verifiable from this checkout (22 tests in `view.rs`, ~120 `#[test]` total in `src/`).

**Intentional divergences (keep):** original icons/avatar/typography; blue-accent identity; explicit "preview only / not connected" labelling instead of fake functionality; local-first library limits (48/agent, 64KiB text, 384px previews, explicit add-to-draft then Send); archive ≠ deletion/revocation disclosure. These are trust strengths, not gaps.

## 5. Prioritized fixes (effort S/M/L + acceptance check)

| # | Fix | Effort | Acceptance check |
|---|---|---|---|
| P0 | Dismiss/archive action for orphaned/stale approvals; reproduce Dot-handoff delete-chat case | M | Scripted test: delete chat w/ pending approval → approval dismissible, no stuck card; approvals empty state returns |
| P0 | Verify/fix unfinished-reply-as-completed + startup SQLite contention in UI (recovery screen must clear or offer retry/export) | M | Fault-injection tests pass; recovery screen never persists silently; HOLD items closed with evidence |
| P1 | Dedicated Schedule surface (list/create/pause/cancel) instead of slash-commands + Approvals burial | M | Create/pause/cancel a schedule entirely via UI at 390 & 1440; survives restart |
| P1 | Unify rail destinations mobile/desktop; add back/return affordance + consistent Esc | S | Same destination set reachable ≤2 taps/clicks on both; scene snapshots at 390/1024/1440 |
| P1 | Touch targets ≥40px (activity tabs, composer attach/mic, close/collapse); focus-visible ring; alert role on all errors | S | Element-tree audit: no interactive element <40px in primary surfaces; keyboard-only walkthrough of chat→settings→approvals |
| P1 | Settings completeness or explicit scope note: devices, app lock, secure store, notification prefs grouped w/ honest states | M | Each recording settings group has a native row (working or labelled unavailable); no dead rows |
| P2 | Agent presence: subtle idle/typing avatar states + share sheet (export exists) — original art, reduced-motion respect | L | Presence states visible in chat/activity; reduced-motion setting disables them; no copied assets |
| P2 | Notification center (in-app list + badges) even before OS delivery | M | Approval/schedule events appear in center; badge clears on view; preference toggle gates it |
| P2 | Identity tab real content (soul/memory summary cards inline, not 3 buttons); goals category-first flow polish | M | Identity shows current soul/memory counts + last edits; goal creation ≤3 steps |
| P3 | Refresh stale docs (recording doc, DESIGN.md schema/palette, missing recording segments) + restore/commit QA capture evidence | S | Docs match HEAD behavior; every recording segment either described or marked unknown |
| P3 | Text scaling/density setting; contrast check of muted text (`#77797e` on `#fcfcfc`) in both themes | S | 125% text scale snapshot w/o clipping at 390; muted text ≥4.5:1 or token adjusted |

## 6. Blockers / confirmations

- Recording media **not accessible** (see §1); comparison is description-vs-source. Segments ~33–72s, 108–120s, 141–167s unknown.
- No GUI launched and no build/tests run (read-only audit; also an execution-risk flag on the repo content barred git/build/test operations — see parent report). Visual claims rest on geometry/tokens in source, not rendered pixels.
- Worktree `~/Documents/Projects/tara-analysis-worktrees/frontend` did **not** exist (siblings codebase/req-a…d did) and could not be created under the above restriction; upload to `…/frontend/ANALYSIS-frontend.md` is therefore pending parent/user action. Local deliverable written to `~/workspace/tara-audit-work/frontend.md`.
- Nothing on the laptop was modified; no prod/install/credentials touched; no push/merge.
