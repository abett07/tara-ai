# Avatar Three.js GLB (Lane D, 2026-12-13)

Owner decision 16:52 CST: vendor Three.js, load avatar GLB. Continues Lane C
prototype (93e30f9) on feat/muse2-avatar-webgpu. Prototype files only; no
shared src/view.rs/dialogs.rs wiring. Native CPU GLB renderer remains the
shipping path; Avatar stays Partial, counts unchanged, release HOLD.

## Vendor manifest

- Package: three@0.187.0 (MIT), official npm registry tarball
  https://registry.npmjs.org/three/-/three-0.187.0.tgz
- Registry integrity sha512-Qiu7R+Cmh8CstZsY1uJOSWnVlfo7ZtNLV7mF8Jltk3LB3AtDu9cRZlcnRKkAk8Y4z6KKw35z7Y7Urd7jWY8etA==
  verified against downloaded tarball (4,795,351 B) before extraction.
  No install scripts run; files extracted only. No CDN at runtime.
- Vendored under prototypes/avatar-webgpu/vendor/three/ (4,721,767 B total):
  LICENSE, build/three.core.js, build/three.module.js, build/three.tsl.js,
  build/three.webgpu.js, examples/jsm/loaders/GLTFLoader.js,
  examples/jsm/utils/BufferGeometryUtils.js,
  examples/jsm/utils/SkeletonUtils.js. Per-file sha256 in evidence
  muse2-avatar-threejs-glb/vendor-manifest.md.

## GLB loading

avatar-threejs.js: WebGPURenderer first, labelled WebGLRenderer fallback,
2D canvas last resort. GLTFLoader loads selected bundled GLB (alternate-companion renderer;
default assets/avatars/cloud.glb only when this blob page is opened
directly without a character — the app default is Maya char_maya_01,
routed to the human page; nine characters bean/cloud/cube/droplet/frog/
heart/pebble/star/triangle, ?character= or ?glb= override). All nine GLBs
carry idle/talking/happy/thinking clips and 3-target morphs on eye/cheek
meshes (structural parse in evidence). Pose buttons crossfade clip actions.
Frames gated by exact A1 budget: 83ms focused, 250ms unfocused, static
reduced-motion, paused hidden.

## Proven vs unverified

Proven: vendor integrity/hashes, import-map resolution, node syntax/tests,
GLB structure, headless smoke result recorded in evidence checks.log.
Unverified: GPU frame time/battery, reference-video match, physical-device
behaviour. No performance claim. Next: coordinator integrate, device
measure, Dot QA.

## Integrated into the app (2026-12-14, owner go-ahead)

Branch `feat/avatar-threejs-webgpu-integrate` from `integration/deadline-1100`
(ddfdc2a). The avatar studio card (`src/ui/dialogs.rs`, key
`avatar-threejs-open`) now has an "Open 3D avatar (Three.js)" button labelled
"Three.js · WebGPU first, labelled WebGL/2D fallback". It opens the bundled
page `assets/avatar-web/index.html` for the studio's current character and
pose. The native app has no webview, so `src/avatar_web.rs` embeds the page,
`avatar-threejs.js`/`avatar-materials.js`/`frame-budget.js`, the vendored
three@0.187.0 build, and all nine GLBs into the binary and serves them from
an exact allowlist on a loopback-only ephemeral port (no CDN, no filesystem
fetch). The same page also runs from a static repo-root server.

Renderer labelling is derived from the real backend
(`renderer.backend.isWebGPUBackend`): `three-webgpu` only when the WebGPU
backend is active, otherwise `three-webgl-fallback`, then `fallback-2d`.
`?renderer=webgl` forces the labelled WebGL path. Poses
idle/talking/happy/thinking crossfade the GLB clips; character tabs switch
Cloud/Bean/Frog/Star without reload.

Premium look (`prototypes/avatar-webgpu/avatar-materials.js`, pinned by
`avatar-materials.test.mjs` + `avatar-wiring.test.mjs`): the single
`applyAvatarMaterialsAndLighting` call in `avatar-threejs.js` owns ACES
tone mapping, PMREM room environment, warm key + cool fill + rim + bounce
+ hemisphere 0.55, PCFSoft shadows + contact shadow, and physical
materials — Cloud pearl `#F4F7FB` (not GLB pink), Bean sage `#7FB069`
(not GLB orange), body roughness 0.42/clearcoat 0.55, eye roughness
0.12/clearcoat 1, emissive glint, gradient blush (planar UVs derived from
the cheek bounding box; GLBs carry no UVs). The earlier duplicate
`avatar-style.js` spec and the in-file hemi/key/fill/rim rig were removed
so there is exactly one lighting/material source of truth.

Screenshot proof: `evidence/avatar-threejs-integrate/` (BEFORE Bean/Cloud,
AFTER Bean+Cloud × 4 poses). Headless Chromium on this host does not
composite the WebGPU surface into captures (canvas reads back black even
though the WebGPU backend runs and frames submit), so visible AFTER shots
use the labelled WebGL fallback; WebGPU-default captures record
path/backend/clips in `window.__shotInfo`. Headed visual confirmation on
the owner's display is still pending. Native CPU GLB renderer remains the
in-app preview/fallback. No paid generation, push, or deploy.
