// Avatar materials + lighting (Agent 3, materials/lighting lane, 2026-12-14).
//
// Fixes the flat/cheap look of the GLB prototype: the shipped GLBs carry
// roughness 0.8 MeshStandardMaterial everywhere, a pink body default
// (cloud.glb body baseColorFactor ~= #ED5B6A), and avatar-threejs.js lit
// them with one white hemisphere (1.6) + one white directional (2.2), no
// tone mapping, no shadows, no environment. This module is the whole look
// in one dependency-injected file so the integrator lane owns the wiring
// in avatar-threejs.js and this lane touches no shared file:
//
//   import { applyAvatarMaterialsAndLighting, characterFromGlbUrl }
//     from './avatar-materials.js';
//   // delete the old HemisphereLight/DirectionalLight block, then after
//   // scene.add(model):
//   const avatarLook = applyAvatarMaterialsAndLighting(THREE, {
//     renderer, scene, model, character: characterFromGlbUrl(glbUrl),
//   });
//   // in stop(): avatarLook.dispose();
//
// THREE is passed in (never imported) so the pure spec/palette/classifier
// logic is unit-testable under plain node (avatar-materials.test.mjs).
//
// RoomEnvironment note: vendored three@0.187.0 in this repo ships only
// examples/jsm/{loaders,utils} — there is no
// examples/jsm/environments/RoomEnvironment.js to import, and no CDN is
// allowed at runtime. createRoomEnvironmentScene() therefore reproduces
// the RoomEnvironment contract (a small room box + emissive area panels)
// locally and feeds it to PMREMGenerator.fromScene(), which is exactly how
// RoomEnvironment itself is consumed. If the integrator later vendors the
// upstream file, swap that one function; nothing else changes.

// ---------------------------------------------------------------- palette
// No orange/pink body defaults. Cloud and Bean are the owner-specified
// anchors; the rest are muted, non-orange/pink companions in the same
// register. `sheen` is the fresnel rim tint, `blush` the cheek tint.
export const AVATAR_PALETTES = Object.freeze({
  cloud:    { body: '#F4F7FB', sheen: '#DCE9F7', blush: '#FFB3C7' },
  bean:     { body: '#7FB069', sheen: '#B9D99A', blush: '#FF9E9E' },
  cube:     { body: '#7C8DB5', sheen: '#C3CFE8', blush: '#D9A0A8' },
  droplet:  { body: '#5FA8D3', sheen: '#BFE0F2', blush: '#DFA6B0' },
  frog:     { body: '#3FA97C', sheen: '#8FE0B4', blush: '#FFA8A8' },
  heart:    { body: '#A63D40', sheen: '#E0A3A0', blush: '#C97B7E' },
  pebble:   { body: '#9AA3AD', sheen: '#D5DBE1', blush: '#D9A6A6' },
  star:     { body: '#FFD166', sheen: '#FFE9AE', blush: '#FF9E7A' },
  triangle: { body: '#7D6BA8', sheen: '#CFC2E8', blush: '#D9A0B4' },
});
export const DEFAULT_CHARACTER = 'cloud';
// Suggested stage colour for the integrator/UI lane (not forced here):
// deep slate makes the near-white Cloud body read instead of blowing out.
export const AVATAR_STAGE_BACKGROUND = '#18202E';

export function paletteForCharacter(name) {
  return AVATAR_PALETTES[name] ?? AVATAR_PALETTES[DEFAULT_CHARACTER];
}

export function characterFromGlbUrl(url) {
  const base = String(url ?? '').split('/').pop() ?? '';
  const name = base.replace(/\.glb$/i, '').toLowerCase();
  return name in AVATAR_PALETTES ? name : DEFAULT_CHARACTER;
}

// ------------------------------------------------------------------- spec
export const LIGHTING_SPEC = Object.freeze({
  toneMapping: 'ACESFilmicToneMapping',
  outputColorSpace: 'SRGBColorSpace',
  exposure: 1.0,
  shadowMapType: 'PCFSoftShadowMap',
  environmentIntensity: 0.45,
  hemisphere: { sky: '#F4F7FB', ground: '#46584A', intensity: 0.55 },
  key:  { color: '#FFE3C2', intensity: 2.6, position: [2.5, 3.5, 4.0], castShadow: true },
  fill: { color: '#BFD9FF', intensity: 0.7, position: [-3.0, 1.5, 2.5] },
  rim:  { color: '#D8F0E2', intensity: 1.25, position: [-2.0, 2.5, -3.0] },
  bounce: { color: '#FFE9D2', intensity: 0.35, position: [0.0, -2.5, 2.5] },
  contactShadowOpacity: 0.34,
  shadowCatcherOpacity: 0.2,
});

