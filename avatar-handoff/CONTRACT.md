# HARD RULES + SHARED BUFFER CONTRACT (Abett lock, 2026-12-14 17:29 CST)
Violation = output direct reject. No merging anything until all 5 agents confirm this contract in their REPORT.md.

## Rule 1 — No "Potato Head" math mesh
No sphere/ellipsoid + sine-wave face generation. Real human topology + 52 ARKit blendshapes from ICT-FaceKit (MIT, Copyright (c) 2020 USC Institute for Creative Technologies — verified from repo LICENSE 2026-12-14, notice must ship with embedded data) or MakeHuman/MPFB2 (CC0) compact binary buffers (.bin / typed arrays) only. FLAME is NOT commercial-safe — skip it. Verify and cite the exact license text in your report before embedding any data.

## Rule 2 — Visual assets are assigned (bald head = reject)
Dedicated asset/material pass, owner Agent 3 (Agent 2 supplies topology/buffers):
- Eyes: dual-layer (parallax iris + wet cornea specular + tearline)
- Hair: messy top-bun hair cards, alpha-to-coverage, Kajiya-Kay anisotropic highlight — never a solid clay blob
- Outfit: dark techwear hoodie, HDR purple emissive piping, hoop earrings, freckles micro-normal map

## Rule 3 — ONE shared buffer contract (Agent 1 renderer, Agent 2 LOD, Agent 4 sparse morphs)
Exact schema, no per-agent variants:
- Vertex (interleaved, stride 48 bytes): position f32x3 @0, normal f32x3 @12, uv f32x2 @24, tangent f32x4 @32 (w = handedness sign)
- Index buffer: u32
- Morph sparse entries, per blendshape: morphIndex u32 (vertex index) + morphDelta f32x3 (position delta); parallel arrays, same length
- Morph range table: 52 entries {offset u32, count u32} into the sparse arrays
- Weights: f32[52]; active list: u32[32] morph indices with weight > 0.005 + activeCount u32 (tier caps: Low 8 / Mid 16 / High 32)
- LOD0/1/2 share this schema; each LOD has its own vertex/index/morph sparse arrays + range table (morph indices are per-LOD vertex indices)
- Normal/tangent morph deltas: NOT in v1 contract; recompute/approximate in shader, note it explicitly if you do

## Rule 4 — Low-end performance, no silent drops
- Primary: Three.js WebGPURenderer with automatic WebGL2 fallback, proven by log. Rust + wgpu native desktop path stays in the plan — state explicitly native vs WASM in every report, never silently drop it.
- Tier 0/1: Pre-Integrated Skin LUT (1 fetch) + Spherical Harmonics / baked studio HDRI. No heavy real-time shadow maps.
- DRS on the 3D canvas only; glassmorphic UI stays 100% native resolution.

## Rule 5 — Proof required, no concept art / fake numbers
Every deliverable shows: live viewport screenshot (front + 3/4 + wireframe toggle), actual runtime console log (real adapter/renderer name, measured FPS, draw calls, active triangle count, VRAM/JS heap), working Low/Mid/High tier switch + live Smile/Talk/Blink sliders. Concept-sheet numbers are never reported as measured.

## ICT-FaceKit approval + mandatory fixes (Abett, 2026-12-14 17:33 CST)
APPROVED: ICT-FaceKit plain-text OBJ route only.
1. Text-only security: download/read ONLY plain-text .obj (v/vt/vn/f) + LICENSE from ICT-VGL/ICT-FaceKit. Zero scripts/hooks/binaries/C++/Python/Maya files executed from that repo. Parse with our own parser. Verbatim MIT notice into THIRD_PARTY_LICENSES.md.
2. ARKit-52 mapping: explicit ict-to-arkit52 table handling _L/_R names; tongueOut missing => zero-count slot in 52-entry range table, indices stay ARKit-52 compliant.
3. WGSL packing: 48B vertex stride read as 3 x vec4<f32> or flat array<f32>; morphDelta f32x3 (12B) via flat array<f32> indexing. NEVER raw array<vec3<f32>> (16B alignment explodes mesh). Document in manifest.
4. LOD decimation: NO spatial vertex-clustering (welds eyelids/lips <4mm). Seam-safe QEM edge-collapse with boundary/seam preservation; protect eye/mouth edge loops, decimate cranium/neck harder.
5. Units: verify ICT OBJ bounding-box height, normalize to meters BEFORE 0.2mm (0.0002m) sparse threshold.
6. V1 scope: Bust / Head + Shoulders only (ICT face + Agent3 eyes, hair cards, purple-piping hoodie collar). MakeHuman full-body/hands = V2.
7. Proof on real RTX 4050 hardware, no SwiftShader FPS: Front + 3/4 + Wireframe, real adapter/FPS/draw-calls/triangles log, tier switch, live Smile/Talk/Blink sliders, jawOpen+mouthSmile active shot proving lips/eyelids not welded. Measured manifest stats LOD0/1/2.

