# MAYA human bust — SWARM2-1800 Task5 human lane (prototype)

Reference lock: adult female Maya — messy dark-brown top bun + loose strands,
freckles, brown/amber eyes, neon-purple hoop earrings, black techwear hoodie
with purple emissive piping. Bean/Cloud blob shapes are rejected and are not
the default here. Compact circular chat widget is the primary layout
(140px desktop right rail, 80px mobile header pill); studio is the secondary
modal for presets/quality/wireframe proof.

## What this is

- ICT-FaceKit (MIT, Copyright (c) 2020 USC Institute for Creative
  Technologies; notice in `ict/THIRD_PARTY_LICENSES.md`) real human topology,
  52 ARKit blendshapes as sparse morphs (48B vertex stride, u32 index,
  morphIndex+morphDelta parallel arrays, 52-entry range table, tongueOut
  zero-count slot). Plain-text OBJ route only; no ICT code executed.
- LOD0 28,911 verts / 52,220 tris, LOD1 16,000 tris, LOD2 6,000 tris
  (measured, `ict/manifest.json`). Buffers are pre-prune and carry no Maya
  identity bake yet — generic ICT neutral proportions, labelled honestly.
- Dual-layer eyes (parallax amber iris + cornea shell), merged top-bun hair
  cards (1 draw call, Kajiya-Kay TSL), brows, draped hoodie collar, HDR
  purple piping + hoop earrings, skin LUT + SH, freckle/lip tint in shader.
  10 meshes total (<15 draw-call budget).
- Served by the existing `src/avatar_web.rs` loopback exact-match allowlist
  (3001521 harness): every file below is an `ASSETS` entry, compiled in with
  `include_bytes!`, no CDN, no filesystem fetch. Renderer badge is derived
  from the real backend (`three-webgpu` / `three-webgl-fallback` /
  `fallback-2d`), never faked.
- Native Rust+Rune+wgpu in-app rendering (256x256 offscreen sidebar/header)
  remains the prioritized daily-chat path; this page is the browser proof
  surface, not a silent replacement. Cargo proof for the allowlist wiring is
  gated on the heavy slot + disk guard; `avatar-human.test.mjs` proves
  allowlist/file/fetch parity under node meanwhile.

## Modes (URL params)

`?mode=widget|widget-mobile|studio&tier=low|mid|high&lod=0|1|2`
`&view=front|three-quarter|wire&state=connected|talking|thinking`
`&smile=&talk=&blink=` (0..1) `&preset=maya|kabir|lin|marcus` (accent only,
same bust) `&renderer=webgl` forces WebGL2 backend `&idle=0` deterministic.

Default: widget Low/LOD2, studio High/LOD0. Tier 0: backdrop-filter off,
DRS 0.65 canvas-only. Measured FPS/draws/tris/heap are reported live in
`window.__result`; concept-sheet numbers are never reported as measured.

## Known gaps vs reference (honest)

No full body / cargo pants / sneakers / backpack / gloves (V1 bust scope),
no Maya identity bake, Kabir/Lin/Marcus are accent-only, hair is cards (not
strands), no cloth sim, no lip-sync audio pipeline, native wgpu widget not
yet wired in-app. See evidence report for the scored percentage.
