# Avatar WebGPU Feasibility (Muse2 Lane C, 2026-12-13)

Task: FRONTEND AVATAR — real-time 3D avatar, Three.js WebGPU, native
fallback, performance verify, reference match. Owner asked for parallel
agents 2026-12-13 16:47 CST; this lane is feasibility + smallest disjoint
prototype only. Base `e94ae5a` (integration/build-first), branch
`feat/muse2-avatar-webgpu`, NEW files only, no shared wiring touched.
Status: **Partial**. Release HOLD, counts unchanged.

## What exists today (dedup)

- Native CPU GLB renderer `src/avatar3d.rs`: nine bundled characters
  (`assets/avatars/*.glb`, 164,540–184,940 B each, ~1.52 MB total),
  compiled-in via `include_bytes!`, morph clips, poses
  idle/talking/happy/thinking, V1 presets Cloud/Bean/Frog/Star, 2D
  fallback retained. This is the shipping path.
- A1 frame budget `src/avatar_frame_budget.rs`: 83ms focused (~12 fps cap,
  explicitly not 60), 250ms unfocused, static on reduced motion, paused
  hidden/minimized, interval doubles above 256px surface. Live window
  focus is fed by `poll_avatar`; Rune exposes no reduced-motion getter or
  hidden/minimized visibility to the app yet.
- Surfaces: 128px live, 224px studio preview.
- No WebGPU/Three.js claim existed in STATE before this lane. Three.js is
  **not vendored** in the repo (no JS/HTML app code, no three dependency in
  `tools/browser/package.json` or research probes).

## Decision needed: Three.js vendoring

Not fetched in this lane (no downloads/installs without owner approval).
Options for coordinator/owner:

1. **Vendor Three.js** (pinned version + license file, ~1.2 MB minified
   module + WebGPU renderer examples addons): fastest path to GLB loading,
   morph targets, animation mixer, and reference-match iteration. Cost:
   supply-chain review, bundle size, update cadence.
2. **Plain WebGPU/WGSL** (this prototype): zero dependencies, full control
   of frame budget and fallback, but GLB parsing/morph/clip playback must
   be written and maintained in-house (the native parser in
   `avatar3d.rs` is a bounded reference, not a general loader).
3. **wgpu in Rust** inside the native shell: keeps one language and the
   existing GLB pack, but depends on Rune shell GPU surface exposure,
   which is unverified — larger unknown than the browser path.

Recommendation: option 1 if reference-video match speed matters, option 2
if dependency surface matters. Either way the frame-budget policy and
native fallback below stay identical.

## Prototype delivered (`prototypes/avatar-webgpu/`)

- `frame-budget.js`: exact port of the Rust policy (same constants and
  decisions), with `frame-budget.test.mjs` mirroring the Rust tests.
- `avatar-webgpu.js`: `navigator.gpu` feature-detect with reasons, WGSL
  lambert+rim shaded stand-in mesh, four pose motion presets, render loop
  gated by `decide()`/`frameDue()` using live `document.hidden`,
  `document.hasFocus()`, and `prefers-reduced-motion` — facts the browser
  exposes today that the Rune shell does not yet. Device-lost is surfaced,
  never silently retried into a fake GPU claim.
- 2D canvas fallback with honest status text when WebGPU is unavailable;
  in the real app the fallback is the native CPU renderer, not this 2D
  stand-in.
- `index.html`: 256px harness, 44px pose buttons with `aria-pressed`.

## Performance budget (math only — nothing measured on GPU)

- Policy caps inherited unchanged: 83ms focused / 250ms unfocused /
  static / paused. A GPU path must not raise these caps without owner
  approval and measured evidence; smoother interpolation inside the cap
  is the only free win.
- Per-frame GPU work at 128–256px for one low-poly character is trivially
  small in theory (one draw call, ~1.5k triangles in the prototype
  stand-in; bundled GLBs are bounded packs), but **no frame time, battery,
  thermal, or device claim is made** — headless checks cannot measure GPU
  throughput. Verification requires a WebGPU-capable browser/device run
  with frame-time capture, then Dot/independent QA.
- Asset budget: reuse the existing GLB pack (~164–185 KB per character);
  load one selected character, not all nine. Three.js vendoring would add
  its bundle on top (see decision above).

## Reference-match gaps (all Partial)

- No reference video was available to this lane; match is unverified.
- Prototype mesh is a shaded sphere stand-in, not a bundled character:
  no GLB load, no morph targets, no clip playback, no picker integration,
  no per-agent selection persistence, no color variants.
- Pose motion is parametric bob/squash/tilt, not the native morph clips.
- Lighting is single directional + rim; no shadows, no environment,
  no tone mapping parity with reference.
- Accessibility: harness has labelled canvas + pressed-state buttons;
  native a11y tree / AT proof belongs to the integrated surface, pending.

## Exact next integration steps (coordinator)

1. Owner/coordinator picks vendoring option 1, 2, or 3 above.
2. Load the selected bundled GLB (one character) into the chosen renderer;
   reuse `Selection` IDs/colors and pose names from `avatar3d.rs` so
   saved selections carry over unchanged.
3. Wire morph/clip playback for idle/talking/happy/thinking; keep
   `decide()` gating and native CPU fallback on any GPU failure.
4. Measure frame time on target devices at 128px/224px under the caps;
   only then discuss raising caps.
5. Dot native/visual QA + reference-video comparison; retain Partial
   until independent verdict. Do not remove the native renderer.