## Audit verdict (Abett, 2026-12-14 17:48 CST)
Agent 1 PASS (flat array<f32> WGSL morph maxDiff 0, 48B contract, AMD 660M WebGPU->WebGL2 proof). Remaining check: main WebGPU canvas visibly renders in normal non-CDP headed Brave window, not only readback.
Agent 3 HOLD, 3 mandatory fixes before merge: (1) port Skin LUT+SH, dual-layer eye, Kajiya-Kay hair shaders to Three.js TSL NodeMaterial (MeshStandardNodeMaterial/MeshPhysicalNodeMaterial) compiling to WGSL + GLSL fallback; raw GLSL ShaderMaterial/onBeforeCompile banned on WebGPU path. (2) Draw calls 200 -> <15: merge ~190 hair cards into single BufferGeometry, 1 draw call. (3) Replace lathe lampshade collar + stiff fringe: anatomical shoulders/draped hoodie collar fitted to ICT head+neck ring (MakeHuman/MPFB2 CC0 base bust/clothing or sculpted collar), layered curved hair cards hugging scalp/bun.
Next: finish Agent 2 buffers/QEM + Agent 5 UI/DRS HUD. Abett cold-reboots laptop to clear NVIDIA GPU-requires-reset; final integrated RTX 4050 + AMD 660M proof after.

## Integrated V1 bust proof gate (Abett, 2026-12-14 17:55 CST, reboot done, RTX 4050 back)
No more standalone blob/test-mesh runs. Final proof = real ICT bust (Agent 2 buffers, 0.3381m) + Agent 3 assets + Agent 4 sparse morphs inside Agent 5 UI, on RTX 4050 (Tier 2 High) and Radeon 680M (Tier 0 Low / Tier 1 Mid).
Fixes locked into integrated run: (1) Agent 5 Tier 0: CSS backdrop-filter blur OFF, crisp rgba(16,18,26,0.92) cards + 1px border so 0.65x DRS improves FPS (was dropping to 24 FPS on 680M). (2) Agent 3: fit eyes/hair/collar onto ICT bust + all 3 hold items (TSL NodeMaterial on WebGPURenderer, hair merged 1 BufferGeometry total bust draw calls <15, anatomical collar/shoulder replacing lathe lampshade). (3) Proof: Front + 3/4 + Wireframe with jawOpen + mouthSmile + eyeBlink active on LOD0, LOD1, LOD2 (QEM didn't weld lips/eyelids); real logs exact adapter string, measured FPS, draw calls, active triangles, DRS scale.

## UX pivot: compact circular companion widget (Abett, 2026-12-14 17:57 CST)
Primary layout is NOT a full-screen hero stage. Live 3D avatar = compact circular companion widget in chat UI: desktop ~120-180px CSS (256-384px backing) top of right companion rail with name + live status (Connected/Talking/Thinking); mobile floating ~72-96px circular pill in top header. Agent 5 studio = secondary expandable modal/tab for customize/presets/quality only.
Engineering: widget defaults LOD2/LOD1 (10-30K tris) + skin LUT + strong silhouette rim; skip SSSS/micro-pore on small widget (aliasing/waste). Tight head+bun+collar framing in circular mask, subtle state glow ring; blink/smile/jawOpen/head-nod tuned readable at 96-160px. Native Rust+Rune+wgpu in-app sidebar/header rendering prioritized (256x256 offscreen target), no external browser tab for daily chat.
Proof must show BOTH: (a) circular widget in live chat layout at 140px desktop + 80px mobile, (b) close-up studio/wireframe jawOpen+mouthSmile+eyeBlink. Previous integrated gate (LOD0/1/2, RTX+680M logs) still stands for studio view.

## Agent 2 PASS + 3 quick fixes (Abett, 2026-12-14 18:02 CST)
ICT topology PASS. Before locking integrated proof, fix in ict_to_contract.py, hand off to Agent 3: (1) compact/prune LOD1/LOD2 vertices — prune unreferenced after QEM, dedupe (pos,uv), remap indices + sparse morphs; LOD2 target ~3,500-4,000 verts, <1MB. (2) verify lod1/lod2 vertices.bin smooth area-weighted normals, not flat face normals. (3) bake Maya female identity preset: fetch needed text-only ICT identity OBJs (zero-code rule), bake feminine proportions into 01 MAYA base buffer.
Next deliverable unchanged: integrated Maya bust + Agent3 TSL (<15 draws) + Agent4 morphs RTX+680M, widget 140/80 + studio jawOpen+mouthSmile+eyeBlink real logs.

## Merge-ready final 3 (Abett, 2026-12-14 18:09 CST)
PASS: RTX WebGPU lovelace 60.4, ICT morphs, 60 FPS widgets, Tier0 blur fix 24->60. frr remounting by Abett.
1. Final assembly: Maya female identity + pruned LOD1/2 + Agent3 TSL eyes, 1-draw merged bun hair, hoops, fitted purple-piping collar. Bust draw calls <15. No bald masculine head.
2. High studio blur bottleneck: isolate 3D canvas (contain: strict; will-change: transform), replace heavy backdrop-filter over/around canvas with crisp translucent dark glass; High studio target 60 FPS.
3. Launcher: bake --ozone-platform=x11 Xwayland workaround into Linux browser launch path for NVIDIA WebGPU. Final dual-GPU proof RTX 4050 + Radeon 680M: desktop 140 circle + mobile 80 circle + studio front/3-4/wireframe Smile/Talk/Blink, real logs. Merge approved only when Maya looks right + both GPUs hold 60.
Widget reference sheets added: reference/widget-states-mobile.jpg, widget-desktop-chat.jpg (states green connected / purple talking+waveform / thinking / happy; desktop right rail gradient ring, voice feed, expression chips, Customize Studio).