export const MATERIAL_SPEC = Object.freeze({
  body: {
    roughness: 0.42, metalness: 0.0,
    clearcoat: 0.55, clearcoatRoughness: 0.35,
    sheen: 0.6, sheenRoughness: 0.55,
    specularIntensity: 0.45, envMapIntensity: 0.7, ior: 1.4,
  },
  eye: {
    color: '#141A24', roughness: 0.12, metalness: 0.0,
    clearcoat: 1.0, clearcoatRoughness: 0.08,
    specularIntensity: 0.9, envMapIntensity: 1.1, ior: 1.45,
  },
  glint: {
    color: '#FFFFFF', roughness: 0.12, metalness: 0.0,
    clearcoat: 1.0, clearcoatRoughness: 0.05,
    emissive: '#FFFFFF', emissiveIntensity: 0.9, envMapIntensity: 1.0,
  },
  cheek: {
    roughness: 0.6, metalness: 0.0, clearcoat: 0.15,
    transparent: true, opacity: 0.5, depthWrite: false,
    envMapIntensity: 0.35,
  },
  mouth: {
    color: '#5A3A44', roughness: 0.38, metalness: 0.0,
    clearcoat: 0.35, clearcoatRoughness: 0.3, envMapIntensity: 0.6,
  },
  other: {
    roughness: 0.45, metalness: 0.0,
    clearcoat: 0.4, clearcoatRoughness: 0.35,
    sheen: 0.3, sheenRoughness: 0.6, envMapIntensity: 0.65,
  },
});

// ------------------------------------------------------------- classifier
// GLB part/material names today: body, eye_left/right, glint_left/right,
// cheek_left/right, mouth. Order matters: glint before eye (glint meshes
// sit on the eye), cheek/blush before body.
export function classifyAvatarPart(meshName, materialName) {
  const key = `${meshName ?? ''} ${materialName ?? ''}`.toLowerCase();
  if (key.includes('glint') || key.includes('highlight')) return 'glint';
  if (key.includes('eye') || key.includes('pupil') || key.includes('iris')) return 'eye';
  if (key.includes('cheek') || key.includes('blush')) return 'cheek';
  if (key.includes('mouth') || key.includes('lip')) return 'mouth';
  if (key.includes('body') || key.includes('head') || key.includes('skin')) return 'body';
  return 'other';
}

// --------------------------------------------------------------- renderer
export function configureAvatarRenderer(THREE, renderer, { exposure = LIGHTING_SPEC.exposure } = {}) {
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = exposure;
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  if (renderer.shadowMap) {
    renderer.shadowMap.enabled = true;
    renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  }
  return renderer;
}

// ------------------------------------------------------------ environment
// RoomEnvironment-equivalent scene: inverted room box + emissive panels
// (big soft key panel overhead-left, cool strip right, warm strip low).
// Panel brightness is in the emissive colour multiplier, as upstream does.
export function createRoomEnvironmentScene(THREE) {
  const scene = new THREE.Scene();
  const room = new THREE.Mesh(
    new THREE.BoxGeometry(10, 6, 10),
    new THREE.MeshStandardMaterial({ color: '#8A94A3', roughness: 1, metalness: 0, side: THREE.BackSide }),
  );
  room.position.y = 1.5;
  scene.add(room);
  const panel = (w, h, color, intensity, pos, lookAtOrigin = true) => {
    const mat = new THREE.MeshBasicMaterial({ color });
    mat.color.multiplyScalar(intensity);
    const mesh = new THREE.Mesh(new THREE.PlaneGeometry(w, h), mat);
    mesh.position.set(...pos);
    if (lookAtOrigin) mesh.lookAt(0, 0, 0);
    scene.add(mesh);
    return mesh;
  };
  panel(5, 3, '#FFF2E0', 6, [-3, 4, 2]);   // warm key softbox
  panel(4, 2, '#DCEBFF', 4, [4, 2, 1]);    // cool fill strip
  panel(6, 1.5, '#E8F5EA', 2.5, [0, 1, -4.5]); // bean-tinted rim strip
  panel(5, 2, '#FFE9D2', 1.6, [0, -2.5, 3]);   // floor bounce
  return scene;
}

