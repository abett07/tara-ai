# Agent 4/5 — Avatar Animations / Sparse Blendshapes — REPORT
Date: 2026-12-14 · Lane: idle/talking/happy/thinking + sparse blendshape architecture
Status: **CONTRACT CONFIRMED · NO MERGE · real-data embedding BLOCKED pending Abett approval (see §7)**

## 0. Contract confirmation (CONTRACT.md, Abett lock 2026-12-14 17:29 CST)
I confirm all five hard rules for this lane, no variants:
1. **No Potato Head math mesh.** Real human topology + 52 ARKit blendshapes from
   ICT-FaceKit or MakeHuman/MPFB2 compact buffers only. FLAME skipped.
   ⚠️ License correction: CONTRACT.md says ICT-FaceKit is BSD-3-Clause. The repo's
   actual `LICENSE` file (read verbatim) is **MIT License, Copyright (c) 2020 USC
   Institute for Creative Technologies** — "Permission is hereby granted, free of
   charge, to any person obtaining a copy of this software and associated
   documentation files (the "Software"), to deal in the Software without
   restriction, including without limitation the rights to use, copy, modify,
   merge, publish, distribute, sublicense, and/or sell copies of the Software…"
   with the copyright + permission notice included in all copies. Source:
   https://github.com/ICT-VGL/ICT-FaceKit (commit da5f95a observed). MIT is
   commercial-safe; the notice must ship with any embedded data.
2. **Visual assets assigned to Agent 3** (dual-layer eyes, hair cards, outfit) —
   this lane ships no visual asset pass; bald/clay head = reject acknowledged.
3. **ONE shared buffer contract** — implemented exactly in `src/sparse-morphs.js`:
   `morphIndex` u32 + `morphDelta` f32x3 parallel arrays (same length),
   range table 52 × {offset u32, count u32}, `weights` f32[52],
   active list u32[32] (weight > 0.005) + activeCount, tier caps
   **Low 8 / Mid 16 / High 32**. Vertex stride-48B interleaving is Agent1/2's
   side of the same schema. Normal/tangent morph deltas NOT in v1 —
   recompute/approximate in shader, noted explicitly.
4. **Low-end performance:** Three.js WebGPURenderer → automatic WebGL2 fallback
   (Agent1 proof lane); **Rust + wgpu NATIVE desktop path stays in the plan**
   (not WASM, not dropped) — the same sparse buffers evaluate in native Rust
   (compute/vertex fetch or CPU SIMD loop). Tier 0/1 skin LUT + SH, DRS on
   canvas only — Agent1/3/5 lanes, not silently dropped here.
5. **Proof required:** live viewport front + 3/4 + wireframe, real console log
   (adapter, measured FPS, draw calls, triangles, heap), Low/Mid/High switch,
   live Smile/Talk/Blink sliders. **Not yet delivered for this lane** — blocked
   on real morph data (§7). No concept numbers reported as measured anywhere below.

### Self-reject disclosure
Before the contract lock I built a procedural test-character harness
(`src/agent4-harness.html`, sphere-based head + gaussian-invented morph deltas)
and captured states/FPS on the laptop. Under Rule 1 that is a Potato Head math
mesh with math-invented morphs = **direct reject**. Those captures are moved to
`rejected-precontract/` and must NOT be presented as proof or merged. The
animation *timing/weight authoring* in §3–§5 is data-independent (weights over
the 52-name vocabulary) and carries over unchanged onto real ICT/MakeHuman data.

## 1. Audit — current repo animation state (laptop worktree avatar-agent4-animations)
- Branch `feat/avatar-agent4-animations`, HEAD `2ca4909` (Muse2, 17:14 CST):
  eased analytic clips baked into 9 blob GLBs (idle 3.6s / talking 0.9s /
  happy 1.2s / thinking 2.8s), morphs blink/mouthOpen/smile only, 280ms
  crossfade, reduced-motion frozen frames; mirrored in
  `prototypes/avatar-webgpu/avatar-animations.js`, `scripts/build-avatar-pack.py`,
  `src/avatar3d.rs`.
- Gaps vs Abett direction: Bean/Cloud/etc blob shapes rejected; blink is
  loop-fixed (not random 2–6s); gaze is periodic sine (no saccades); no hands/
  gestures; no sparkles/thought indicator; 3 morphs, not 52 ARKit; no visemes.
- Disk check before work: `/run/media/gypsy/frr` 33G free (>15G rule OK).
  Nothing committed or pushed by me; harness file is untracked in that worktree.

