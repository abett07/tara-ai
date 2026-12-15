# Agent 1/5 — Three.js + WebGPU Integration Proof (2026-12-14)

Abett order: avatar mediocre, Bean/Cloud blob rejected, Three.js+WebGPU
integration + log proof mandatory. Reference lock read
(`~/workspace/avatar-5agents/REFERENCE.md`): adult female, messy top bun,
freckles, neon-purple hoops, black cropped hoodie w/ purple emissive piping,
cargo pants, LED sneakers. Sheets are TARGET only — no sheet numbers
(120 FPS / VRAM / tris) claimed as measured anywhere below.

## Verdict

**Three.js + WebGPU IS integrated and RUNS with a real WebGPU backend** —
proven by log + readback pixels below, not by badge alone. But two honest
limits: (1) integration is a bundled loopback page opened in the system
browser from the avatar studio card, NOT an embedded in-app surface (Rune
has no webview); (2) the GLB shape on screen is still the REJECTED Cloud
blob — pipeline proof only, premium character is Agent 2's lane.

## What exists in the repo (verified read-only, I changed no repo files)

Worktree `/run/media/gypsy/frr/tara-build/avatar-threejs-integrate`,
branch `feat/avatar-threejs-webgpu-integrate`. During my run the
integration was committed by the owning agent as
`3001521 Integrate Three.js WebGPU avatar into avatar studio`
(parent `ddfdc2a`), working tree clean at 17:29 CST.

- Vendored three@0.187.0 (r187) under `prototypes/avatar-webgpu/vendor/three/`
  — no CDN at runtime.
- `prototypes/avatar-webgpu/avatar-threejs.js`: `WebGPURenderer` first,
  backend label derived from `renderer.backend.isWebGPUBackend` (never
  assumed), WebGL fallback second, 2D canvas last; GLTFLoader GLB load;
  poses idle/talking/happy/thinking crossfade GLB clips; A1 frame budget
  gate (83ms focused / 250ms unfocused).
- `assets/avatar-web/index.html`: studio page, character/pose buttons,
  renderer badge.
- `src/avatar_web.rs`: page + JS + vendored three + GLBs compiled into the
  binary (`include_bytes!`), served from an exact allowlist on a
  loopback-only ephemeral port; `src/ui/dialogs.rs` studio button
  "Open 3D avatar (Three.js)" opens it via xdg-open. Native CPU GLB
  renderer (`avatar3d`) remains the in-app preview/fallback.

## Proof runs (headless Brave 159 on laptop, RTX 4050 host)

Harness (mine, repo untouched): symlink mirror of the worktree under
`evidence/avatar-threejs-integrate/agent1-integration/harness/` +
`proof2.html` importing the repo module unmodified, served on
127.0.0.1:8931, driven over CDP (`cdp-proof.mjs`), WebGPU flags
`--enable-unsafe-webgpu --use-angle=vulkan
--enable-features=Vulkan,VulkanFromANGLE,DefaultANGLEVulkan
--disable-vulkan-surface`, separate `--user-data-dir`.

### Run 1 — WebGPU path (`cloud-webgpu-proof.png`, `log-cloud-webgpu.txt`)

Verbatim log lines:

```
three REVISION=r187 (vendored three@0.187.0, no CDN)
navigator.gpu=present forceWebGL=false
requestAdapter attempts: high-performance=adapter
adapter via=high-performance vendor=? architecture=? device=? description=? isFallbackAdapter=undefined
adapter.features=[depth32float-stencil8, rg11b10ufloat-renderable, texture-formats-tier1, bgra8unorm-storage, chromium-experimental-multi-draw-indirect, texture-compression-bc, dual-source-blending, core-features-and-limits, chromium-experimental-sampling-resource-table, chromium-experimental-timestamp-query-inside-passes, float32-filterable, indirect-first-instance, float32-blendable, atomic-vec2u-min-max, subgroup-size-control, texture-compression-unaligned, depth-clip-control, texture-compression-bc-sliced-3d, timestamp-query, texture-formats-tier2, shader-f16, clip-distances, primitive-index, texture-component-swizzle, subgroups]
adapter.limits maxTextureDimension2D=16384 maxBufferSize=4294967292 maxComputeWorkgroupSizeX=1024
onStatus: three-webgpu active; GLB cloud.glb clips=[idle,talking,happy,thinking] morphMeshes=5; frame cap per A1 budget (83ms focused / 250ms unfocused)
startThreeAvatar resolved in 31ms path=three-webgpu backend=webgpu character=cloud bodyColor=#F4F7FB
GLB loaded: ../../assets/avatars/cloud.glb clips=[idle, talking, happy, thinking] morphMeshes=5
READBACK backend=webgpu render+readback=66.0ms nonBackgroundPixels=79084/193600 (40.8%)
frames rendered=8 in 4.00s effectiveFPS=2.0 (A1 cap: 83ms focused / 250ms unfocused, headless=unfocused)
renderMs avg=1.53 p95=3.30 max=3.30
```