// PMREM the room into scene.environment. Guarded: if PMREM is unavailable
// on the active renderer (e.g. a WebGPU build without it), lighting still
// carries the look and the caller gets { ok:false, error } to log.
export function applyAvatarEnvironment(THREE, renderer, scene) {
  try {
    const pmrem = new THREE.PMREMGenerator(renderer);
    const envScene = createRoomEnvironmentScene(THREE);
    const texture = pmrem.fromScene(envScene, 0.04).texture;
    scene.environment = texture;
    scene.environmentIntensity = LIGHTING_SPEC.environmentIntensity;
    pmrem.dispose();
    return { ok: true, texture };
  } catch (error) {
    return { ok: false, error };
  }
}

// ----------------------------------------------------------------- lights
export function addAvatarLighting(THREE, scene) {
  const s = LIGHTING_SPEC;
  const hemi = new THREE.HemisphereLight(s.hemisphere.sky, s.hemisphere.ground, s.hemisphere.intensity);
  const key = new THREE.DirectionalLight(s.key.color, s.key.intensity);
  key.position.set(...s.key.position);
  key.castShadow = true;
  key.shadow.mapSize.set(1024, 1024);
  Object.assign(key.shadow.camera, { left: -1.8, right: 1.8, top: 1.8, bottom: -1.8, near: 0.5, far: 12 });
  key.shadow.camera.updateProjectionMatrix?.();
  key.shadow.bias = -0.00015;
  key.shadow.normalBias = 0.025;
  const fill = new THREE.DirectionalLight(s.fill.color, s.fill.intensity);
  fill.position.set(...s.fill.position);
  const rim = new THREE.DirectionalLight(s.rim.color, s.rim.intensity);
  rim.position.set(...s.rim.position);
  const bounce = new THREE.DirectionalLight(s.bounce.color, s.bounce.intensity);
  bounce.position.set(...s.bounce.position);
  const lights = { hemi, key, fill, rim, bounce };
  for (const light of Object.values(lights)) scene.add(light);
  return {
    ...lights,
    dispose() {
      for (const light of Object.values(lights)) {
        scene.remove(light);
        light.dispose?.();
      }
    },
  };
}

// ---------------------------------------------------------- contact shadow
// Radial-gradient DataTexture (no DOM canvas needed, node-testable).
// rgb is the shadow tint; alpha falls off with a smoothstep edge so the
// blob reads as soft occlusion, not a hard disc.
export function radialGradientTexture(THREE, size = 128) {
  const data = new Uint8Array(size * size * 4);
  const c = (size - 1) / 2;
  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      const d = Math.min(1, Math.hypot(x - c, y - c) / c);
      const a = Math.round(255 * (1 - d) * (1 - d) * (3 - 2 * (1 - d)));
      const i = (y * size + x) * 4;
      data[i] = 11; data[i + 1] = 18; data[i + 2] = 32; data[i + 3] = a;
    }
  }
  const tex = new THREE.DataTexture(data, size, size);
  tex.needsUpdate = true;
  return tex;
}

// Blob (fake AO grounding) + ShadowMaterial catcher (real PCFSoft shadow
// from the key light) as one group the integrator can position/dispose.
export function createContactShadow(THREE, { radius = 1.05 } = {}) {
  const group = new THREE.Group();
  const blobTex = radialGradientTexture(THREE);
  const blob = new THREE.Mesh(
    new THREE.CircleGeometry(radius, 48),
    new THREE.MeshBasicMaterial({
      map: blobTex, transparent: true, depthWrite: false,
      opacity: LIGHTING_SPEC.contactShadowOpacity,
    }),
  );
  blob.rotation.x = -Math.PI / 2;
  blob.renderOrder = 1;
  const catcher = new THREE.Mesh(
    new THREE.PlaneGeometry(radius * 6, radius * 6),
    new THREE.ShadowMaterial({ opacity: LIGHTING_SPEC.shadowCatcherOpacity }),
  );
  catcher.rotation.x = -Math.PI / 2;
  catcher.position.y = 0.002;
  catcher.receiveShadow = true;
  group.add(blob);
  group.add(catcher);
  group.userData.dispose = () => {
    blob.geometry.dispose(); blob.material.dispose(); blobTex.dispose();
    catcher.geometry.dispose(); catcher.material.dispose();
  };
  return group;
}

