# SWARM2-1800 Task5 — Avatar fixer: materials/UI wiring

Base: `3001521` (feat/avatar-threejs-webgpu-integrate). Own worktree
`/run/media/gypsy/frr/tara-build/avatar-fixer-1800-task5`, branch
`feat/avatar-fixer-1800-task5`. No merge to main, no push/deploy.

## What landed

1. Materials lane cherry-picked clean: `3abd3b4` -> `851d650`
   (avatar-materials.js, its test, MATERIALS.md, proof page/screenshot).
   Its divergent base `840221c` was not merged.
2. Wiring (`prototypes/avatar-webgpu/avatar-threejs.js`): single
   `applyAvatarMaterialsAndLighting(THREE, {renderer, scene, model,
   character: charName})` after `scene.add(model)`; `avatarLook.dispose()`
   in `stop()`; status line reports material count + PMREM env ok/unavailable.
   Deleted the old in-file rig: HemisphereLight + key/fill/rim
   DirectionalLights (fill/rim also deleted — the materials rig adds its
   own hemi/key/fill/rim/bounce, keeping the old ones would double-light),
   duplicate `premiumMaterial`/`radialTexture`, duplicate ground
   shadow-catcher/blob (materials contact shadow owns both), and the
   duplicate renderer ACES/sRGB/PCFSoft config. Cheek planar-UV derivation
   kept so gradient blush uses the materials alphaMap instead of the
   flat-translucent no-UV fallback.
3. Superseded duplicate spec removed: `avatar-style.js` +
   `avatar-style.test.mjs` deleted; `src/avatar_web.rs` allowlist now
   embeds/serves `avatar-materials.js` instead (without this the served
   page would 404 the import by construction). Rust tests updated to pin
   the wiring and to assert the removed style path is not allowlisted.
4. Premium UI (`src/ui/dialogs.rs` avatar_studio): avatar5 lane's
   uncommitted gradient/glow diff applied verbatim (gradient studio card +
   live viewport, accent-glow selected shape/viewport, pose pills 38->44
   with selected fill/border), plus remaining sub-44 targets raised:
   tabs 38->44, Reset 38->44, variation 42->44, upload 42->44, motion
   button unset->44, wide color swatch 42->44. Done/Cancel/Open-3D were
   already 44. Web page `assets/avatar-web/index.html` already had
   gradient/glow/44px buttons, unchanged.
5. New `avatar-wiring.test.mjs` (5 source pins) + docs/README updated.

## Tests (node only, per guard)

Guard at claim: MemAvailable ~3.1GB (<6GB), root 13G free (<15G heavy
gate), load ~13 — cargo NOT run (no slot+guard), no headed screenshot.

- `node --check avatar-threejs.js` ok; `node --check avatar-materials.js` ok
- `node --test avatar-materials.test.mjs avatar-wiring.test.mjs
  frame-budget.test.mjs` — 19/19 pass (7 materials + 5 wiring + 7 frame)
- `rustfmt --edition 2024 --check src/avatar_web.rs` clean; dialogs.rs
  has pre-existing fmt drift from 3001521 hunks, only new lines formatted.
- grep: no HemisphereLight/DirectionalLight/avatar-style left in
  avatar-threejs.js; remaining avatar-style mentions are negative test
  pins + removal note in docs.

## Residuals / owed

- Cargo compile + avatar_web Rust tests not run (guard). Integrator slot
  must run them before merge; dialogs.rs gradient/glow/44 changes are
  source-pinned only, not compile- or screenshot-proven here.
- Headed visual proof owed: studio gradient/glow + Three.js page with
  materials rig (PMREM on WebGPU backend unverified; env failure is
  guarded and labelled `env=unavailable` in status, lights still carry).
- Narrow (<500px) color swatches stay 29px: 8x44px + gaps overflows the
  card at narrow widths; needs a wrap/two-row layout decision, not a
  blind bump. Wide swatches are 44px.
- Exposure now materials-spec 1.0 (was avatar-style 1.06); palette
  anchors unchanged (Cloud #F4F7FB, Bean #7FB069).
- Credit 0, release HOLD unchanged.