Notes, honest:
- `adapter.info` fields are EMPTY in headless Brave (vendor/architecture/
  device/description blank, `isFallbackAdapter=undefined`) — adapter
  identity cannot be proven from the page on this host. Limits/features
  are strong (16K textures, 4GB buffer, BC compression, subgroups,
  shader-f16) but that is not proof it is the RTX 4050 vs another Vulkan
  device; NVIDIA Vulkan ICD warning in browser stderr
  (`Could not get 'vkCreateInstance' via 'vk_icdGetInstanceProcAddr' for
  ICD libGLX_nvidia.so.0`) and `nvidia-smi` reporting
  `[GPU requires reset]` for temperature mean the discrete GPU path needs
  a headed/on-screen verify by Abett. First probe run also showed
  `requestAdapter high-performance=null | default=adapter`; later runs
  got `high-performance=adapter` — flaky headless adapter selection.
- Headless WebGPU canvas does NOT composite into CDP screenshots on this
  host (main stage looks blank in the PNG). Avatar visibility proof is
  the render-target READBACK panel: same GLB rendered through a fresh
  `WebGPURenderer` into a 440x440 target, pixels read back
  (`readRenderTargetPixelsAsync`), 79,084/193,600 non-background pixels
  (40.8%), painted to a 2D canvas — visible in the screenshot.
- effectiveFPS=2.0 is the A1 unfocused cap (250ms) in headless, NOT GPU
  throughput. Measured render cost: avg 1.53ms, p95 3.30ms per frame for
  this blob GLB. No 120 FPS claim.

### Run 2 — forced WebGL fallback (`cloud-webgl-fallback-proof.png`)

```
navigator.gpu=present forceWebGL=true
onStatus: WebGL fallback (forced) — WebGPU not used
onStatus: three-webgl-fallback active; GLB cloud.glb clips=[idle,talking,happy,thinking] morphMeshes=5
startThreeAvatar resolved in 93ms path=three-webgl-fallback backend=webgl
READBACK backend=webgl render+readback=63.5ms nonBackgroundPixels=79084/193600 (40.8%)
renderMs avg=1.26 p95=1.80 max=1.80
```

### Run 3 — backend cascade, WebGPU removed (`cloud-cascade-blockgpu-proof.png`)

`navigator.gpu` deleted in-page to simulate a no-WebGPU host; the real
fallback code path triggered:

```
CASCADE TRIGGER: navigator.gpu removed -> now undefined
navigator.gpu=MISSING forceWebGL=false
GPU TIER -> Tier 0 Low (unknown name, weak/absent limits -> Low)
onStatus: WebGPU unavailable (navigator.gpu missing) — WebGL fallback
onStatus: three-webgl-fallback active; GLB cloud.glb clips=[idle,talking,happy,thinking] morphMeshes=5
startThreeAvatar resolved in 82ms path=three-webgl-fallback backend=webgl
READBACK backend=webgl render+readback=223.1ms nonBackgroundPixels=79084/193600 (40.8%)
renderMs avg=0.94 p95=1.90 max=1.90
```

Cascade proven: Three.js WebGPURenderer -> WebGL2 fallback, labelled in
badge + status, avatar still renders (main canvas composites in WebGL,
visible in screenshot). Native cascade (wgpu Vulkan->DX12->Metal->GL) is
not my lane / not proven here.

## Addition 1 — Auto GPU tier detection (`gpu-tier.js`, prototype)

Pure classifier `classifyAdapter(info)` + `detectGpuTier()` (tries
high-performance -> default -> low-power -> fallback adapter). Name rules
per REFERENCE.md tier table; limits can demote, never promote; unknown
adapter with strong limits caps at Medium (never auto-High); fallback
adapter forces Tier 0. QualityConfig carries exactly: `lod_level`,
`render_scale` (+min/max), `use_ssss`, `bloom`, `max_active_morphs`,
`texture_max_dim` (+ skin mode, target fps, VRAM budget from the table).

Measured on this host (headless, adapter identity blank):

