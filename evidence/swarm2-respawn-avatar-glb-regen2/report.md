# SWARM2 RESPAWN — avatar GLB regen2 (premium shapes, regenerated once)

Date: 2026-12-14 ~18:22-18:40 CST. Credit 0. Release HOLD. Prod untouched.
Explicit parent approval received to run the merged avatar generator script
+ node tests inside a new own worktree despite the execution-risk flag.
No cargo (no slot/guard claim), no paid generation, no push, no binary side.

## Where

- Own worktree: `/run/media/gypsy/frr/tara-build/avatar-glb-regen2`
- Branch: `feat/swarm2-respawn-avatar-glb-regen2` from merged avatar-exec
  head `860226d` (shapes 5a5515e + animations b8dbacb + materials 860226d;
  script 252 lines inspected before running).
- Design source: `evidence/swarm2-1800-avatar-design/DESIGN.md`
  (sha b1eacad2dbec per STATE).

## What changed

`scripts/build-avatar-pack.py` 252 -> 486 lines, upgraded to DESIGN.md:

- Cloud: 7 unequal lobes (radii 0.30-0.52, spread 1.73:1) + core as ONE
  SDF smooth-union mesh (smin k=0.10), soft flat base, lavender underside,
  one gold star pin (metallic 0.65). No overlapping puff meshes / seams.
  Body W:H measured 1.30 (design 1.25).
- Bean: kidney dent deepened, 6-degree lean, two-leaf unequal sprout,
  cream belly offset to dent, darker foot nubs, sage palette. W:H 0.76
  (design 0.78).
- Frog: eye domes + cheek pouches in one SDF mesh, eyes in domes 15%
  larger, cream belly, splayed feet with 3 toe beans each, teal identity
  palette #8FE0B4/#3FA97C/#256B4C (was generic green). W:H 1.24.
- Star: rounded-tip profile (outer:inner 1:0.60, t^0.62 spline-like tips),
  radial glow-core vertex gradient, purple bow #8B5CF6 (single accent),
  5 sparkle freckles, face clamped inside central pentagon.
- One face system all 9: inset plum-gradient eyes with socket shadow ring,
  DUAL glint (large upper-left + small lower-right), blush as radial
  gradient decal disc (vertex alpha falloff + UVs, alphaMode BLEND,
  depthWrite false in extras) — pill blush geometry deleted; mouth is a
  smile arc tube (slit deleted) with tongue tucked inside, morphing out
  on mouthOpen.
- Bodies bake 3-stop vertex gradient (COLOR_0, white base factor);
  material factors premium: body roughness 0.44 (was 0.8), eye/glint 0.08,
  accessory 0.30, cheek alpha 0.55. Per-shape design palettes for all 9.
- Pack contract unchanged: 9 names, clips idle/talking/happy/thinking,
  morphs blink/mouthOpen/smile on 8 face meshes per GLB, sockets kept.
  avatar_web.rs allowlist needs no change.
- `avatar-materials.js`: body/eye meshes with COLOR_0 now render with
  vertexColors + white multiplier (authored gradient survives Three.js);
  flat legacy GLBs still get forced palette. Frog/star/bean/cloud palette
  + blush updated to DESIGN.md. +1 node test for the vertex-gradient path.

Generator was iterated locally on the VM for shape QA; the laptop pack was
regenerated exactly once from the final script (3.4s), and laptop GLB
sha256 match the local final hashes byte-for-byte.

## Regenerated pack (once, on laptop)

| GLB | bytes | sha256 (first 16) |
|---|---|---|
| bean | 424476 | 3b46debd4967b4f7 |
| cloud | 368304 | ebf4691a10d43e66 |
| cube | 347876 | 2fefc897fba9d371 |
| droplet | 347800 | 3c6b608fc91db9df |
| frog | 462556 | c5fc860ea0cbdca5 |
| heart | 347800 | fbf9fdc3999bf965 |
| pebble | 347876 | 14348a45512c1a3f |
| star | 409716 | 7f260f7e0f3afebd |
| triangle | 347808 | 3227c329d2251f74 |

Size note: ~348-463K each (was 161-181K) — vertex colors, socket/glint/
accessory meshes and 8 morph sets. Embedded binary grows ~1.9MB; integrator
may want a density trim pass if bundle size matters.

## Tests (laptop, node v22.22.1)

`node --check avatar-materials.js` OK. `node --test` animations +
materials + frame-budget: **18/18 pass, 0 fail** (incl. new regen2
vertex-gradient test). avatar-style.test.mjs does not exist at 860226d
(it was uncommitted in the avatar-exec worktree). Cargo NOT run.

## Previews (evidence/swarm2-respawn-avatar-glb-regen2/)

Rendered on the laptop from the shipped GLBs by `preview.py` (PIL software
renderer, labelled in-image "not Three.js"): `preview-front-34.png`
(Bean/Cloud/Frog/Star front + 3/4), `preview-widget.png` (160/96/72 +
grayscale 72), `preview-all9-front.png`. Three.js/headed proof NOT run in
this lane (headed serialize + guard); owed by integrator/QA lane.

## Anti-mediocre checklist (DESIGN.md 12 gates)

1. Silhouette 72px + grayscale — PASS (widget sheet: bean sprout/dent,
   cloud flat base+pin, frog domes, star points all read at 72 + gray).
2. No facets/union seams 400% — PASS by construction (single SDF mesh
   cloud/frog/heart; smooth normals); PIL preview shows no seams. Three.js
   400% zoom still owed.
3. No equal-radius repetition — PASS (cloud radii spread 1.73:1; frog
   toes excepted per design).
4. Inset eyes + socket + dual glint consistent — PASS (all 9, front+3/4).
5. Blush gradient decal inside silhouette front+3/4 — PASS (decal disc,
   vertex-alpha falloff; inside at both angles in preview).
6. Mouth smile/open/o, no slit — PASS (arc tube; tongue morphs on open).
7. 3-stop gradient + rim + underside, no flat hue — PASS in GLB (COLOR_0
   gradient + cloud lavender underside + star glow core); rim is
   renderer-side (materials lane sheen/clearcoat, vertexColors wired).
8. One signature accessory max, purple <=1 — PASS (sprout / gold pin /
   feet+toes / purple bow; purple only on star bow).
9. Face not wrapping curvature; star face in pentagon — PASS in preview.
10. Palette contrast vs #171B33, cloud not blown — PASS in preview
    (pearl cloud reads against dark card, not pure white at key side);
    numeric luminance check not run.
11. Bean!=egg, Cloud!=star-blob, Frog!=Bean, Star!=clip-art — PASS
    (dent+sprout, lobes+flat base, domes+feet+teal, rounded tips+glow).
12. Proof matrix native + Three.js labelled — PARTIAL: front/3-4/widget
    160/96/72 + grayscale done (PIL, labelled); happy/thinking poses and
    Three.js/headed backend proof OWED. Do not claim gate 12 closed.

Verdict: shapes lane premium-pass on gates 1-11 by preview + construction;
gate 12 partial. Companion presets only — not the locked human Maya bust.
Integration: cherry-pick this branch tip; conflicts expected only where
avatar-exec/fixer lanes also touched avatar-materials.js. GLBs must come
from this regen (never take a binary side from anim/materials lanes).
