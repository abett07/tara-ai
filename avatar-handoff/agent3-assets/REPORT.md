# Agent 3/5 — Asset / Material Pass — REPORT

## CONTRACT CONFIRMATION (Abett lock, 2026-12-14 17:29 + ICT approval 17:33 CST)
Nenu `CONTRACT.md` + `REFERENCE.md` full ga chadivanu, confirm chestunna. **Merge emi cheyanu** — anni 5 agents confirm chese varaku, Abett order lekunda.
- **Rule 1:** No Potato Head math mesh. Nenu face topology generate cheyanu, basis-model data embed cheyanu. Agent 2 rejected procedural GLBs proof ga vaadanu. ICT-FaceKit plain-text OBJ route Agent 2 di; license MIT (Agent 2 report lo verbatim undi), naa code lo ICT data ledu.
- **Rule 2:** Dedicated asset/material pass naa lane: dual-layer eyes (parallax iris + wet cornea + tearline), messy top-bun hair cards alpha-to-coverage + Kajiya-Kay (clay blob kaadu, bald kaadu), dark techwear hoodie HDR purple emissive piping + hoop earrings + freckles micro-normal.
- **Rule 3:** ONE shared buffer contract (48B stride pos@0/normal@12/uv@24/tangent@32 w=handedness, u32 index, sparse morphIndex+morphDelta, 52-entry range table, weights f32[52], active u32[32] >0.005, Low 8/Mid 16/High 32, per-LOD arrays). Naa materials ee schema meeda attach avuthayi; normal/tangent morph deltas v1 lo levu — shader lo micro-normal procedural ga approximate chestunna, explicit ga note chestunna.
- **Rule 4:** Three.js WebGPURenderer + WebGL2 fallback (Agent 1 proof), **Rust + wgpu NATIVE desktop path plan lone undi, silent drop ledu, WASM ki marchatledu** — naa shaders GLSL reference implementation, native WGSL port same parameters tho. Tier 0/1 skin LUT 1-fetch + SH/baked env, heavy shadow maps levu. DRS canvas matrame.
- **Rule 5:** Proof = front + 3/4 + wireframe screenshots, real log (renderer name, measured FPS, draw calls, tris, heap), tier switch + Smile/Talk/Blink sliders. Concept-sheet numbers measured ga present cheyanu. ICT buffers inka raledu kabatti jawOpen+mouthSmile lips/eyelids shot Agent 2 buffers vachaka — fake cheyanu.
- **V1 scope:** Bust/Head+Shoulders — ICT face (Agent 2) + naa eyes/hair cards/hoodie collar. Full-body/hands V2.

## Audit — current avatar materials/lighting enduku mediocre
1. `avatar-threejs.js` (integrated prototype): white HemisphereLight 1.6 + white DirectionalLight 2.2, **no tonemapping config, no environment, no shadows, flat clear colour `#14171f`** — washed cheap-plastic look.
2. Shipped blob GLBs: `MeshStandardMaterial` roughness 0.8 anni parts ki, pink body default (cloud body ≈ `#ED5B6A`). Bean/Cloud shapes Abett reject chesadu.
3. Evidence screenshot `bean-before-idle.png` black canvas — WebGPU headless capture issue, screenshot proof ga panikiraadu.
4. Agent 2 first GLBs lo UVs levu, morphs levu — contract schema (uv@24) ki against; rejected-potato ki move ayyayi, vaadanu.

## Deliverables (ee lane, uncommitted, merge cheyaledu)
Laptop lane clone: `/run/media/gypsy/frr/tara-build/avatar3-materials-1655/prototypes/avatar-webgpu/`
- `avatar-materials.js` — v1 blob palette/lighting + **v2 reference-lock**: character material specs, tier substitutions, SH L2 coefficients + GLSL, gradient background, local bloom pass (vendored three lo postprocessing addons levu). Existing tests: **7 pass / 0 fail** (laptop node).
- `skin-lut.mjs` — pre-integrated skin LUT generator (node, zero deps): 256×256, x=NdotL[-1,1], y=curvature[0,2]/cm, d'Eon 6-Gaussian diffusion profile, arc integration, per-row renormalize. Outputs `skin-lut.png/.bin/.json`. Measured sanity: flat NdotL 0.5 → [127,127,127]; terminator curv 0.5 → [34,15,10] red bleed; NdotL -0.3 curv 1.0 → [42,8,2]; facing curv 2.0 → [255,255,255]. Build ~2.6s.
- `agent3-assets.js` — bust V1 assets: `createEyeAssembly` (parallax iris + cornea shell + tearline), `createHairCards` (top-bun cards + loose strands, procedural strand alpha, alpha-to-coverage, Kajiya-Kay), `createHoodieCollar` (lathe fabric + HDR piping tubes + metal zipper), `createHoopEarring`, `createSkinMaterial` (LUT 1 fetch + SH + freckle/pore micro-normal), anchor table (metres).
- `agent3-lab.html` — asset lab proof page: front/3-4/wire/before views, Low/Mid/High tier switch, Smile/Talk/Blink sliders (wired; morph targets Agent 2/4 pending — inert ani log lo clear ga undi), FPS/draw/tris/heap log.
- `cdp-shot.mjs` — CDP screenshot driver (headless Brave).