// Size/place the contact shadow from the model's world box. Call after the
// model is scaled/positioned (and after scene.add(model)).
export function attachContactShadow(THREE, scene, model) {
  model.updateWorldMatrix?.(true, true);
  const box = new THREE.Box3().setFromObject(model);
  const size = box.getSize(new THREE.Vector3());
  const center = box.getCenter(new THREE.Vector3());
  const radius = Math.max(size.x, size.z, 0.2) * 0.62;
  const shadow = createContactShadow(THREE, { radius });
  shadow.position.set(center.x, box.min.y + 0.01, center.z);
  scene.add(shadow);
  return shadow;
}

// -------------------------------------------------------------- materials
function blushAlphaTexture(THREE) {
  // Alpha-only radial gradient for the cheek alphaMap (green channel is
  // what three samples for alphaMap; fill all channels identically).
  const size = 128;
  const data = new Uint8Array(size * size * 4);
  const c = (size - 1) / 2;
  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      const d = Math.min(1, Math.hypot(x - c, y - c) / c);
      const a = Math.round(255 * Math.max(0, 1 - d * d));
      const i = (y * size + x) * 4;
      data[i] = a; data[i + 1] = a; data[i + 2] = a; data[i + 3] = 255;
    }
  }
  const tex = new THREE.DataTexture(data, size, size);
  tex.needsUpdate = true;
  return tex;
}

function physicalMaterial(THREE, role, palette, original, { anisotropy = 8, hasUv = true, hasColor = false, blushTex = null } = {}) {
  const spec = { ...MATERIAL_SPEC[role] };
  if (role === 'body') {
    // Regen2 GLBs bake a 3-stop vertex gradient; white multiplier keeps it.
    // Older flat GLBs (no COLOR_0) still get the forced palette colour.
    if (hasColor) { spec.vertexColors = true; spec.color = '#FFFFFF'; }
    else spec.color = palette.body;
    spec.sheenColor = palette.sheen;
  } else if (role === 'eye' && hasColor) {
    spec.vertexColors = true; delete spec.color;
  } else if (role === 'cheek') {
    spec.color = palette.blush;
    // Gradient blush needs UVs; without them fall back to flat translucent
    // rather than sampling a missing attribute (which renders invisible).
    if (hasUv && blushTex) spec.alphaMap = blushTex;
    else spec.opacity = 0.38;
  } else if (role === 'other') {
    spec.sheenColor = palette.sheen;
    if (original?.color) spec.color = original.color;
  }
  // Preserve authored maps if a future GLB ships real textures.
  for (const slot of ['map', 'normalMap', 'roughnessMap', 'metalnessMap', 'emissiveMap']) {
    if (original?.[slot]) spec[slot] = original[slot];
  }
  if (spec.map) {
    spec.map.colorSpace = THREE.SRGBColorSpace;
    spec.map.anisotropy = anisotropy;
    if (role === 'body') delete spec.color; // textured body keeps its map
  }
  if (original?.side !== undefined) spec.side = original.side;
  if (original?.flatShading) spec.flatShading = true;
  const mat = new THREE.MeshPhysicalMaterial(spec);
  mat.name = original?.name || role;
  return mat;
}

