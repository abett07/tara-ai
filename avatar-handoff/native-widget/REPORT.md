# Native Widget Lane — Rust + wgpu Circular Companion (spike)

Date: 2026-12-14 · Native desktop path (NOT WASM, NOT browser). Contract confirmed:
48B vertex stride, u32 indices, sparse morphIndex+morphDelta flat arrays, 52 range
table, ICT-FaceKit MIT buffers only (assets/THIRD_PARTY_LICENSES.md), no math face,
no commit/push/merge, T.A.R.A. repo untouched (spike crate in evidence dir).

## What runs
- Standalone crate `tara-native-widget` (wgpu 30.0.2 — same as T.A.R.A. Cargo.lock —
  winit 0.30.13), built + run on laptop gypsy-Nitro-ANV15-41, native Wayland window
  960×640 presented via wgpu surface (Vulkan).
- Two 256×256 offscreen render targets: LOD1 (21,442 verts / 16,000 tris) for the
  140px desktop rail widget, LOD2 (12,618 verts / 6,000 tris) for the 80px mobile
  header pill. Circular mask + state glow ring in composite shader:
  Connected=green, Talking=purple pulse, Thinking=amber (cycles in spike).
- Sparse morphs CPU-evaluated from contract buffers each frame (flat f32 arrays):
  jawOpen talking envelope, mouthSmile 0.72, eyeBlink periodic, head tilt/nod.
  GPU compute morph is Agent 1's proven lane; CPU path here is the WebGL2/low-end
  style fallback and the frame cost driver (see below).
- Skin: Agent 3 pre-integrated LUT texture, 1 fetch, + SH-ish ambient + strong
  purple silhouette rim for small-circle readability. No SSSS/micro-pore passes.
- Layout mock drawn natively in composite shader (chat bars, right rail, header,
  name/status bars) — proves widget-in-chat framing, not the real Rune UI yet.
  Integration point: same 256×256 target blitted into Rune sidebar/header.

## Measured proof (run.log, RTX 4050)
```
buffers lod1 verts=21442 tris=16000 morphEntries=161979 ranges=52 lod2 verts=12618 tris=6000 morphEntries=93815
adapter name=NVIDIA GeForce RTX 4050 Laptop GPU vendor=4318 device=10401 backend=Vulkan type=DiscreteGpu
proof frames=240 wall_s=4.71 fps_wall=51.0 frame_ms_avg=19.61 p95=35.88 drawCalls=4 tris=22000 backing=256x256 desktop=140px mobile=80px
```
Screenshots: composite.png (140px rail + 80px header widgets in chat layout),
head256.png (256 backing buffer, jawOpen+smile+blink active). Composite is GPU
readback of the exact texture also presented to the native window; no OS screenshot
tool exists on the laptop (no gnome-screenshot/grim/ffmpeg), so no desktop capture.

FPS honesty: 51 FPS wall includes vsync present + per-frame CPU deform + full
48B buffer re-upload of BOTH LODs + poll-wait serialization. Production path:
render only the visible LOD, GPU compute morph (Agent 1), no poll-wait → headroom
is large; not claimed until measured.

## Honest gaps / blockers
1. **Bald, no eyes/collar yet** — Agent 3 assets (dual-layer eyes, hair cards,
   hoodie collar) are Three.js/TSL; native port pending. Rule 2 not satisfied by
   this spike alone; framing reserves head+bun+collar space.
2. **Pruned LOD2 not yet delivered** — Agent 2 prune (~3.5–4k verts) + Maya identity
   bake pending at run time; spike used current LOD2 (12,618 verts). Swap is a
   file replace; re-verify smooth normals on the pruned set before adopting.
3. Not yet inside Rune sidebar — standalone winit window proving the wgpu target,
   buffer contract, and framing. Rune embed = texture/view handoff in app shell.
4. Disk: laptop root 13G free (<15G rule), frr 22G free; build target kept on frr.