## 2. Sparse blendshape architecture (delivered, tested)
`src/sparse-morphs.js` + `src/sparse-morphs.test.mjs` — **3/3 node tests pass**
(buffer layout/parallel lengths/52 range table, active-list threshold+sort+tier
caps, CPU evaluator applies only active entries). Test fixture is a 3-vertex
arithmetic fixture for layout verification only, labeled as such, never shipped
as character data.
- Pack: per-morph entries → drop |delta| ≤ 1e-5 → parallel `morphIndex`/
  `morphDelta` + 52-entry range table. Face/neck-only verts (~3–6K stored set)
  is enforced by the data producer (Agent2 buffers); typical active set 4–8.
- Per frame: `weights` f32[52]; active = |w| > 0.005 sorted desc, capped
  Low 8 / Mid 16 / High 32 into u32[32] + activeCount.
- Evaluation: WebGPU = compute/vertex-shader fetch over the same buffers;
  **WebGL2/low-end = CPU evaluator** (`evaluateSparseCPU`, flat typed-array
  loops, SIMD-able; identical loop in native Rust/wgpu fallback).
- LOD0/1/2 each carry own vertex/index/morph arrays + range table (per-LOD
  vertex indices), same schema.

## 3. State animation spec (weights over ARKit-52 + body/gesture layer)
Crossfade between states: **280ms smoothstep** (no linear robotic motion;
all curves eased analytic). Micro-life layer (§5) runs over every state.
| State | Loop | Face (key weights) | Head/body | Gesture |
|---|---|---|---|---|
| idle | 3.6s breath | smile .16±.04, browInnerUp .05 | sway/tilt ±.035 rad, turn ±.10 rad, bob .018 | arms relaxed, breath-synced |
| talking | viseme timeline §4 | viseme set + smile ≥.28, browInnerUp .18–.30, cheekSquint .18 | nod .045 rad @ syllable rate, tilt .05, turn .14 | explaining gesture: lead hand up, palm beats on syllables; support hand counter-beat |
| happy | 1.2s, 2 hops | smile .92, cheekSquint .75, eyeSquint .55, jawOpen .20–.34, browOuterUp .30, noseSneer .18 | bounce .30, squash-stretch on land/apex, tilt .07 | both arms up waving, sparkle burst |
| thinking | 5.6s envelope (0.9s in, hold, 0.9s out) | browInnerUp .55, browDownL .30/R .12, mouthPucker .34, mouthPress .25, eyeSquint .22 | tilt .20 rad, turn .34 rad (3/4), slow nod .028 rad, gaze up-side | hand-to-chin + folded support arm, thought dots pulse sequentially |
Extra expressions authored: neutral, attentive listening (browInnerUp .30,
eyeWide .25, head tilt/engagement), surprised (eyeWide .95, browInnerUp .80,
jawOpen .55, mouthFunnel .70), wink (eyeBlinkLeft bump, asymmetric smile),
blink sequence (start → full → open, §5).

## 4. Viseme chart lock — talking state
REST / AA / EE / OO / F-V / M-B, ~115ms per viseme, **60ms coarticulation
cross-blend** into the next viseme (mouth shapes melt, never snap):
| Viseme | Weights |
|---|---|
| REST | jawOpen .02, smile .15 |
| AA | jawOpen .85, mouthUpperUp .30, mouthLowerDown .50, mouthStretch .20 |
| EE | jawOpen .18, smile .78, mouthStretch .72, cheekSquint .30 |
| OO | jawOpen .36, mouthFunnel .88, mouthPucker .62, mouthShrugUpper .30 |
| F-V | jawOpen .12, mouthPress .45, mouthUpperUp .48, mouthRollUpper .45 |
| M-B | jawOpen .02, mouthClose .92, mouthPress .72, mouthRollLower/Upper .30 |
Smile ramp lock: neutral (.05) → slight (.35) → open (.58, jaw .22) →
warm grin (.78, jaw .30, eyeSquint .30) → laughter (.92, jaw .52,
eyeSquint .55, noseSneer .25) → full joy (1.0, jaw .62, eyeSquint .75,
browOuterUp .40). Full per-step weights in harness source / §3 table values.

## 5. Micro-life layer (all states)
- **Random blink:** interval uniform 2–6s, duration 150–220ms, sin-eased
  close/open, 16% double-blink. (Seeded schedule verified in log: blinks at
  1.40/6.13/10.49/14.98+15.33 double/18.96/21.18/26.52s in test run.)
- **Saccadic gaze:** new target every 1.1–3.5s, 120ms smoothstep saccade;
  mapped to eyeLookIn/Out/Up/Down weights; talking = 45% amplitude (viewer
  contact), thinking = held up-side gaze, listening = engaged centre.
- **Breathing micro-idle:** 3.6s cycle, chest scale +1.2%/+1.6%/+2.0%
  (x/y/z), head bob .02, nostril flare via noseSneer .02±.02.
- Reduced motion: frozen representative frame per state (existing repo
  contract FROZEN_TIMES), instant still swap, no crossfade.

