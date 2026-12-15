# AVATAR HANDOFF — T.A.R.A. V1 bust + circular companion widget

Frozen 2026-12-14 18:20 CST by Abett's order. Staging branch `feat/avatar-handoff`,
based on `feat/avatar-threejs-webgpu-integrate` (3001521). NOT merged to main,
NOT pushed. Single-engineer integration pass starts from here.
All avatar deliverables live under `avatar-handoff/` in this repo; this file and
`THIRD_PARTY_LICENSES.md` are at repo root. No rejected/potato material and no
screenshot dumps are in this branch.

## What is proven (measured, pre-freeze)

- Three.js r187 WebGPURenderer on RTX 4050 (vendor=nvidia, arch=lovelace),
  60.4 FPS headed Brave; WebGL2 fallback proven on AMD iGPU.
- Real ICT-FaceKit topology (no math/potato mesh): LOD0 28,911 verts / 52,220
  tris, LOD1 21,442 / 16,000, LOD2 12,618 / 6,000; sparse ARKit-52 morphs,
  jawOpen+mouthSmile+eyeBlink deform correctly, lips/eyelids not welded at LOD2.
- Circular widget 140px desktop / 80px mobile at 60 FPS (RTX, LOD2, 1 draw call
  in Agent 5 harness); Tier 0 backdrop-blur-off fix took Low tier 24 -> 60 FPS.
- Native Rust+wgpu spike runs on RTX 4050 Vulkan, 256x256 targets, 51 FPS
  measured (vsync + CPU deform), 4 draw calls.

## Exact paths

Contract / reference / license:
- `avatar-handoff/CONTRACT.md` — 5 hard rules, 48B buffer contract, tier spec,
  ICT approval conditions, UX pivot, audit verdicts. Read first.
- `avatar-handoff/REFERENCE.md` — character/UI/tier target spec from concept sheets.
- `THIRD_PARTY_LICENSES.md` (repo root) — verbatim ICT-FaceKit MIT notice.
  ICT data is text-only OBJ + LICENSE; zero ICT code was executed.

Agent 1 — renderer (`avatar-handoff/agent1-renderer/`):
- `buffer-contract.js` — shared 48B interleaved vertex / u32 index / sparse morph schema.
- `wgsl-morph.js` — WGSL compute morph, flat `array<f32>` packing (never `array<vec3<f32>>`).
- `gpu-tier.js` — GPU tier detection + QualityConfig (Low/Mid/High).
- `drs.js` — dynamic resolution governor (3D canvas only, UI stays native).
- `proof3.html`, `REPORT.md` — integration proof page + measured logs.

Agent 2 — ICT buffers (`avatar-handoff/agent2-ict/`):
- `ict_to_contract.py` — own OBJ parser + seam-safe QEM decimation + sparse
  morph export. NOTE: this copy already contains the compaction + Maya
  identity code, but the packaged .bin buffers predate that rerun (see Broken).
- `fetch_ict_text_only.py`, `verify_buffers.py`, `REPORT.md`.
- `buffers/manifest.json` — measured LOD stats, units (cm -> 0.338131 m),
  WGSL packing rules, ARKit-52 mapping detail.
- `buffers/ict-to-arkit52.json` — ICT -> ARKit-52 mapping (tongueOut = zero-count slot).
- `buffers/lod{0,1,2}.vertices.bin` (48B stride), `.indices.bin` (u32),
  `.morphIndex.bin` (u32), `.morphDelta.bin` (f32x3, flat-array read),
  `.morphRanges.json` (52 x {offset,count}).
- `buffers/THIRD_PARTY_LICENSES.md` — same MIT notice, travels with buffers.

Agent 3 — assets/materials (`avatar-handoff/agent3-assets/`):
- `skin-lut.mjs` + `skin-lut.bin` (256x256) + `skin-lut.json` — pre-integrated skin LUT.
- `avatar-materials.js` (+ `avatar-materials.test.mjs`) — original GLSL-era materials.
- `agent3-assets.js` — dual-layer eyes, hair cards, collar/hoops geometry builders.
- `agent3-tsl.js` — TSL NodeMaterial port (skin LUT+SH, eye, Kajiya-Kay hair).
- `agent3-fix-geometry.js`, `agent3-fix-lab.html` — merged-hair / fitted-collar fix lab.
- `REPORT.md`.

