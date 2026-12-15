# Integrated V1 Bust Proof — INTERIM (final pending pruned Maya buffers)
Date: 2026-12-14 ~18:10 CST. Status: page + capture harness READY, final proof NOT locked.

## Ready
- `index.html`: studio modal + widget (140px desktop right rail, name+status+glow ring) + widget-mobile (80px pill). ICT bust + Agent3 TSL eyes/hair-merged/collar/piping/hoops (9 meshes studio, 8 widget, <15 draw calls target), Agent4 sparse morphs, WebGPURenderer primary / WebGL2 fallback logged, Tier0 backdrop-filter OFF rgba(16,18,26,0.92)+1px border, DRS canvas-only 0.65/0.85/1.0, params mode/state/tier/lod/view/smile/talk/blink, window.__result + INTEGRATED logs.
- `capture.mjs`: 17-shot matrix (studio RTX-high LOD0, AMD-low LOD2, AMD-mid LOD1 front/34/wire; widget desktop+mobile talking/thinking both GPUs), smile .7 talk .85 blink .65, probe-gated GPU selection, X11 ozone headed route, evidence in workspace (frr not mounted post-reboot).
- GPU selection verified live: RTX WebGPU vendor=nvidia architecture=lovelace; AMD vendor=amd rdna-2. NOTE: iGPU is Radeon 660M (0x1681, Ryzen 7535HS), not 680M — filenames keep tasked label, logs record real string. Agent1 headed check PASS RTX 60.4 FPS.
- Mechanics test 17/17 ok on Agent5 app (capture-test-agent5/, NOT final proof).
- Vendor three on laptop: /home/gypsy/agent3-fix/vendor/three/build/ (three.webgpu.js etc) — copy into integrated/vendor before serving.

## Pending (blockers to final)
1. Pruned Maya buffers not landed (checked 18:05-18:10 CST): agent2/build still 17:46-17:48 CST, LOD2 12,618 verts, no Maya identity bake. Agent2 fixes running (LOD prune ~3.5-4k LOD2, smooth normals, Maya bake). Old-buffer shots must NOT be presented as final.
2. TSL runtime compile on integrated page unverified until vendor supplied + served on laptop.

## Final run (when pruned Maya lands)
Copy new buffers to integrated/ict (verify manifest/hash), copy vendor three, serve HTTP on laptop, `node capture.mjs <baseUrl> <outDir>`, verify adapter strings + jawOpen/mouthSmile/eyeBlink on LOD0/1/2 + widget shots, update this report with measured table. Rust+wgpu native path retained, not WASM, not dropped.