// Swap every GLB material for the physical spec above, per part role.
// Body colour is forced to the character palette (kills the pink/orange
// GLB defaults); unknown parts keep their authored colour. Returns counts.
export function upgradeAvatarMaterials(THREE, model, { character = DEFAULT_CHARACTER, anisotropy = 8 } = {}) {
  const palette = paletteForCharacter(character);
  const counts = { body: 0, eye: 0, glint: 0, cheek: 0, mouth: 0, other: 0, total: 0 };
  const cache = new Map();
  const disposed = new Set();
  let blushTex = null;
  const replacement = (role, original, hasUv, hasColor) => {
    const key = role === 'other'
      ? `other:${original?.color?.getHexString?.() ?? original?.name ?? ''}`
      : `${role}:${hasColor ? 'vc' : 'flat'}`;
    if (!cache.has(key)) {
      if (role === 'cheek' && hasUv && !blushTex) blushTex = blushAlphaTexture(THREE);
      const mat = physicalMaterial(THREE, role, palette, original, { anisotropy, hasUv, hasColor, blushTex });
      mat.userData.avatarRole = role;
      mat.userData.avatarCharacter = character;
      cache.set(key, mat);
    }
    return cache.get(key);
  };
  model.traverse((node) => {
    if (!node.isMesh || !node.material) return;
    const hasUv = Boolean(node.geometry?.attributes?.uv);
    const hasColor = Boolean(node.geometry?.attributes?.color);
    const upgradeOne = (original) => {
      const role = classifyAvatarPart(node.name, original?.name);
      counts[role] += 1;
      counts.total += 1;
      if (original?.userData?.avatarCharacter === character
          && original?.userData?.avatarRole === role) return original;
      const next = replacement(role, original, hasUv, hasColor);
      if (original && original !== next && !disposed.has(original)) {
        disposed.add(original);
        original.dispose?.();
      }
      return next;
    };
    node.material = Array.isArray(node.material)
      ? node.material.map(upgradeOne)
      : upgradeOne(node.material);
    const role = classifyAvatarPart(node.name, node.material?.name ?? node.material?.[0]?.name);
    node.castShadow = role === 'body' || role === 'other';
    node.receiveShadow = role === 'body';
  });
  return counts;
}

// ------------------------------------------------------------- one-call
export function applyAvatarMaterialsAndLighting(THREE, { renderer, scene, model, character = DEFAULT_CHARACTER } = {}) {
  configureAvatarRenderer(THREE, renderer);
  const environment = applyAvatarEnvironment(THREE, renderer, scene);
  const lights = addAvatarLighting(THREE, scene);
  const materials = upgradeAvatarMaterials(THREE, model, { character });
  const contactShadow = attachContactShadow(THREE, scene, model);
  return {
    environment, lights, materials, contactShadow,
    dispose() {
      lights.dispose();
      scene.remove(contactShadow);
      contactShadow.userData.dispose?.();
      if (environment.texture) {
        if (scene.environment === environment.texture) scene.environment = null;
        environment.texture.dispose?.();
      }
      const seen = new Set();
      model.traverse((node) => {
        if (!node.isMesh || !node.material) return;
        for (const mat of Array.isArray(node.material) ? node.material : [node.material]) {
          if (mat?.userData?.avatarRole && !seen.has(mat)) {
            seen.add(mat);
            mat.alphaMap?.dispose?.();
            mat.dispose?.();
          }
        }
      });
    },
  };
}

// ============================================================ v2 (reference lock)
// Reference: ~/workspace/avatar-5agents/REFERENCE.md (Abett, 2026-12-14).
// Adult female preset: warm skin + freckles, amber eyes, dark-brown hair,
// black cloth with neon-purple emissive piping, metal buckles/zippers.
// Tier-wise shader substitutions so low-end GPUs keep the look:
//   Tier 0/1 skin: pre-integrated LUT (skin-lut.mjs, 256x256, 1 fetch)
//   Tier 2   skin: screen-space SSS + dual specular (spec below)
//   Eyes: T0 single-layer baked iris / T1 dual-layer fake catchlight /
//         T2 refractive cornea + parallax iris
//   Cloth: sheen BRDF + micro-weave normal + HDR emissive mask -> bloom
//   Metal: GGX, metallic 0.95, roughness ~0.2, HDRI/PMREM IBL
//   Low-end lighting: L2 SH (9 vec3), no shadow maps.

export const NEON_PURPLE_HDR = Object.freeze([0.7, 0.2, 1.0]); // x4 intensity in shader

