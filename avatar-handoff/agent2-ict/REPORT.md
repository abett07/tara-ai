# Agent 2/5 — Shapes / Topology / LOD Buffers — REPORT

## CONTRACT CONFIRMATION (Abett lock, 2026-12-14 17:29 CST)
Nenu CONTRACT.md full ga chadivanu, confirm chestunna:
- **Rule 1:** No Potato Head math mesh. Real topology + 52 ARKit blendshapes ICT-FaceKit leda MakeHuman/MPFB2 binary buffers matrame. FLAME skip. License text verify chesi kindha cite chesanu.
- **Rule 2:** Visual assets Agent 3 owner (dual-layer eyes, hair cards alpha-to-coverage Kajiya-Kay, techwear outfit). Nenu topology/buffers supply chestha, bald head ship cheyanu.
- **Rule 3:** ONE shared buffer contract — vertex stride 48B (pos f32x3 @0, normal f32x3 @12, uv f32x2 @24, tangent f32x4 @32 w=handedness), u32 index, sparse morphIndex u32 + morphDelta f32x3 parallel arrays, 52-entry morph range table {offset,count}, weights f32[52], active u32[32] weight>0.005 (Low 8/Mid 16/High 32). LOD0/1/2 same schema, per-LOD arrays. Normal/tangent morph deltas NOT in v1 — shader lo recompute/approximate, explicit ga note chestunna.
- **Rule 4:** Three.js WebGPURenderer + automatic WebGL2 fallback log proof (Agent 1), **Rust + wgpu NATIVE desktop path plan lone undi — silent drop ledu; buffers platform-neutral binary, native app direct ga mmap/read chestundi, web preview same .bin files fetch chestundi. WASM ki marchatledu.** Tier 0/1 skin LUT + SH, DRS canvas matrame.
- **Rule 5:** Proof = front + 3/4 + wireframe screenshots, real log (adapter, measured FPS, draw calls, tri count, heap), tier switch + Smile/Talk/Blink sliders. Concept-sheet numbers measured ga present cheyanu.

**Withdrawn work:** Na earlier procedural ellipsoid GLBs + screenshots (Maya/Kabir/Lin/Marcus math mesh) Rule 1 violation — `rejected-potato/` ki move chesanu, **merge cheyaku, proof ga vaadaku.** Aa numbers (119,526 tris Maya etc.) rejected mesh vi, deliverable kaadu.

## BLOCKED — approval kavali (security check)
ICT-FaceKit repo clone oka execution-risk check fail ayyindi; system notice prakaram aa cloned content ni process/run/checkout cheyakudadu, clone delete chesanu. **Abett go-ahead kavali:** ICT-FaceKit nunchi kevalam mesh data files (neutral + expression OBJ text files, code kaadu, hooks kaadu) direct ga download chesi, na own parser tho numbers matrame chadivi contract buffers ga convert cheyadaniki permission ivvandi. Approval vaste converter ready undi (kindha), okka run lo LOD buffers + wireframe proof vasthayi. Approval lekunda ee lane lo real-topology buffers produce cheyalenu — fake/potato substitute ivvanu.

## License verification (exact text, fetched 2026-12-14)
CONTRACT.md lo "BSD-3-Clause" ani undi — **actual repo license MIT**, discrepancy note chestunna. Source: `https://raw.githubusercontent.com/ICT-VGL/ICT-FaceKit/master/LICENSE`

> MIT License
>
> Copyright (c) 2020 USC Institute for Creative Technologies
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

Verdict: **commercial use allowed** (use/copy/modify/merge/publish/distribute/sublicense/sell), condition okkate — copyright + permission notice copies lo undali. Zero paid generation rule ki ok. Caveat: ee MIT cover chesedi repo lo unna "ICT Face Model Light" (FaceXModel meshes + morphs); separately-licensed full ICT Face Model deenilo ledu, daanni vaadamu.
MakeHuman/MPFB2 CC0 fallback ga undi kani ARKit-52 native ga ledu, anduke ICT primary.
**FLAME skip** (contract + verify chesanu): FLAME 2017–2023 standard license non-commercial scientific research matrame, commercial product lo incorporate cheyadam prohibited; FLAME 2023 Open CC-BY variant unna kuda contract skip annadi, follow avuthunna.

## Lineup mapping (Maya first)
| Preset | Identity basis | Accent | Hair (Agent 3 cards) | Notes |
|---|---|---|---|---|
| 01 MAYA (default) | ICT neutral + identity deltas → female, freckles (Agent 3 micro-normal) | purple neon | messy top-bun cards + loose strands | hoop earrings, choker, cropped hoodie |
| 02 KABIR | ICT identity deltas → South Asian male, beard cards | cyan | short swept cards | leather/techwear jacket |
| 03 LIN | ICT identity deltas → East Asian female | violet | short bob cards | utility outfit |
| 04 MARCUS | ICT identity deltas → Black male, beard cards | amber | short cards + hood | tactical hoodie |
Identity variation ICT identity modes (100 modes repo lo unnayi ani secondary sources) nunchi; prathi preset ki coefficient vector manifest lo record chestham. Body/outfit topology Agent 3 asset pass tho kalisi, head/neck seam ICT neck ring ki match cheyali.

