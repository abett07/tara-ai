# Avatar Swarm Integration (Agent6 coordination, 2026-12-14 17:08 CST)

Coordinator audit of the 5-agent avatar swarm. No lane files were edited by
Agent6; this doc is the unowned merge-order/denominator record. Pin is
`ddfdc2a`. Native CPU GLB (`src/avatar3d.rs`, compiled-in GLBs) is the
shipping in-app path; Three.js is prototype/browser only — the Rune app has
no webview.

## Measured denominator: 29/60 = 48%

Six categories, 10 points each. Points require landed-or-WIP evidence
observed in the trees at 17:07 CST, not claims.

| Category | Lane | Score | Evidence / gap |
|---|---|---:|---|
| Integrate | Agent1 `feat/avatar-threejs-webgpu-integrate` | 5/10 | WIP uncommitted: `src/avatar_web.rs` (359 lines, loopback allowlist server for compiled-in page/Three.js/GLBs), studio "Open 3D avatar (Three.js)" button in `dialogs.rs`, `avatar-style.js`, `assets/avatar-web/index.html`. Not committed, no compile/screenshot proof seen. Browser surface, not embedded. |
| Shapes | Agent2 `feat/avatar2-glb-shapes-1655` | 7/10 | Committed `66a402a`: all 9 GLBs regenerated (kidney Bean, lobed Cloud, inset eyes, layered cheeks) + `scripts/build-avatar-pack.py`. No screenshot proof; binary-conflicts Agent4. |
| Materials | Agent3 `feat/avatar3-materials-lighting-1655` | 6/10 | Uncommitted new files only: `avatar-materials.js` (406 lines), `avatar-materials.test.mjs` 7/7 pass (Agent6 reran), `MATERIALS.md`, proof page, 1 screenshot. Not wired into `avatar-threejs.js`/`index.html` or Agent1 allowlist. |
| Animations | Agent4 `feat/avatar-agent4-animations` | 6/10 | Uncommitted: clips in all 9 GLBs + build script, native sampler/crossfade in `src/avatar3d.rs` (+322), `avatar-animations.js` + test 3/3 pass (Agent6 reran). Based on pre-Agent2 shapes; no native compile/screenshot proof seen. |
| UI premium | Agent5 `feat/avatar5-ui-premium-1655` | 4/10 | Uncommitted `src/ui/dialogs.rs` +70/-20 (gradient/shadow studio card, selected-shape highlight, pose pills). No compile/screenshot proof seen; same file Agent1 edits. |
| Screenshots | all | 1/10 | Only `evidence/avatar3-materials/materials-proof-cloud-bean.png` (900x700, 154K) exists across the five trees. |

Screenshot denominator (10): studio UI, Three.js Cloud/Bean/Frog/Star
(4 v1 presets), poses idle/talking/happy/thinking, materials proof.
Only the materials proof exists.

## Bases and collisions (merge hazards)

- Agent1/Agent4/Agent5 sit on pin `ddfdc2a`. Agent2/Agent3 sit on
  `840221c`, a descendant of the pin carrying M3/I2 commits — cherry-pick
  Agent2 `66a402a` alone; do not merge `840221c` into the avatar line.
- Agent2 vs Agent4: both rewrite all 9 `assets/avatars/*.glb` and
  `scripts/build-avatar-pack.py` from different shape bases. Never take
  either binary side. Merge the script hunks (shapes + clips), regenerate
  the pack once, verify all 9 GLBs carry both new geometry and clips.
- Agent1 vs Agent4: both edit `prototypes/avatar-webgpu/avatar-threejs.js`.
- Agent1 vs Agent5: both edit `src/ui/dialogs.rs` inside `avatar_studio`
  (Agent1 adds the Three.js button/labels; Agent5 restyles the card).
- Agent3 is collision-free (new files only) but unwired: materials must be
  imported by the Three.js entry and added to Agent1's `avatar_web.rs`
  asset allowlist, same for Agent4's `avatar-animations.js`, or the served
  page will 404 those modules by construction.

## Merge order

1. Agent2 shapes: cherry-pick `66a402a` onto pin.
2. Agent4 animations: merge script + `avatar3d.rs` + prototype hunks,
   regenerate GLBs once from the merged script, rerun node tests
   (animations 3/3, frame-budget) and native avatar tests.
3. Agent3 materials: land new files, wire into Three.js entry.
4. Agent1 integrate: land `avatar_web.rs` + studio button; extend the
   asset allowlist with materials/animations modules from steps 2-3.
5. Agent5 UI: rebase dialogs restyle over Agent1's dialogs hunk.
6. Proof pass: cargo avatar-focused tests, all prototype node tests, and
   the 10-shot screenshot matrix above (studio + 4 presets + 4 poses +
   materials) before any percent above 48% is claimed.

Disk note: `/run/media/gypsy/frr` was 14G free at audit time, below the
15G heavy-build floor — serialize cargo work and watch target growth.