export const CHARACTER_MATERIAL_SPEC = Object.freeze({
  skin: { // MeshPhysicalMaterial fallback when custom LUT shader is not used
    color: '#C68863', roughness: 0.38, metalness: 0.0,
    clearcoat: 0.18, clearcoatRoughness: 0.5,
    sheen: 0.35, sheenColor: '#E8A37C', sheenRoughness: 0.6,
    specularIntensity: 0.5, envMapIntensity: 0.55, ior: 1.4,
  },
  hair: { // anisotropic sheen band (Kajiya-Kay in custom shader, Tier 2)
    color: '#2A1B12', roughness: 0.42, metalness: 0.0,
    anisotropy: 0.8, sheen: 0.7, sheenColor: '#8A6BC9', sheenRoughness: 0.45,
    specularIntensity: 0.7, envMapIntensity: 0.8,
  },
  fabric: { // black hoodie/cargo cloth: matte + sheen, weave normal in shader
    color: '#33364A', roughness: 0.82, metalness: 0.0,
    sheen: 0.55, sheenColor: '#5A4A8A', sheenRoughness: 0.7,
    specularIntensity: 0.3, envMapIntensity: 0.6,
  },
  metal: { // buckles, zipper, earring hoops: GGX via MeshPhysicalMaterial
    color: '#C9CDD6', roughness: 0.2, metalness: 0.95,
    specularIntensity: 1.0, envMapIntensity: 1.2,
  },
  emissiveNeon: { // piping / LED sole: HDR emissive feeds bloom threshold
    color: '#1A0B2E', roughness: 0.4, metalness: 0.0,
    emissive: '#B333FF', emissiveIntensity: 4.0, envMapIntensity: 0.2,
  },
  eyeIris: { // amber iris, wet gloss
    color: '#7A4A1E', roughness: 0.08, metalness: 0.0,
    clearcoat: 1.0, clearcoatRoughness: 0.05,
    specularIntensity: 1.0, envMapIntensity: 1.2, ior: 1.38,
  },
});

export function classifyCharacterPart(meshName, materialName) {
  const key = `${meshName ?? ''} ${materialName ?? ''}`.toLowerCase();
  if (key.includes('emissive') || key.includes('neon') || key.includes('piping') || key.includes('led')) return 'emissiveNeon';
  if (key.includes('iris') || key.includes('cornea') || key.includes('eye')) return 'eyeIris';
  if (key.includes('hair') || key.includes('bun') || key.includes('strand')) return 'hair';
  if (key.includes('skin') || key.includes('face') || key.includes('body') || key.includes('hand')) return 'skin';
  if (key.includes('metal') || key.includes('buckle') || key.includes('zipper') || key.includes('earring') || key.includes('chain')) return 'metal';
  if (key.includes('cloth') || key.includes('hoodie') || key.includes('cargo') || key.includes('fabric') || key.includes('jacket') || key.includes('glove') || key.includes('sneaker')) return 'fabric';
  return 'other';
}

export const MATERIAL_TIERS = Object.freeze({
  tier0: {
    skin: 'pre-integrated LUT 256x256 (NdotL x curvature), 1 fetch, no SSS pass',
    eyes: 'single-layer glossy sphere, baked iris + painted catchlight',
    hair: 'helmet mesh + minimal cards, sheen only',
    cloth: 'sheen BRDF, emissive mask (no bloom; tonemap only)',
    metal: 'GGX metallic 0.95 roughness 0.2, SH IBL',
    lighting: 'L2 SH 9 vec3, no shadow maps, blob contact shadow',
    post: 'ACES tonemap only, render scale 0.65-0.8',
  },
  tier1: {
    skin: 'pre-integrated LUT + micro-normal (pores/freckles), 1 fetch',
    eyes: 'dual-layer: iris disc + clear shell, fake catchlight sprite',
    hair: 'medium hair cards, anisotropic sheen band',
    cloth: 'sheen BRDF + micro-weave normal + HDR emissive mask',
    metal: 'GGX metallic 0.95 roughness 0.2, PMREM IBL',
    lighting: 'PMREM env + key/fill/rim, 1024 PCFSoft shadow',
    post: 'ACES + FXAA + quarter-res bloom (threshold 0.85, strength 0.35)',
  },
  tier2: {
    skin: 'screen-space SSS (separable blur, profile-weighted) + dual specular lobes (roughness 0.25/0.55)',
    eyes: 'refractive cornea shell (IOR 1.38) + parallax iris (depth 0.35), real catchlights',
    hair: 'dense strands/cards, Kajiya-Kay anisotropic + purple rim',
    cloth: 'sheen BRDF + micro-weave normal + HDR emissive vec3(0.7,0.2,1.0)*4',
    metal: 'GGX metallic 0.95 roughness 0.2, HDRI IBL, anisotropy on brushed parts',
    lighting: 'PMREM env + 3-point + bounce, PCFSoft shadows',
    post: 'ACES + TAA + half-res Kawase bloom + DoF',
  },
});

