// Node tests for avatar-materials.js (Agent 3). Run:
//   node --test prototypes/avatar-webgpu/avatar-materials.test.mjs
// THREE is stubbed: the module is dependency-injected precisely so the
// spec values, palette, classifier and material/light wiring are testable
// without a GPU or the vendored three build.
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  AVATAR_PALETTES, LIGHTING_SPEC, MATERIAL_SPEC,
  paletteForCharacter, characterFromGlbUrl, classifyAvatarPart,
  configureAvatarRenderer, addAvatarLighting, upgradeAvatarMaterials,
  radialGradientTexture, createContactShadow,
} from './avatar-materials.js';

class Vec { constructor() { this.x = 0; this.y = 0; this.z = 0; } set(x, y, z) { this.x = x; this.y = y; this.z = z; } }
class FakeLight {
  constructor(color, intensity) { this.color = color; this.intensity = intensity; this.position = new Vec(); }
  dispose() { this.disposed = true; }
}
class FakeDirectional extends FakeLight {
  constructor(color, intensity) {
    super(color, intensity);
    this.shadow = { mapSize: { set() {} }, camera: { updateProjectionMatrix() {} } };
  }
}
class FakeMaterial {
  constructor(opts = {}) { Object.assign(this, opts); this.userData = {}; }
  dispose() { this.disposed = true; }
}
const THREE = {
  ACESFilmicToneMapping: 'aces', SRGBColorSpace: 'srgb', PCFSoftShadowMap: 'pcfsoft',
  BackSide: 'back',
  HemisphereLight: class extends FakeLight {
    constructor(sky, ground, intensity) { super(sky, intensity); this.ground = ground; }
  },
  DirectionalLight: FakeDirectional,
  MeshPhysicalMaterial: FakeMaterial,
  MeshBasicMaterial: FakeMaterial,
  MeshStandardMaterial: FakeMaterial,
  ShadowMaterial: FakeMaterial,
  DataTexture: class { constructor(data, w, h) { this.data = data; this.width = w; this.height = h; } dispose() {} },
  CircleGeometry: class { constructor(r) { this.radius = r; } dispose() {} },
  PlaneGeometry: class { dispose() {} },
  BoxGeometry: class { dispose() {} },
  Group: class {
    constructor() { this.children = []; this.userData = {}; this.position = new Vec(); }
    add(c) { this.children.push(c); }
  },
  Mesh: class {
    constructor(geometry, material) {
      this.geometry = geometry; this.material = material;
      this.position = new Vec(); this.rotation = {}; this.userData = {};
    }
    lookAt() {}
  },
  Scene: class { constructor() { this.children = []; } add(c) { this.children.push(c); } },
  Vector3: Vec,
  Box3: class {
    setFromObject() { this.min = { y: -1 }; return this; }
    getSize(v) { v.x = 2; v.y = 2; v.z = 2; return v; }
    getCenter(v) { v.x = 0; v.y = 0; v.z = 0; return v; }
  },
};

test('palette anchors are exact and no body default is orange/pink', () => {
  assert.equal(AVATAR_PALETTES.cloud.body, '#F4F7FB');
  assert.equal(AVATAR_PALETTES.bean.body, '#7FB069');
  for (const [name, p] of Object.entries(AVATAR_PALETTES)) {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(p.body.slice(i, i + 2), 16));
    const isPink = r > 200 && g > 90 && g < 190 && b > 140; // light red/pink band
    const isOrange = r > 200 && g > 90 && g < 180 && b < 90;
    assert.ok(!isPink && !isOrange, `${name} body ${p.body} reads orange/pink`);
  }
  assert.equal(paletteForCharacter('nope').body, '#F4F7FB');
  assert.equal(characterFromGlbUrl('../../assets/avatars/bean.glb'), 'bean');
  assert.equal(characterFromGlbUrl('cloud.glb?v=2'.replace('?v=2', '')), 'cloud');
  assert.equal(characterFromGlbUrl(undefined), 'cloud');
});

test('classifier maps shipped GLB part names', () => {
  assert.equal(classifyAvatarPart('body', 'body'), 'body');
  assert.equal(classifyAvatarPart('eye_left', 'eye'), 'eye');
  assert.equal(classifyAvatarPart('glint_right', 'glint'), 'glint');
  assert.equal(classifyAvatarPart('cheek_left', 'cheek'), 'cheek');
  assert.equal(classifyAvatarPart('mouth', 'mouth'), 'mouth');
  assert.equal(classifyAvatarPart('leaf_hat', 'leaf'), 'other');
});

test('renderer gets ACES + sRGB + PCFSoft shadows', () => {
  const renderer = { shadowMap: {} };
  configureAvatarRenderer(THREE, renderer);
  assert.equal(renderer.toneMapping, 'aces');
  assert.equal(renderer.outputColorSpace, 'srgb');
  assert.equal(renderer.shadowMap.enabled, true);
  assert.equal(renderer.shadowMap.type, 'pcfsoft');
  assert.equal(renderer.toneMappingExposure, LIGHTING_SPEC.exposure);
});