## 6. Measured numbers (honest, with validity limits)
From the rejected pre-contract harness on the laptop (headless Chromium,
**software WebGL2 / SwiftShader**, laptop load avg ~10 from parallel agents):
12.4 FPS rAF over 6.03s state-cycling, render-call avg 3.26ms / p95 4.1ms,
sparse-eval ~0.4–1.5ms/frame. **This is NOT accepted proof** (Rule 1 mesh +
software rasterizer, not the RTX 4050 GPU path) and no FPS claim is made from
it. Real proof run (front/3-4/wireframe, adapter log, draw calls, triangles,
heap, tier switch, Smile/Talk/Blink sliders) happens on real ICT/MakeHuman
buffers once §7 unblocks. Evidence folder on laptop:
`/run/media/gypsy/frr/tara-build/evidence/avatar-threejs-integrate/screenshots/agent4-animations/`
(pre-contract captures + harness copy — reject bucket, do not merge).

## 7. Blocker — approval needed
Real-data route: ICT-FaceKit (MIT, §0) cloned on the laptop at `~/ICT-FaceKit`,
but the clone's content **failed an execution-risk security check**; I must not
process/extract/load it without explicit approval. Asking Abett: **go ahead to
process the ICT-FaceKit data (parse neutral + expression OBJs into the §2
contract buffers), or prefer MakeHuman/MPFB2 CC0 route instead?** Note to
verify on approval: ICT light set is reported as 53 shapes possibly without
`tongueOut` and with `_L/_R` naming — name-map + tongueOut source to confirm
against the actual files before embedding. Until then: no merge, no slider
proof, no screenshots presented as proof.

## 8. Final proof run — post-reboot, real hardware (2026-12-14 ~18:01 CST)
Approval received (ICT OBJ text-only); Agent 2 buffers consumed as-is from
`agent2/build/` (lod0 28,911 verts / 52,220 tris / sparse 225,595, bbox
0.3381m, tongueOut count 0; lod1 21,442v/16,000t; lod2 12,618v/6,000t).
Harness `src/slider-proof.html` (WebGL2 fallback path, CPU sparse morph eval;
WebGPU primary = Agent 1 lane; Rust+wgpu native path retained, not WASM).
Face-forward rotation fix applied (ICT forward was away from camera).
15 shots + proof-log.json per GPU in `proof-rtx4050/` and `proof-amd680m/`:
front/3-4/wireframe/smile/talk/blink/jawsmile (High LOD0), front-mid (LOD1),
front-low (LOD2), widget140 idle/smile/talk/blink/nod (LOD1), widget80 smile
(LOD2). jawOpen+mouthSmile shot shows open mouth/teeth — lips/eyelids not
welded by QEM LODs.

Measured (3s rAF morph churn per shot, vsync-capped ~60):
- RTX 4050: adapter verbatim `ANGLE (NVIDIA, Vulkan 1.4.357 (NVIDIA NVIDIA
  GeForce RTX 4050 Laptop GPU (0x000028A1)), NVIDIA)`; FPS 57.0–60.9 across
  15 shots; drawCalls 1; tris 52,220/16,000/6,000 by tier; JS heap 8–58MB;
  nvidia-smi during run peaked 1,337MiB / 24% util (whole-GPU, incl. desktop).
- AMD iGPU: adapter verbatim `ANGLE (AMD, Vulkan 1.4.354 (AMD Radeon 660M
  (RADV REMBRANDT) (0x00001681)), radv)` — note lspci names the part Radeon
  680M (Rembrandt 75:00.0); RADV reports 660M. FPS 60.1–60.7; drawCalls 1.
- No SwiftShader anywhere. Tier switch Low/Mid/High + Smile/Talk/Blink
  sliders exercised via same UI code paths (URL presets dispatch slider
  input events).

### Widget curve tuning (UX pivot, 96–160px circular)
Studio amplitudes stay natural; widget exaggerates for readability:
| State | Studio | Widget 140/80px |
|---|---|---|
| Smile | mouthSmile .9, cheekSquint .45 | mouthSmile 1.0, cheekSquint .75, eyeSquint .3 |
| Talk | jawOpen .8, mouthLowerDown .4 | jawOpen 1.0, mouthLowerDown .5 |
| Blink | eyeBlink 1.0 | eyeBlink 1.0 + browDown .25 |
| Head nod | pitch 0.07 rad (~4°) | pitch 0.14 rad (~8°) + eyeBlink .35 |
Widget framing: tight head crop (scale 3.3/h vs studio 1.7/h, centre +0.20h),
circular mask, purple glow ring, LOD1 @140px / LOD2 @80px. Honest limit:
harness shading is a simple wrap-SSS stand-in (purple wash) and no Agent 3
eyes/hair/collar attached yet — integrated bust proof is the next gate, this
run proves morphs/tiers/widget states on real GPUs only. No merge/commit.