// L2 spherical harmonics for the studio env (Tier 0 lighting, no shadow
// maps). Coefficients baked from the room-env panel layout above: warm key
// overhead-left, cool fill right, purple-tinted rim behind, floor bounce.
// Order: L00, L1-1, L10, L11, L2-2, L2-1, L20, L21, L22 (9 x vec3 RGB).
export const STUDIO_SH_L2 = Object.freeze([
  [0.62, 0.58, 0.60],   // L00  ambient level (slightly warm-neutral)
  [0.05, 0.04, 0.10],   // L1-1 z: cool from front-right fill
  [0.38, 0.33, 0.27],   // L10  y: warm key from above
  [-0.30, -0.24, -0.14],// L11  x: key from the left
  [0.02, 0.01, 0.05],   // L2-2
  [-0.10, -0.08, -0.04],// L2-1
  [0.16, 0.13, 0.10],   // L20  top/bottom contrast
  [-0.06, -0.04, 0.02], // L21
  [0.04, 0.03, 0.08],   // L22  purple rim bias
]);

export const SH_GLSL = /* glsl */`
vec3 evalSHL2(vec3 n, vec3 c[9]) {
  return c[0]
    + c[1] * n.y + c[2] * n.z + c[3] * n.x
    + c[4] * n.x * n.y + c[5] * n.y * n.z
    + c[6] * (3.0 * n.z * n.z - 1.0)
    + c[7] * n.x * n.z
    + c[8] * (n.x * n.x - n.y * n.y);
}`;

// Gradient stage background with depth (dark slate top -> purple-tinted
// horizon glow -> near-black floor), replacing the flat clear colour.
// BackSide sphere, depthWrite off; add to scene, renderOrder -1.
export function createGradientBackground(THREE, {
  top = '#232B3D', horizon = '#3A2A5E', bottom = '#0B0D14', radius = 40,
} = {}) {
  const mat = new THREE.ShaderMaterial({
    side: THREE.BackSide, depthWrite: false, fog: false,
    uniforms: {
      uTop: { value: new THREE.Color(top) },
      uHorizon: { value: new THREE.Color(horizon) },
      uBottom: { value: new THREE.Color(bottom) },
    },
    vertexShader: 'varying vec3 vPos; void main(){ vPos = position; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }',
    fragmentShader: `varying vec3 vPos; uniform vec3 uTop; uniform vec3 uHorizon; uniform vec3 uBottom;
      void main(){ float h = normalize(vPos).y;
        vec3 c = h > 0.0 ? mix(uHorizon, uTop, pow(h, 0.6)) : mix(uHorizon, uBottom, pow(-h, 0.5));
        gl_FragColor = vec4(c, 1.0); }`,
  });
  const mesh = new THREE.Mesh(new THREE.SphereGeometry(radius, 32, 16), mat);
  mesh.renderOrder = -1;
  mesh.name = 'avatar-gradient-background';
  return mesh;
}

export const BLOOM_SPEC = Object.freeze({
  threshold: 0.85, strength: 0.35, radius: 0.6,
  note: 'quarter-res bright-pass + separable blur + additive composite; ' +
    'vendored three has no postprocessing addons, AvatarBloomPass is local',
});