```
GPU TIER -> Tier 1 Medium (unknown name, strong limits -> Medium (never auto-High))
QualityConfig={"tier":1,"name":"Medium","lod_level":1,"render_scale":0.92,"render_scale_min":0.85,"render_scale_max":1,"use_ssss":false,"skin":"lut+micro-normal","bloom":"quarter-res","max_active_morphs":16,"texture_max_dim":2048,"target_fps":60,"vram_budget_mb":1200}
```

Classifier samples (unit inputs, logged in-page + node):

```
classify sample "NVIDIA GeForce RTX 4050 Laptop GPU" -> Tier 2 High lod=0 scale=1 ssss=true bloom=half-res-kawase morphs=52 tex=4096
classify sample "Intel(R) UHD Graphics 620" -> Tier 0 Low lod=2 scale=0.75 ssss=false bloom=none morphs=8 tex=1024
classify sample "Intel(R) Iris(R) Xe Graphics" -> Tier 1 Medium lod=1 scale=0.92 ssss=false bloom=quarter-res morphs=16 tex=2048
```

Node sample set also passed: Radeon 780M -> Tier 1, Apple M1 -> Tier 1,
SwiftShader (fallback) -> Tier 0, unknown weak-limits -> Tier 0.
Caveat: on Abett's real headed browser the adapter name should read
RTX 4050 -> Tier 2; headless identity blank is why this host classified
Medium. Manual Auto/Low/Medium/High override is Agent 5's settings UI;
config shape above is the contract.

## Addition 2 — Backend cascade proof

Done — Run 2 (forced) + Run 3 (navigator.gpu removed) above, screenshots
+ logs. Fallback is labelled, never silent.

## Addition 3 — Dynamic Resolution Scaling governor (`drs.js`, prototype)

`DynamicResolutionGovernor`: EMA frame time (alpha 0.1) vs 16.6ms target,
step down 0.05 when EMA > target*1.05, recover 0.02 when EMA <
target*0.85, 30-frame cooldown, scale clamped [0.65, 1.0]. UI stays
native/crisp; only the 3D viewport scales (`apply(renderer)` =
`setPixelRatio(dpr * scale)` integration point).

Measured logs:

```
DRS real frames (renderMs feed): emaMs=2.22 scale=0.94 (UI native crisp, 3D viewport only)
DRS sim heavy 28ms x200 -> scale=0.65 ema=28.00 steps=[0.95 -> 0.9 -> 0.85 -> 0.8 -> 0.75 -> 0.7 -> 0.65]
DRS sim recover 9ms x600 -> scale=1 ema=9.00 (step down 0.05, recover 0.02, clamp 0.65-1.0)
```

Real-frame feed uses renderMs (GPU/CPU render cost), not the A1-capped
interval. Governor is a prototype module — not yet wired into
`avatar-threejs.js` frame loop (that file is the integration owner's;
wiring = feed `onFrame.renderMs`, call `apply` on scale change).

## Files

Workspace (`~/workspace/avatar-5agents/agent1/`):
`REPORT.md`, `cloud-webgpu-proof.png`, `cloud-webgl-fallback-proof.png`,
`cloud-cascade-blockgpu-proof.png`, `log-cloud-webgpu.txt`,
`log-cloud-webgl.txt`, `log-cloud-cascade.txt`, `gpu-tier.js`, `drs.js`,
`proof.html`/`proof2.html`, `cdp-proof.mjs`.

Laptop evidence:
`/run/media/gypsy/frr/tara-build/evidence/avatar-threejs-integrate/agent1-integration/`
(harness + logs + PNGs) and screenshots copied to
`.../evidence/avatar-threejs-integrate/screenshots/agent1-integration/`.

No repo files changed by me, no commit/push, zero paid generation.
Disk at start: `/` 22G free, frr 33G free. HTTP proof server stopped.

---

# Addendum — HARD RULES + SHARED BUFFER CONTRACT confirmation (17:29 + 17:33 locks)

**CONTRACT CONFIRMED by Agent 1.** Read `CONTRACT.md` in full including the
ICT-FaceKit approval section. No merging done by me. My lane compliance:

1. **Shared buffer contract, exact, no variant** (`buffer-contract.js`):
   vertex interleaved stride 48B — position f32x3 @0, normal f32x3 @12,
   uv f32x2 @24, tangent f32x4 @32 (w=handedness); index u32; sparse
   morphIndex u32[] + morphDelta f32x3[] parallel; range table 52 x
   {offset,count}; weights f32[52]; active list u32[32] + activeCount,
   weight > 0.005, tier caps Low 8 / Mid 16 / High 32 (High morph cap in
   my QualityConfig corrected 52 -> 32 to match contract). ARKit-52 order
   table in code; tongueOut = zero-count slot. Normal/tangent morph
   deltas NOT in v1 — base normals kept, noted in log.