test('light rig matches spec intensities and key casts shadow', () => {
  const scene = { children: [], add(c) { this.children.push(c); }, remove(c) { this.children = this.children.filter((x) => x !== c); } };
  const lights = addAvatarLighting(THREE, scene);
  assert.equal(lights.hemi.intensity, 0.55);
  assert.equal(lights.key.intensity, 2.6);
  assert.equal(lights.key.castShadow, true);
  assert.ok(lights.fill.intensity > 0 && lights.rim.intensity > lights.fill.intensity);
  assert.ok(lights.bounce.intensity > 0);
  assert.equal(scene.children.length, 5);
  lights.dispose();
  assert.equal(scene.children.length, 0);
});

function fakeModel() {
  const mk = (name, matName, color, uv = true) => ({
    isMesh: true, name,
    geometry: { attributes: uv ? { uv: {} } : {} },
    material: { name: matName, color, userData: {}, dispose() { this.disposed = true; } },
  });
  const meshes = [
    mk('body', 'body', '#ED5B6A'),
    mk('eye_left', 'eye', '#19202A'), mk('eye_right', 'eye', '#19202A'),
    mk('glint_left', 'glint', '#F7FAFF'),
    mk('cheek_left', 'cheek', '#F48F9F'),
    mk('mouth', 'mouth', '#452A34'),
    mk('leaf_hat', 'leaf', { getHexString: () => '4a7c59' }),
  ];
  return { meshes, traverse(fn) { meshes.forEach(fn); } };
}

test('materials upgrade to physical spec with palette body', () => {
  const model = fakeModel();
  const counts = upgradeAvatarMaterials(THREE, model, { character: 'bean' });
  assert.deepEqual(counts, { body: 1, eye: 2, glint: 1, cheek: 1, mouth: 1, other: 1, total: 7 });
  const byName = Object.fromEntries(model.meshes.map((m) => [m.name, m]));
  assert.equal(byName.body.material.color, '#7FB069');
  assert.equal(byName.body.material.roughness, 0.42);
  assert.equal(byName.body.material.clearcoat, 0.55);
  assert.equal(byName.body.material.sheen, MATERIAL_SPEC.body.sheen);
  assert.equal(byName.body.castShadow, true);
  assert.equal(byName.body.receiveShadow, true);
  assert.equal(byName.eye_left.material.roughness, 0.12);
  assert.equal(byName.eye_left.material.clearcoat, 1.0);
  assert.equal(byName.glint_left.material.emissive, '#FFFFFF');
  assert.ok(byName.glint_left.material.emissiveIntensity > 0);
  assert.equal(byName.cheek_left.material.transparent, true);
  assert.ok(byName.cheek_left.material.alphaMap, 'gradient blush alphaMap');
  assert.equal(byName.cheek_left.material.depthWrite, false);
  // shared eye material instance across both eyes
  assert.equal(byName.eye_left.material, byName.eye_right.material);
  // re-running for same character is a no-op swap
  const before = byName.body.material;
  upgradeAvatarMaterials(THREE, model, { character: 'bean' });
  assert.equal(byName.body.material, before);
  // switching character recolours the body
  upgradeAvatarMaterials(THREE, model, { character: 'cloud' });
  assert.equal(byName.body.material.color, '#F4F7FB');
});

test('cheek without UVs falls back to flat translucent blush', () => {
  const model = fakeModel();
  model.meshes.find((m) => m.name === 'cheek_left').geometry.attributes = {};
  upgradeAvatarMaterials(THREE, model, { character: 'cloud' });
  const cheek = model.meshes.find((m) => m.name === 'cheek_left').material;
  assert.equal(cheek.alphaMap, undefined);
  assert.equal(cheek.opacity, 0.38);
});

test('contact shadow blob gradient fades to zero at the edge', () => {
  const tex = radialGradientTexture(THREE, 65);
  const center = tex.data[(32 * 65 + 32) * 4 + 3];
  const corner = tex.data[3];
  assert.ok(center > 200, `center alpha ${center}`);
  assert.equal(corner, 0);
  const group = createContactShadow(THREE, { radius: 1.2 });
  assert.equal(group.children.length, 2);
  assert.equal(group.children[0].material.transparent, true);
  assert.equal(group.children[1].receiveShadow, true);
});

test('regen2 vertex-gradient body keeps authored COLOR_0 gradient', () => {
  const model = fakeModel();
  model.meshes.find((m) => m.name === 'body').geometry.attributes = { uv: {}, color: {} };
  model.meshes.find((m) => m.name === 'eye_left').geometry.attributes = { color: {} };
  upgradeAvatarMaterials(THREE, model, { character: 'frog' });
  const byName = Object.fromEntries(model.meshes.map((m) => [m.name, m]));
  assert.equal(byName.body.material.vertexColors, true);
  assert.equal(byName.body.material.color, '#FFFFFF');
  assert.equal(byName.eye_left.material.vertexColors, true);
  assert.equal(AVATAR_PALETTES.frog.body, '#3FA97C');
});