## Converter ready — `ict_to_contract.py` (schema unit-tested)
- OBJ parser (own code), neutral + 52 ARKit expression files, topology assert, delta = expression − neutral.
- LOD0 full topology; LOD1/LOD2 vertex-clustering decimation (cell 4.5mm/9mm starting point, measured tri counts batti tune), morph deltas cluster-average transfer, sparse threshold |delta| > 0.2mm.
- Output per LOD: `lodN.vertices.bin` (48B stride), `lodN.indices.bin` (u32), `lodN.morphIndex.bin`, `lodN.morphDelta.bin`, `lodN.morphRanges.json` (52 entries), `manifest.json` measured counts tho.
- **Unit test (synthetic grid, na own data):** 144 verts → vertices.bin 6,912B = 144×48 ✓, 52 range entries ✓, sparse entries counted ✓. ICT data meeda inka run cheyaledu (approval pending).
- Known gaps to verify on real data: ICT expression file naming (_L/_R splits unte ARKit name map adjust), tongueOut availability, UV presence, identity-mode files, units/scale (cm vs m).

## LOD plan (targets, measured counts approval tarvatha)
| LOD | Tier | Tri target | Morphs | Hair |
|---|---|---|---|---|
| LOD0 | High (RTX 4050+) | head ~50K (ICT neutral 26,719 verts ani secondary source — verify on data) + body/outfit/hair cards → total 100–120K | sparse 52, active ≤32 | dense bun cards + strands, Kajiya-Kay |
| LOD1 | Mid | total 30–50K | sparse 52, active ≤16 | medium cards |
| LOD2 | Low/iGPU | total 8–15K | sparse 52, active ≤8 | helmet shell + minimal cards (Agent 3) |
Embed size estimate (label: estimate, data vachaka measured): sparse morphs face/neck verts matrame, threshold tarvatha prathi shape ki ~1–3K entries × 16B (4B index + 12B delta) ≈ 16–48KB/shape → 52 shapes ≈ 0.8–2.5MB LOD0; LOD1/2 thakkuva. Vertex buffer LOD0 head 26,719×48 ≈ 1.28MB.

## Proof status
- Front + 3/4 + wireframe screenshots: **pending approval** (real topology lekunda proof ivvalenu; potato screenshots rejected folder lo unnayi, proof kaadu).
- Next run after approval: laptop lo converter run → buffers evidence `agent2-shapes/` subfolder → WebGL wireframe/front/3-4 screenshots of contract buffers (smile/jawOpen morph applied) → measured tri/vert/sparse counts manifest nunchi report update.

## FINAL — ICT buffers delivered (Abett approval 2026-12-14 17:33 CST)
Contract confirm + approval rules followed: text-only OBJ (54 files: neutral + 53 expression) + LICENSE downloaded via GitHub API listing on laptop, zero ICT scripts/hooks/binaries downloaded or executed, own parser (`ict_to_contract.py` v2). Identity/PupilDilate/cheekRaiser files excluded. Verbatim MIT notice in `build/THIRD_PARTY_LICENSES.md`. Rust+wgpu native desktop path retained (platform-neutral .bin, not WASM, not dropped). V1 scope bust/head+shoulders.

**Units first:** neutral 26,719 verts / 28,911 vt / 52,220 tris; bbox size [24.8324, 33.8131, 22.32036] = centimeters → scale 0.01, height 0.338131 m, THEN 0.2mm (0.0002m) sparse threshold.

**Mapping** (`build/ict-to-arkit52.json`, manifest `ictToArkit52`): _L/_R → Left/Right; browInnerUp + cheekPuff = sum of _L+_R deltas; jawLeft/Right + mouthLeft/Right single-file; **tongueOut absent → zero-count slot** (range[51] count 0 all LODs). jawOpen max delta 0.0420 m, mouthSmileLeft 0.0158 m.

**QEM decimation** (no vertex clustering): seam-safe edge-collapse, boundary penalty quadrics, 1,040 boundary verts survive, morph-activity cost weight protects lips/eyelids, foldover + link-condition checks.

**Measured manifest stats** (`build/manifest.json`, WGSL packing documented there: 48B = 3×vec4/flat array<f32>, morphDelta flat array<f32>, NEVER array<vec3<f32>>):
| LOD | Verts | Tris | Sparse morph entries | Total buffer bytes |
|---|---|---|---|---|
| lod0 | 28,911 | 52,220 | 225,595 | 5,623,888 |
| lod1 | 21,442 | 16,000 | 161,979 | 3,812,880 |
| lod2 | 12,618 | 6,000 | 93,815 | 2,178,704 |
Ranges: 52/LOD, sum = sparse entries, verified. Vertex counts include UV-seam duplicates (unique rep+vt).

**Proof screenshots** (`screenshots/`, software raster from contract .bin buffers, jawOpen 0.7 + mouthSmile 0.8 applied from sparse morphs — topology proof, NOT GPU FPS): lod0/lod2 front, threequarter, wireframe. Mouth opens, lips/eyelids not welded even at LOD2 6,000 tris. Bald base is ICT topology; eyes/hair/outfit = Agent 3 asset pass. Real RTX 4050 adapter/FPS/draw-call proof = Agent 1/4 lane.