2. **WGSL packing** (`wgsl-morph.js`): 48B vertex read as flat
   `array<f32>` (12 floats/vertex = 3 x vec4<f32> equivalent);
   morphDelta 12B via flat `array<f32>` (3 floats/entry). NEVER
   `array<vec3<f32>>` (16B alignment explosion). Proven by compute
   dispatch + readback vs CPU, verbatim:
   `WGSL compute morph: flat array<f32> vertex stride 12 floats/48B, morphDelta flat 3 floats/12B, NEVER array<vec3<f32>>; active=5 dispatch+readback=7.50ms maxDiffVsCPU=0.00e+0 checksum=4283.130 adapterVendor=amd arch=rdna-2`
3. **Backend cascade**: WebGPURenderer -> automatic WebGL2 fallback proven
   (forced + navigator.gpu-removed runs, earlier section + contract
   cascade run: `WebGL renderer string: ANGLE (AMD, Vulkan 1.4.354 (AMD
   Radeon 660M (RADV REMBRANDT) (0x00001681)), radv)`,
   `renderer path=three-webgl-fallback backend=webgl`, drawCalls=8,
   activeTris=5280, fps=60.0).
4. **Native vs WASM explicit**: this proof = Three.js WebGPU/WebGL2 in
   browser (JS, NOT WASM). Rust+wgpu NATIVE desktop path stays in plan,
   NOT dropped, NOT proven here. Current app integration = bundled
   loopback page opened in system browser (`avatar_web.rs`, commit
   3001521 on feat/avatar-threejs-webgpu-integrate); native CPU renderer
   remains in-app fallback.
5. **DRS**: 3D canvas only (render_scale via pixel ratio), UI 100% native
   resolution. Governor log earlier section.
6. **V1 scope**: bust/head+shoulders only — renderer consumes whatever
   contract buffers Agent 2 supplies; test mesh below is the old GLB,
   pipeline proof only, shape rejected. No potato-head generation by me;
   no ICT data embedded by me (Agent 2 lane, MIT notice obligation noted).
7. **Proof (Rule 5)** — `proof3.html` headed Wayland Brave run,
   screenshots `contract-headed-front-high.png`,
   `contract-headed-three-quarter.png`, `contract-headed-wireframe.png`,
   `contract-headed-front-low.png` (front + 3/4 + wireframe + Low tier),
   Low/Mid/High switch + Smile/Talk/Blink sliders working (state logs
   below), GPU readback panel in every screenshot because CDP capture of
   the WebGPU canvas is intermittently blank on this host (one earlier
   headed run composited the live canvas directly; readback is the
   reliable evidence).

Verbatim contract-run log lines (headed, `log-contract-headed.txt`):

```
CONTRACT CONFIRMED (Abett lock 2026-12-14 17:29): vertex stride 48B pos f32x3@0 normal f32x3@12 uv f32x2@24 tangent f32x4@32; index u32; sparse morphIndex u32 + morphDelta f32x3; range table 52; weights f32[52]; active u32[32] >0.005 caps Low8/Mid16/High32; no variants
adapter via=high-performance vendor=amd architecture=rdna-2 device=(blank) description=(blank) isFallbackAdapter=undefined
adapter.limits maxTextureDimension2D=16384 maxBufferSize=4294967292 maxComputeWorkgroupSizeX=1024
renderer path=three-webgpu backend=webgpu
morph blink: sparse entries=1008 -> ARKit slots [eyeBlinkLeft, eyeBlinkRight] offset=0
morph mouthOpen: sparse entries=273 -> ARKit slots [jawOpen] offset=1008
morph smile: sparse entries=252 -> ARKit slots [mouthSmileLeft, mouthSmileRight] offset=1281
contract buffers: vertices=2936 indices=15840 tris=5280 morphEntries=1533
buffer bytes: vertex=140928 index=63360 morphIndex=6132 morphDelta=18396 rangeTable=416 weights=208 activeList=132 total=229572
state(driver) tier=2 High lod=0 render_scale=1 ssss=true bloom=half-res-kawase morphCap=32 tex=4096 view=front smile=0.8 talk=0.5 blink=0 activeMorphs=3 sparseTouched=777 morphApplyMs=0.20
state(driver) tier=2 High lod=0 render_scale=1 ssss=true bloom=half-res-kawase morphCap=32 tex=4096 view=three-quarter smile=0.8 talk=0.5 blink=0.9 activeMorphs=5 sparseTouched=2793 morphApplyMs=0.40
state(driver) tier=1 Medium lod=1 render_scale=0.92 ssss=false bloom=quarter-res morphCap=16 tex=2048 view=wireframe smile=0 talk=0 blink=0 activeMorphs=0 sparseTouched=0 morphApplyMs=0.00
state(driver) tier=0 Low lod=2 render_scale=0.75 ssss=false bloom=none morphCap=8 tex=1024 view=front smile=1 talk=1 blink=1 activeMorphs=5 sparseTouched=2793 morphApplyMs=0.00
stats fps=60.0 renderMs=0.60 drawCalls=2 activeTris=5281 jsHeap=35.6MB vram=not-exposed bufferBytes=229572
```

