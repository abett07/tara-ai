# T.A.R.A. Avatar — Integrated V1 Bust Proof

Integrated page for the V1 bust proof gate (CONTRACT.md 17:55) + UX pivot
(17:57): **primary = compact circular companion widget in chat UI**,
**studio = secondary modal** for customize/presets/quality/wireframe proof.

- Agent 5 dark-glass UI shell (sidebar, preset cards, perf panel, sliders,
  tier switch, Front/3/4/Wireframe) → `mode=studio`
- Agent 2 ICT-FaceKit contract buffers (48B stride, u32 index, sparse morphs,
  52-entry ARKit range table, tongueOut zero-count) → `ict/`
- Agent 3 TSL assembly on ICT bust (skin LUT+SH, dual-layer eyes, merged
  hair cards 1 draw call, draped collar, HDR piping, hoops) → `agent3/`
- Agent 4 sparse-morph evaluator (`buildActiveList` + `evaluateSparseCPU`,
  caps Low 8 / Mid 16 / High 32) → `agent4/sparse-morphs.js`

Draw calls: 9 meshes studio (head, iris, cornea, hair-merged, collar,
piping, hoops, zipper, accent ring), 8 in widget (CSS glow ring instead).
Budget <15. No fake numbers: FPS/draws/tris/heap are measured live;
`window.__result` is set only after 30 warmup + 120 sampled frames and is
reset (null) on any tier/view/wire/state/slider/resize change.

## Vendor three (SUPPLY ON LAPTOP — not in this folder)

The page is self-contained **except** the vendored Three.js build. The
importmap in `index.html` points at:

```
./vendor/three/build/three.module.js
./vendor/three/build/three.webgpu.js
./vendor/three/build/three.tsl.js
./vendor/three/examples/jsm/        (three/addons/, currently unused)
```

Copy the same three build files the Agent 3 fix-lab used on the laptop into
`integrated/vendor/three/build/` before serving. Notes:

- `THREE` namespace is imported from `three/webgpu` (not `three`) because
  the NodeMaterial classes (`MeshPhysicalNodeMaterial` etc.) live in the
  WebGPU build; `three` (three.module.js) is only dynamically imported for
  the plain-material WebGL2 fallback if `WebGPURenderer.init()` itself fails.
- If the supplied three version is a split-core build (r16x+), its
  `three.webgpu.js`/`three.module.js` relatively import `./three.core.js` —
  copy `three.core.js` alongside them too, or module loading will 404.

Serve over HTTP (fetch of `.bin` buffers does not work from `file://`), e.g.
`python3 -m http.server 8000` inside `integrated/`, then open
`http://localhost:8000/index.html?...`.

## Modes

| mode | layout | default tier/LOD | canvas |
|---|---|---|---|
| `studio` (default) | Agent 5 full UI as modal over dim backdrop | High / LOD0 | stage, DRS = tier scale |
| `widget` | desktop chat, right companion rail top | Low / LOD2 | 140px circle, backing 256–384 |
| `widget-mobile` | mobile chat, 80px header pill | Low / LOD2 | 80px circle, backing 160–256 |

Widget: name MAYA + status pill (Connected/Talking/Thinking), state-colored
glow ring (green/magenta/amber), tight head+bun+collar framing in circular
mask, strong rim light, skin LUT on, SSSS/micro-pore skipped
(`microPore:false` added to the copied `agent3/agent3-tsl.js` skin factory —
only divergence from Agent 3's file), morph weights boosted ×1.25 (clamped
≤1, reported as `effectiveWeights`) so blink/smile/jaw read at 96–160px,
subtle head nod/sway + auto-blink unless `idle=0` or an explicit `blink`
param is given. Widget tier Mid → LOD1, High → LOD0 if requested.
Native Rust+Rune+wgpu in-app sidebar/header rendering (256×256 offscreen)
remains the prioritized daily-chat path; this page is the browser proof.

## URL params (preserved across all modes)

```
?mode=studio|widget|widget-mobile
&tier=low|mid|high          low=LOD2+DRS0.65, mid=LOD1+DRS0.85, high=LOD0+DRS1.0
&lod=0|1|2                   LOD override (tier still drives DRS/cap/Tier0 CSS)
&view=front|34|three-quarter|wire|wireframe   (&wire=1 also works)
&smile=&talk=&blink=         0..1, or 0..100 if >1 (percent)
&state=connected|talking|thinking   status + glow + default expression
&preset=maya|kabir|lin|marcus       accent/name only (same ICT bust)
&renderer=webgl              force WebGL2 backend (TSL -> GLSL)
&idle=0                      disable widget nod/auto-blink (deterministic proof)
```

Tier 0 (low): CSS `backdrop-filter` OFF everywhere, cards
`rgba(16,18,26,0.92)` + 1px border. DRS scales the 3D canvas backing store
only; DOM/UI stays native resolution. In widget modes the backing store is
additionally clamped to the 256–384px (desktop) / 160–256px (mobile) range,
so `drsScale` in the result is the tier scale while `canvas`/`css` report
the actual pixels.

Expression mapping: Smile → `mouthSmileLeft/Right` (ARKit 43/44),
Talk → `jawOpen` (24), Blink → `eyeBlinkLeft/Right` (8/9), resolved by name
through Agent 4's `ARKIT52` table (Agent 5's old hard-coded 44/45 was off
by one). Normal/tangent morph deltas are not in the v1 contract; normals are
recomputed on morph change.

## Proof / capture contract

- Console lines are prefixed `INTEGRATED `, final line
  `INTEGRATED_RESULT {json}`.
- `window.__result` = `{mode,state,tier,view,wire,preset,adapter,backend,
  tsl,threeRevision,fps,frameMsAvg,frameMsP95,drawCalls,tris,drsScale,lod,
  lodOverride,heap,canvas,css,verts,morphActive,morphCap,weights,
  effectiveWeights,hairCards,meshes,sampleFrames,warmupFrames}`.
  `heap` is MB or `null` when `performance.memory` is unavailable.
  `document.body.dataset.ready='1'` and `dataset.result` mirror it.
- Backend proof: `backend='webgpu'` (TSL→WGSL) or `'webgl2'`
  (WebGPURenderer WebGL2 backend, TSL→GLSL) or `'webgl2-plain'`
  (plain-material fallback, TSL off — logged, never silent).
- Suggested proof shots: widget 140px + widget-mobile 80px in chat layout;
  studio Front + 3/4 + Wireframe with
  `smile=0.7&talk=0.85&blink=0.9` on LOD0/1/2 (tier high/mid/low), on
  RTX 4050 (High) and Radeon 680M (Low/Mid). Use `idle=0` for widget shots
  that must be frame-deterministic.

## Files

```
index.html                  integrated page (all modes)
ict/lod{0,1,2}.*.bin        Agent 2 buffers (vertices/indices/morphIndex/morphDelta)
ict/lod{0,1,2}.morphRanges.json, ict/manifest.json
ict/THIRD_PARTY_LICENSES.md ICT-FaceKit MIT notice (must ship with data)
agent3/agent3-tsl.js        TSL materials (+ microPore option, see above)
agent3/agent3-fix-geometry.js  merged hair / draped collar / piping / eyes / hoops
agent3/agent3-assets.js     strand alpha texture (+ legacy GLSL assets, unused)
agent3/avatar-materials.js  SH coefficients / palettes (imported by agent3-*.js)
agent3/skin-lut.png         pre-integrated skin LUT (1 fetch)
agent4/sparse-morphs.js     sparse morph contract evaluator
vendor/three/build/         EMPTY — supply three build files on laptop (above)
```