## Tier-wise shader substitutions
| Surface | Tier 0 Low | Tier 1 Mid | Tier 2 High |
|---|---|---|---|
| Skin | Pre-integrated LUT 1 fetch + SH | LUT + pore/freckle micro-normal | Screen-space SSS + dual specular (0.25/0.55) |
| Eyes | Single-layer glossy, baked iris | Dual-layer fake catchlight | Refractive cornea IOR 1.38 + parallax iris depth 0.30 + tearline |
| Hair | Helmet + minimal cards, sheen | Medium cards, anisotropic band | Dense cards/strands Kajiya-Kay + purple rim |
| Cloth | Sheen BRDF, emissive mask, no bloom | Sheen + weave normal* + HDR emissive | Sheen + weave* + emissive vec3(0.7,0.2,1.0)×4 |
| Metal | GGX metallic 0.95 rough 0.2, SH IBL | GGX + PMREM IBL | GGX + HDRI IBL |
| Lighting | L2 SH 9×vec3, no shadow maps, blob contact | PMREM env + key/fill/rim, no heavy shadows | PMREM + 3-point + bounce, PCFSoft |
| Post | ACES only, scale 0.65–0.8 | ACES + FXAA + quarter-res bloom | ACES + TAA + half-res Kawase + DoF |
*Weave normal ki UVs kavali — contract vertex lo uv@24 undi, ICT buffers tho vasthundi.

## Key parameters (integration-ready)
- Renderer: ACESFilmic, exposure 1.05, sRGB output, alphaToCoverage on.
- Key `#FFE3C2` 2.6 @[2.5,3.5,4], fill `#BFD9FF` 0.7, rim `#D8F0E2` 1.25, bounce 0.35, hemi 0.55, envIntensity 0.45 (PMREM room env, baked studio).
- Skin LUT curvature uniform 0.45 (face), skin albedo `#D89A72`, dual spec lobes pow90×0.35 + pow18×0.12.
- Hair base `#2A1B12`, KK primary pow90, secondary pow26 purple-shifted, strand alpha discard <0.08.
- Iris amber `#A85C1A` range, limbal ring, pupil, wet spec pow260×1.7, tearline band.
- Fabric `#262833` rough 0.86 sheen 0.55; metal `#C9CDD6` metallic 0.95 rough 0.2; neon emissive vec3(0.7,0.2,1.0)×4.
- Bloom: threshold 0.85, strength 0.35, quarter-res bright+blur×2+composite.
- Gradient bg: top `#232B3D`, horizon `#3A2A5E`, bottom `#0B0D14`.
- SH L2: 9×vec3 in `STUDIO_SH_L2` (avatar-materials.js), GLSL `evalSHL2`.

## Proof (measured, fake numbers levu)
Headless Brave 159 CDP, laptop, WebGL2 path, 980×980 canvas, 240 frames after 40 warmup:
- Renderer (real string): `ANGLE (AMD, Vulkan 1.4.354 (AMD Radeon 660M (RADV REMBRANDT)), radv)` — iGPU, Tier 0/1-relevant hardware. `navigator.gpu` present.
- Front: **60.0 FPS avg, 16.67ms avg, p95 16.7ms** (vsync-capped), drawCalls 200, trisRendered 32,668, assetTris 31,696, meshes 193, JS heap 28MB.
- 3/4: **60.0 FPS, 16.67ms, p95 16.7ms**, drawCalls 200, heap 35MB.
- Wireframe: 59.8 FPS, 16.74ms, drawCalls 194.
- Before (flat): 60.0 FPS, 16.67ms, drawCalls 193.
- One front run under multi-agent GPU contention: 47.5 FPS / p95 33.4ms — variance note, not hidden.
- Material tests: `node --test avatar-materials.test.mjs` → 7 pass / 0 fail (laptop).
- Skin LUT sanity values paina unnayi; LUT image `skin-lut.png`.
- VRAM: browser API tho measure cheyalekapoya — claim cheyanu. Heap matrame measured.

## Honest gaps / blockers
- **ICT bust buffers inka raledu** (Agent 2 fetch/convert chestunnadu) — anduke proof asset-assembly lab lo undi, face meeda kaadu. Buffers vachaka: eyes/hair/collar anchors ICT landmarks ki refine chesi, jawOpen+mouthSmile shot lips/eyelids clear ga chupistha. Adhi lekunda aa shot fake cheyanu.
- **RTX 4050 proof:** headless Brave Vulkan AMD Radeon 660M iGPU ni pick chestundi; `VK_ICD_FILENAMES=nvidia_icd.json` + PRIME offload tho kuda renderer string AMD ne vachindi (measured). RTX numbers claim cheyanu; iGPU numbers Tier 0/1 ki real evidence. RTX proof ki Agent 1 WebGPU cascade leda GUI session kavali.
- Sliders morphs lekunda inert — log lo clear ga undi.
- Hair cards count/draw calls: prathi card oka mesh (~140 draws) — integrator instancing/merge cheyali (contract buffers lo single hair mesh ga bake cheyachu).

## Screenshots
Workspace `~/workspace/avatar-5agents/agent3/` + laptop evidence `/run/media/gypsy/frr/tara-build/evidence/avatar-threejs-integrate/screenshots/agent3-materials/`:
- `before-after.png` — same assembly, flat purple standard materials vs premium pass
- `lab-front.png` — AFTER front (eyes/hair/collar/earrings/swatches + HUD log)
- `lab-34.png` — AFTER 3/4
- `lab-wire.png` — wireframe
- `lab-before.png` — BEFORE
- `skin-lut.png` — 256×256 pre-integrated skin LUT

## Verdict
Asset/material pass ready to attach to ICT bust buffers: dual-layer eyes with amber
parallax iris + wet catchlight visible, top-bun hair cards with strand alpha +
Kajiya-Kay purple band (clay blob kaadu), HDR neon piping/hoops blooming, skin LUT
terminator red bleed proven numerically + swatch. Collar fabric reference-la dark
techwear ga undi, piping clear ga read avuthundi. Next step Agent 2 buffers vachaka
face-attach + jawOpen/mouthSmile shot + RTX 4050 proof — avi lekunda claim cheyanu.