Measured: fps 60.0 (vsync-capped headed), renderMs 0.3-0.6, drawCalls=2
(WebGPU info.render delta; WebGL fallback reports 8 group draws),
activeTris=5281 (wireframe 10561), JS heap ~24-36MB, VRAM not exposed by
WebGPU page API (buffer footprint computed 229,572B, labelled computed).

## RTX 4050 final-proof blocker (honest, not SwiftShader)

All browser runs above are on the **AMD Radeon 660M iGPU (RADV REMBRANDT,
rdna-2)** — real hardware, NOT SwiftShader, but NOT the RTX 4050.
Attempts to force RTX: prime offload env (headed + headless) still
selected AMD; `VK_ICD_FILENAMES=nvidia_icd.json` broke ANGLE EGL init
(`eglInitialize: Internal Vulkan error (-7): A requested extension is not
supported`, WebGL context creation failed, ready=false —
`log-contract-rtx.txt`); browser stderr: `Failed loading library
associated with ICD JSON libGLX_nvidia.so.0`; `nvidia-smi` shows RTX 4050
Laptop GPU driver 620.73.04 but temperature `[GPU requires reset]`.
**Final RTX 4050 proof is BLOCKED until NVIDIA Vulkan ICD loads in the
browser** (driver/GPU reset likely needs Abett reboot or driver fix).
I do not claim RTX numbers. Re-run command once fixed: headed proof3
driver step sequence already automated (`cdp-proof3.mjs`, HEADED=1).

Files added: `buffer-contract.js`, `wgsl-morph.js`, `proof3.html`,
`cdp-proof3.mjs`, contract screenshots + `log-contract-*.txt` in
workspace and laptop evidence `agent1-integration/` +
`screenshots/agent1-integration/`.

## Headed non-CDP canvas check + RTX 4050 run (2026-12-14 17:53-18:02 CST, post-reboot)
Abett cold-rebooted; NVIDIA `[GPU requires reset]` cleared (temp 30-33C, driver 620.73.04). frr project disk NOT auto-mounted after reboot (udisksctl needs auth agent; not mounted by me) — harness served from /tmp/headed-root on laptop: workspace proof3 copy + prototypes/assets symlinked from `~/Documents/Projects/tara-m2m4-swarm25`. Evidence PNGs in workspace agent1/ (frr evidence copy pending disk mount).
- Wayland ozone headed Brave: window renders BLACK (screenshot `headed-brave-noncdp.png`) — `--ozone-platform=wayland is not compatible with Vulkan` compositor path. Main canvas NOT visible on Wayland.
- X11 ozone (Xwayland) headed Brave, NO CDP, portal GUI screenshot `headed-brave-noncdp-x11.png`: main WebGPU canvas VISIBLY renders (not readback-only), badge WebGPU, HUD backend=webgpu fps=60.0 renderMs=0.40 drawCalls=2 activeTris=5281 jsHeap=16.5MB. Brave GPU process on NVIDIA (nvidia-smi 115MiB).
- RTX prime-offload run (`headed-brave-noncdp-rtx3.png`, badge patched in harness copy to surface adapter): **WebGPU vendor=nvidia arch=lovelace** (= RTX 4050 Ada), backend=webgpu fps=60.4 renderMs=0.70 drawCalls=2 activeTris=5281 drsScale=0.92 jsHeap=16.6MB, VRAM not exposed by WebGPU page API. Auto tier still Mid (adapter name fields blank, vendor/arch only).
Verdict: audit check PASS on X11 ozone; Wayland ozone black-window is a real headed-display bug to route around (launch flag) or fix. Shape still rejected Cloud blob, pipeline proof only. No commit/push/merge.
