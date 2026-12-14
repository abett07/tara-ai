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

Owner authorized vendoring Three.js and loading avatar GLB. avatar-threejs.js loads a bundled GLB (default cloud; character query bean/cloud/cube/droplet/frog/heart/pebble/star/triangle, or glb query override) via vendored three@0.187.0 GLTFLoader, WebGPURenderer first, labelled WebGL fallback, 2D last resort, A1 frame-budget caps. Serve from repo root so ../../assets/avatars/ resolves. See docs/Avatar Three.js GLB.md for vendor manifest/hashes. GPU render/perf unverified until device measurement; native CPU GLB renderer remains shipping path.

## Agent4: eased animation clips (2026-12-14)

`avatar-animations.js` is the shared web contract (clip names
idle/talking/happy/thinking, morphs blink/mouthOpen/smile, durations
3.6s/0.9s/1.2s/2.8s, 280ms crossfade, reduced-motion frozen times),
mirrored in `scripts/build-avatar-pack.py` and `src/avatar3d.rs`. Clips are
eased analytic curves (idle bob/sway/blink, talking syllable mouth pulses,
happy hop/squash/smile, thinking tilt/gaze) sampled densely into LINEAR
glTF keys over weights + root rotation/translation/scale + eye-gaze
translation, replacing the old 5-key clustered linear clips.
avatar-threejs.js crossfades pose switches over 280ms and, under
prefers-reduced-motion, holds the pose's frozen frame (setPose swaps
stills instantly). QA stills: `index.html?pose=happy&still=0.3` or
`?pose=thinking&reduced=1`.

```sh
node --test avatar-animations.test.mjs
```

## Integrated (2026-12-14)

`avatar-threejs.js` + `avatar-style.js` (premium spec) are now embedded in
the app via `src/avatar_web.rs` and opened from the avatar studio card;
the app page is `assets/avatar-web/index.html`. See
`docs/Avatar Three.js GLB.md`. Checks: `node --check avatar-threejs.js`,
`node --test avatar-style.test.mjs avatar-animations.test.mjs frame-budget.test.mjs`.
