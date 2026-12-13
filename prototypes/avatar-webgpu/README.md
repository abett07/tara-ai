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
