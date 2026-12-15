# Avatar materials & lighting (Agent 3 lane)

Owner files (distinct from integrator / shapes / animations / UI lanes):
`avatar-materials.js`, `avatar-materials.test.mjs`,
`avatar-materials-proof.html`, this file. Nothing else is touched;
`avatar-threejs.js` wiring belongs to the integrator.

## What was flat

- GLBs ship `MeshStandardMaterial` roughness 0.8 for every part and a pink
  body default (cloud.glb body ≈ `#ED5B6A`, cheek ≈ `#F48F9F`).
- `avatar-threejs.js` lit them with a white hemisphere at 1.6 + one white
  directional at 2.2: no tone mapping, no sRGB output setting, no shadows,
  no environment reflections. Result: washed, cheap-plastic look.

## The look (`avatar-materials.js`)

- Renderer: `ACESFilmicToneMapping`, exposure 1.0, `SRGBColorSpace`
  output, `PCFSoftShadowMap` shadows.
- Environment: PMREM from a RoomEnvironment-equivalent room scene
  (vendored three@0.187.0 has no `examples/jsm/environments/`; the local
  scene reproduces the RoomEnvironment contract — room box + emissive
  warm/cool/rim/bounce panels — and is consumed via
  `PMREMGenerator.fromScene()`, exactly like upstream). Guarded: if PMREM
  is unavailable on the active renderer, lights still carry the look.
  `scene.environmentIntensity = 0.45`.
- Lights: hemisphere 0.55 (Cloud sky / deep-green ground), warm key 2.6
  `#FFE3C2` casting PCFSoft shadow (1024 map, ±1.8 ortho box, normalBias
  0.025), cool fill 0.7 `#BFD9FF`, mint rim 1.25, warm bounce 0.35 from
  below-front.
- Contact shadow: radial-gradient blob (opacity 0.34) + `ShadowMaterial`
  catcher (0.2) sized/placed from the model world box.
- Materials (`MeshPhysicalMaterial`, classified by GLB part name):
  - body: palette colour, roughness 0.42, clearcoat 0.55, sheen 0.6
  - eye: `#141A24`, roughness 0.12, clearcoat 1.0
  - glint: roughness 0.12, clearcoat 1.0, white emissive 0.9
  - cheek: gradient alphaMap blush, transparent, opacity 0.5,
    depthWrite off (flat 0.38 fallback if the mesh has no UVs)
  - mouth: deep plum, roughness 0.38, clearcoat 0.35
  - unknown parts keep their authored colour, roughness 0.45 + sheen
  - authored maps (future textured GLBs) are preserved; colour maps get
    sRGB + anisotropy 8.
- Palette (no orange/pink body defaults): Cloud `#F4F7FB`, Bean
  `#7FB069`, plus muted companions for cube/droplet/frog/heart/pebble/
  star/triangle. Suggested stage background `#18202E`
  (`AVATAR_STAGE_BACKGROUND`) so near-white Cloud reads.

## Integrator wiring (avatar-threejs.js, ~4 lines)

```js
import { applyAvatarMaterialsAndLighting, characterFromGlbUrl }
  from './avatar-materials.js';
// delete the old HemisphereLight + DirectionalLight block, then after
// scene.add(model):
const avatarLook = applyAvatarMaterialsAndLighting(THREE, {
  renderer, scene, model, character: characterFromGlbUrl(glbUrl),
});
// in stop(): avatarLook.dispose();
```

Multi-model scenes: call the one-call helper once (it owns renderer +
environment + light rig), then `upgradeAvatarMaterials()` +
`attachContactShadow()` per extra model — see `avatar-materials-proof.html`.

## Verify

```sh
node --test prototypes/avatar-webgpu/avatar-materials.test.mjs
# visual: serve repo root, open
#   prototypes/avatar-webgpu/avatar-materials-proof.html?still=1
# (Cloud + Bean side by side; window.__proofReady flips after 5 frames)
```

No paid generation, no new vendored dependency, no CDN.