// Minimal bloom (bright-pass -> blur H/V x2 -> additive composite) so the
// HDR neon emissive (vec3(0.7,0.2,1.0)*4) glows without vendored addons.
// WebGL path; WebGPU integrator can swap for TSL bloom with same spec.
export class AvatarBloomPass {
  constructor(THREE, renderer, width, height, { threshold = BLOOM_SPEC.threshold, strength = BLOOM_SPEC.strength } = {}) {
    this.THREE = THREE; this.renderer = renderer;
    this.threshold = threshold; this.strength = strength;
    const opts = { type: THREE.HalfFloatType, colorSpace: THREE.LinearSRGBColorSpace };
    this.sceneRT = new THREE.WebGLRenderTarget(width, height, opts);
    this.brightRT = new THREE.WebGLRenderTarget(width >> 2, height >> 2, opts);
    this.blurRT = new THREE.WebGLRenderTarget(width >> 2, height >> 2, opts);
    this.quadScene = new THREE.Scene();
    this.quadCam = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);
    this.quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), null);
    this.quadScene.add(this.quad);
    const vs = 'varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy,0.0,1.0); }';
    this.brightMat = new THREE.ShaderMaterial({
      vertexShader: vs, depthTest: false, depthWrite: false,
      uniforms: { tSrc: { value: null }, uThreshold: { value: threshold } },
      fragmentShader: `varying vec2 vUv; uniform sampler2D tSrc; uniform float uThreshold;
        void main(){ vec3 c = texture2D(tSrc, vUv).rgb;
          float l = max(c.r, max(c.g, c.b));
          float k = smoothstep(uThreshold, uThreshold + 0.6, l);
          gl_FragColor = vec4(c * k, 1.0); }`,
    });
    this.blurMat = new THREE.ShaderMaterial({
      vertexShader: vs, depthTest: false, depthWrite: false,
      uniforms: { tSrc: { value: null }, uDir: { value: new THREE.Vector2(1, 0) }, uTexel: { value: new THREE.Vector2(1 / (width >> 2), 1 / (height >> 2)) } },
      fragmentShader: `varying vec2 vUv; uniform sampler2D tSrc; uniform vec2 uDir; uniform vec2 uTexel;
        void main(){ vec3 s = texture2D(tSrc, vUv).rgb * 0.227;
          vec2 o1 = uDir * uTexel * 1.384; vec2 o2 = uDir * uTexel * 3.230;
          s += (texture2D(tSrc, vUv + o1).rgb + texture2D(tSrc, vUv - o1).rgb) * 0.316;
          s += (texture2D(tSrc, vUv + o2).rgb + texture2D(tSrc, vUv - o2).rgb) * 0.070;
          gl_FragColor = vec4(s, 1.0); }`,
    });
    this.compMat = new THREE.ShaderMaterial({
      vertexShader: vs, depthTest: false, depthWrite: false,
      uniforms: { tScene: { value: null }, tBloom: { value: null }, uStrength: { value: strength } },
      fragmentShader: `varying vec2 vUv; uniform sampler2D tScene; uniform sampler2D tBloom; uniform float uStrength;
        void main(){ vec3 c = texture2D(tScene, vUv).rgb + texture2D(tBloom, vUv).rgb * uStrength;
          gl_FragColor = vec4(c, 1.0); }`,
    });
  }
  _pass(mat, target) {
    this.quad.material = mat;
    this.renderer.setRenderTarget(target);
    this.renderer.render(this.quadScene, this.quadCam);
  }
  render(scene, camera) {
    const r = this.renderer;
    r.setRenderTarget(this.sceneRT);
    r.render(scene, camera);
    this.brightMat.uniforms.tSrc.value = this.sceneRT.texture;
    this._pass(this.brightMat, this.brightRT);
    let src = this.brightRT; let dst = this.blurRT;
    for (let i = 0; i < 2; i += 1) {
      this.blurMat.uniforms.tSrc.value = src.texture;
      this.blurMat.uniforms.uDir.value.set(1, 0);
      this._pass(this.blurMat, dst);
      this.blurMat.uniforms.tSrc.value = dst.texture;
      this.blurMat.uniforms.uDir.value.set(0, 1);
      this._pass(this.blurMat, src);
    }
    this.compMat.uniforms.tScene.value = this.sceneRT.texture;
    this.compMat.uniforms.tBloom.value = src.texture;
    this._pass(this.compMat, null);
  }
  dispose() {
    for (const rt of [this.sceneRT, this.brightRT, this.blurRT]) rt.dispose();
    for (const m of [this.brightMat, this.blurMat, this.compMat]) m.dispose();
    this.quad.geometry.dispose();
  }
}
