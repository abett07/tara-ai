# SWARM2 RESPAWN — avatar materials headed verifier (2026-12-14 18:21–18:28 CST)

Verdict: PASS-scoped. PMREM environment is live on the real WebGPU backend
and on the forced WebGL fallback, visually verified in headed screenshots.
Narrow color-swatch wrap fix landed on own branch. Native Rune studio
screenshot + cargo still owed (guard FAIL, no slot claimed).

## Branch / base
- Base: `feat/avatar-fixer-1800-task5` @ `3f85d26` (node 19/19 retained claim)
- Own branch: `feat/swarm2-respawn-avatar-materials-headed`
- Worktree: `/run/media/gypsy/frr/tara-build/avatar-materials-headed-respawn`

## Narrow swatch wrap fix (`src/ui/dialogs.rs`, avatar_studio)
- Before: width<500 shrank 8 swatches to 29px (sub-44 touch target).
- After: `per_row = if width < 500.0 { 4 } else { 8 }`, palette is a `col`
  of `row`s via `COLORS.chunks(per_row)`, every swatch `size = 44.0`,
  radiogroup/radio roles, keys `avatar-color-{i}`, labels, checked state,
  on_press/on_key unchanged. Index `i = row_i * per_row + j`.
- New wiring pin: no `29.0` in avatar_studio, per_row/chunks/44.0 present.
- NOT compile-proven: cargo not run (guard). Source + node pin only.

## Tests (node only)
- `node --check avatar-threejs.js`, `node --check avatar-materials.js` ok
- `node --test avatar-materials.test.mjs avatar-wiring.test.mjs
  frame-budget.test.mjs` — 20/20 pass (19 base + 1 new swatch pin)

## Headed serialize
- Waited out other headed lanes (Brave 9333 Bean/stillroom 18:20,
  9334 human, swarm2-avatar-brave2 9471) before claiming; STATE CLAIM
  appended before GUI. Guard at claim: MemAvailable 4.38GiB (<6GiB),
  load 28.2 — no cargo, light headed only.
- Method: headed Brave X11 ozone (DISPLAY :0 + mutter Xwayland auth),
  PRIME offload + NVIDIA Vulkan ICD env, `--enable-unsafe-webgpu
  --use-angle=vulkan`, own worktree served loopback :18766, CDP :9477
  for navigation/extraction/capture (capture is CDP page capture of the
  headed window, not a compositor/portal shot — labelled honestly).
  First launch failed NO_CDP (missing XAUTHORITY); fixed by discovering
  `.mutter-Xwaylandauth.*`, reran once.
- Runner preserved: `run-headed.mjs` in this evidence dir.

## Results (result.json, verbatim status)
| shot | path/backend | env | materials | adapter |
|---|---|---|---|---|
| studio-cloud-webgpu.png (334049B) | three-webgpu/webgpu | pmrem (envOk true) | 8 | nvidia/lovelace, isFallbackAdapter=false, device/description blank |
| studio-bean-webgpu.png (338102B) | three-webgpu/webgpu | pmrem | 8 | same |
| studio-cloud-webgl-forced.png (335405B) | three-webgl-fallback/webgl | pmrem | 8 | same |
| threejs-proto-cloud.png (50803B) | three-webgpu/webgpu | pmrem | 8 | same |

Status line example: `three-webgpu active; GLB cloud.glb
clips=[idle,talking,happy,thinking] morphMeshes=5 materials=8 env=pmrem`.
Badge honestly labels WebGPU vs WebGL fallback. Body colors: Cloud
#F4F7FB, Bean #7FB069 (palette anchors).

Visual check (all three studio shots read back): gradient premium card,
pearl Cloud / sage Bean with specular highlight, gradient blush, contact
shadow, 44px character/pose pills, status text legible. Shape quality
itself (Cloud blob / Bean egg) is the pre-existing GLB, not judged here.

Honest caveats:
- WebGL-forced run logged repeated GL framebuffer errors in brave.log
  (glFramebufferTexture2D / incomplete framebuffer) yet the captured
  frame renders correctly; PMREM reported ok. Flagged, not hidden.
- `hasFocus=false`, visibility=visible (headed window unfocused; frame
  budget unfocused cap applied). No FPS claim made.
- Native Rune avatar-studio dialog (gradient/glow + new swatch rows) NOT
  screenshot-proven; needs cargo slot + guard PASS x2, then headed native.
- No cargo, no merge/push/deploy. Credit 0, release HOLD, prod untouched.

## Evidence
This dir: report.md, result.json, brave.log, run-headed.mjs, 4 PNGs,
sha256sums.txt. Workspace mirror: `~/workspace/avatar-materials-headed/`.