Agent 4 — animation (`avatar-handoff/agent4-animation/`):
- `sparse-morphs.js` + `sparse-morphs.test.mjs` — active-list builder
  (weight > 0.005, caps Low 8 / Mid 16 / High 32) + CPU evaluator for fallback.
- `slider-proof.html` — Smile/Talk/Blink slider harness.
- `REPORT.md` — idle/talking/happy/thinking specs, viseme chart, smile ramp,
  micro-life (blink/saccade/breathing), widget amplitude tuning.

Agent 5 — UI (`avatar-handoff/agent5-ui/`):
- `studio/index.html` — Studio UI (secondary modal): preset cards, expression
  grid, tier switch, sliders, Tier 0 blur-off (`body.tier-low`).
- `widget.html` — compact circular companion widget (140px desktop / 80px mobile).
- `REPORT.md` — measured tier/DRS/widget numbers.
- Both pages fetch `./ict/...` and `./vendor/three.module.js` relative to
  themselves; supply via the copy steps below (not duplicated in git).

Integrated page (`avatar-handoff/integrated/`):
- `index.html` — widget-primary chat layout + Studio modal, ICT bust + Agent 3
  TSL assembly (9 meshes studio / 8 widget, budget <15 draw calls), Agent 4
  morphs, Tier 0 blur-off, DRS canvas-only. Fetches `./ict/...`, imports
  `./vendor/three/build/{three.module,three.webgpu,three.tsl}.js`.
- `agent3/` (copies used by the page; `agent3-tsl.js` here has the widget
  `microPore:false` divergence), `agent4/sparse-morphs.js`.
- `README.md` — modes/URL params; `INTEGRATED-REPORT.md` — interim gate state.

Native spike (`avatar-handoff/native-widget/`):
- `Cargo.toml` (wgpu 30.0.2, winit 0.30.13, pollster 0.4), `src/main.rs`,
  `REPORT.md`, `assets/skin-lut.bin`, `assets/lod{1,2}.morphRanges.json`,
  `assets/THIRD_PARTY_LICENSES.md`. LOD .bin files are NOT duplicated here;
  point the binary at `../agent2-ict/buffers` (see run command) after copying
  `skin-lut.bin` next to them, or copy buffers into `assets/`.

## Build / run — WebGPU/WebGL2 app

Vendor Three.js r187 is not in git. On the laptop it exists at
`/home/gypsy/agent3-fix/vendor/three/build/` (three.core.js, three.module.js,
three.tsl.js, three.webgpu.js). From repo root:

```bash
cd avatar-handoff/integrated
mkdir -p vendor/three/build ict
cp /home/gypsy/agent3-fix/vendor/three/build/three.*.js vendor/three/build/
cp ../agent2-ict/buffers/lod* ../agent2-ict/buffers/manifest.json ict/
cp ../../THIRD_PARTY_LICENSES.md ict/
python3 -m http.server 8000
```

Then launch Brave/Chromium. On Linux + NVIDIA WebGPU, Wayland ozone gives a
black window (Vulkan incompatible); `--ozone-platform=x11` (Xwayland) is required:

```bash
brave-browser --ozone-platform=x11 \
  "http://localhost:8000/index.html?mode=widget&state=talking"
# studio close-up:
brave-browser --ozone-platform=x11 \
  "http://localhost:8000/index.html?mode=studio&tier=high&smile=0.7&talk=0.85&blink=0.65"
# mobile pill:  ?mode=widget-mobile
# force WebGL2 fallback:  &renderer=webgl
```

Agent 5 pages run the same way from `avatar-handoff/agent5-ui/` after
`cp -r ../agent2-ict/buffers studio/ict` (and `widget.html` needs `./ict/`
+ `./vendor/three.module.js` beside it); serve with `python3 -m http.server`.

