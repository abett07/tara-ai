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
2D canvas last resort. GLTFLoader loads selected bundled GLB (default
assets/avatars/cloud.glb; nine characters bean/cloud/cube/droplet/frog/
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
