# swarm2-1800-avatar-exec — avatar merge finisher evidence

Date: 2026-12-14 ~18:13-18:25 CST. Worktree
`/run/media/gypsy/frr/tara-build/swarm2-1800-avatar-exec`,
branch `feat/swarm2-1800-avatar-exec`, base HEAD `860226d`
(shapes 5a5515e + animations b8dbacb + materials 860226d on ddfdc2a).

## Cherry-pick
- Inspected diffs first: `3001521` (Three.js integrate) is 1 commit on
  same base ddfdc2a; 9 files, 885+/22-.
- `git cherry-pick 3001521`: conflicts only in
  `prototypes/avatar-webgpu/README.md` and `avatar-threejs.js`
  (animations lane vs style lane). Resolved keeping both:
  imports of `avatar-animations.js` (POSES/CROSSFADE 280ms/FROZEN_TIMES)
  AND `avatar-style.js` (BODY_COLORS/LIGHTING/RENDERER_SPEC/materialSpecFor);
  2D fallback returns backend/clips/morphMeshes/pose/frozen/reducedMotion.
  README keeps Agent4 animations + Integrated sections.
- Merge gap found+fixed: merged `avatar-threejs.js` imports
  `./avatar-animations.js`, but `src/avatar_web.rs` allowlist did not
  embed/serve it (app page would 404). Added ASSETS entry +
  test assertions (CROSSFADE_MS = 280, renderer imports it).

## UI dialogs diff (clean merge, verified)
`src/ui/dialogs.rs`: label "Live 3D · GLB animation preview",
"Three.js · WebGPU first, labelled WebGL/2D fallback" text, and
44px "Open 3D avatar (Three.js)" button key `avatar-threejs-open`
passing current character (`avatar3d::NAMES[shape].to_lowercase()`)
+ `pose.name()` to `avatar_web::open`, error -> `settings_error`.
`src/lib.rs`: `mod avatar_web;`. NAMES/pose.name verified present.

## Node tests
node v22.22.1: `node --check avatar-threejs.js` OK;
`node --test avatar-style.test.mjs avatar-animations.test.mjs
avatar-materials.test.mjs frame-budget.test.mjs` = 20/20 pass.

## Headed Wayland renderer proof (honest)
Brave headed on Wayland (`--ozone-platform=wayland`,
WAYLAND_DISPLAY=wayland-0, own profile, CDP screenshot; flags
--enable-unsafe-webgpu --use-angle=vulkan Vulkan features; log warned
ozone-wayland not compatible with Vulkan). Static server on
127.0.0.1:18765 serving this worktree; page
`assets/avatar-web/index.html?character=bean|cloud&pose=idle`,
pose buttons clicked idle/talking/happy/thinking.
Result: Bean x4 and Cloud x4 all `path=three-webgpu`,
`backend=webgpu`, badge "● WebGPU", clips
[idle,talking,happy,thinking], morphMeshes=5, status
"crossfade 280ms; frame cap per A1 budget". Screenshots visually
verified: kidney sage Bean, lobed pearl Cloud, eyes/cheeks/shadow
rendered (not blank, not WebGL/2D fallback). PNGs + cloud-proof.json
in this directory. Note: first Bean run's CDP port was taken over by
another agent's page before Cloud; Cloud rerun on fresh port/profile.

## Not done / guard
No cargo: guard failed (load ~16, MemAvail ~4.3GiB at 18:20) though
root 25G free (>15G); no slot claimed. Rust compile of avatar_web +
dialogs therefore UNVERIFIED this run — owed under guard+slot.
No push/deploy/paid. Credit 0, release HOLD.
