# Avatar WebGPU Prototype (Muse2 Lane C, 2026-12-13)

Dependency-free WebGPU seam for the A1 real-time 3D avatar. Three.js is not
vendored in this repo and was not fetched (owner/coordinator decision — see
`docs/Avatar WebGPU Feasibility.md`). The native CPU GLB renderer
(`src/avatar3d.rs`) remains the shipping path and fallback.

Files:

- `frame-budget.js` — exact port of `src/avatar_frame_budget.rs` policy
  (83ms focused / 250ms unfocused / static reduced-motion / paused hidden).
- `avatar-webgpu.js` — feature-detect, WGSL shaded stand-in mesh, four
  native poses (idle/talking/happy/thinking), frame-budget-gated render
  loop, 2D canvas fallback when WebGPU is unavailable or device is lost.
- `index.html` — standalone harness (256px surface, 44px pose buttons).
- `frame-budget.test.mjs` — node tests mirroring the Rust policy tests.

Run checks (no build, no dependencies):

```sh
node --check avatar-webgpu.js
node --check frame-budget.js
node --test frame-budget.test.mjs
```

Serve the directory with any static file server and open `index.html` in a
WebGPU-capable browser to see the GPU path; other browsers show the 2D
fallback and say so. No performance claim is made by this prototype.

## Lane D: Three.js + GLB (2026-12-13)

Owner authorized vendoring Three.js and loading avatar GLB. avatar-threejs.js loads a bundled GLB (alternate-companion renderer; default cloud only when this blob page is opened directly without a character — the app default is Maya char_maya_01, routed to the human page; character query bean/cloud/cube/droplet/frog/heart/pebble/star/triangle, or glb query override) via vendored three@0.187.0 GLTFLoader, WebGPURenderer first, labelled WebGL fallback, 2D last resort, A1 frame-budget caps. Serve from repo root so ../../assets/avatars/ resolves. See docs/Avatar Three.js GLB.md for vendor manifest/hashes. GPU render/perf unverified until device measurement; native CPU GLB renderer remains shipping path.

## Integrated (2026-12-14)

`avatar-threejs.js` + `avatar-materials.js` (premium materials/lighting,
wired via `applyAvatarMaterialsAndLighting`) are now embedded in the app
via `src/avatar_web.rs` and opened from the avatar studio card; the app
page is `assets/avatar-web/index.html`. See `docs/Avatar Three.js GLB.md`.
Checks: `node --check avatar-threejs.js`,
`node --test avatar-materials.test.mjs avatar-wiring.test.mjs frame-budget.test.mjs`.

## GPU tier classifier (2026-12-14)

`gpu-tier.js` classifies the WebGPU adapter into Tier 0 Low / 1 Medium /
2 High from vendor + architecture + limits, not the adapter name alone:
the headed RTX 4050 proof reported `vendor=nvidia
architecture=lovelace` with blank device/description, which a name-only
classifier capped at Medium. Discrete-only archs at/above the RTX 4050
floor (lovelace, blackwell, rdna-4) earn High with strong limits;
archs spanning iGPU and discrete parts (rdna-2/3, Intel xe, Apple) and
unknown identities cap at Medium. The name table obeys the same floor:
sub-floor discrete names (RTX 3050, RX 6400 class) are Medium even with
strong limits, and a bare family name with no model number falls
through to vendor/architecture. Present-but-below-WebGPU-guaranteed
limits demote; absent limits and ordinary browser caps do not.
`avatar-threejs.js` reports the tier
in its status line and returns `gpuTier`/`qualityConfig`; render-scale
DRS wiring is not yet driven by it. Checks: `node --check gpu-tier.js`,
`node --test gpu-tier.test.mjs`.