Tests (no browser needed):

```bash
node avatar-handoff/agent4-animation/sparse-morphs.test.mjs
node avatar-handoff/agent3-assets/avatar-materials.test.mjs
```

Regenerating buffers (only if you finish the pruning/Maya rerun): needs the
ICT text-only OBJ source (not in git, ~41MB) fetched by
`avatar-handoff/agent2-ict/fetch_ict_text_only.py`, then
`python3 avatar-handoff/agent2-ict/ict_to_contract.py` per its CLI in `REPORT.md`.

## Build / run — native Rust + wgpu spike

```bash
cd avatar-handoff/native-widget
cp assets/skin-lut.bin ../agent2-ict/buffers/
cargo run --release -- ../agent2-ict/buffers
```

Standalone winit window: LOD1 -> 140px desktop widget target, LOD2 -> 80px
mobile pill, 256x256 offscreen, circular mask + state glow ring, live
jawOpen/mouthSmile/eyeBlink + head tilt, skin LUT + purple rim. It is NOT yet
embedded in the Rune chat sidebar/header.

## Unfinished / broken — blunt list

1. **LOD1/LOD2 vertex pruning NOT done.** Packaged buffers are the pre-fix set:
   LOD1 21,442 verts / 16,000 tris, LOD2 12,618 verts / 6,000 tris
   (ratio > 2.0 verts/tri, LOD2 total 2.18MB, not the ~3,500-4,000 vert / <1MB
   target). `ict_to_contract.py` in this branch already contains compaction
   code and a partial LOD0 rewrite existed in the workspace, but no consistent
   pruned buffer set + manifest was delivered before freeze, so the consistent
   older set is packaged. Rerun + re-verify manifest before trusting new buffers.
2. **Female Maya identity NOT baked.** Packaged bust is the neutral ICT base
   (reads masculine/androgynous, bald). Identity-PCA bake code
   (`maya_identity()` in `ict_to_contract.py`) exists but was never run to a
   delivered `maya-lod*` buffer set; identity OBJs are not in git.
3. **Agent 3 TSL port is partial/unverified as final.** `agent3-tsl.js` exists
   and the integrated page imports it, but the 3-item HOLD (TSL on
   WebGPURenderer, hair merged to 1 draw call with total bust <15, anatomical
   collar replacing the lathe lampshade) was still in flight at freeze; no
   final dual-GPU integrated proof was captured. Collar/hair polish (stiff
   fringe, drape, scalp fit on the real head) is not signed off.
4. **High-tier Studio blur perf NOT fixed.** Studio High measured ~39-42 FPS
   headless (glass backdrop-filter bound, not mesh bound). The planned fix
   (canvas `contain: strict; will-change: transform`, crisp translucent
   surfaces instead of live blur around canvas) is not in the packaged pages.
   Tier 0 blur-off IS done and measured (24 -> 60 FPS); High is not.
5. **No final integrated Maya proof.** Desktop 140 + mobile 80 + studio
   front/3-4/wireframe with Smile/Talk/Blink on RTX 4050 + AMD iGPU with the
   assembled Maya bust was never captured; do not claim merge-readiness.
   iGPU naming is inconsistent across logs (lspci/RADV report 660M vs 680M);
   record the exact adapter string in any new proof.
6. **Native widget is a spike.** Bald head, no eyes/hair/collar (Agent 3 assets
   are TSL/JS only, no native port), CPU morph deform, not embedded in Rune
   sidebar/header, 51 FPS measured not 60.
7. **Vendor Three.js not in git** (see run steps); integrated/agent5 pages
   404 without the copy steps. Buffers are single-copy in
   `agent2-ict/buffers/`; pages expect local `./ict/` copies.
8. Presets Kabir/Lin/Marcus are accent/name only — same ICT bust, no identity
   or outfit variation. Full body/hands (MakeHuman/MPFB2) is V2, not started.
