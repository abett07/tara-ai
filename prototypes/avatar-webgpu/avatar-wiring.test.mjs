// Wiring pins for the materials/UI fixer lane (SWARM2-1800 Task5):
// avatar-threejs.js must delegate the whole look to
// applyAvatarMaterialsAndLighting (no second light rig / material spec),
// the embedded allowlist must serve avatar-materials.js (not the removed
// avatar-style.js), and the avatar studio dialog must keep its premium
// gradient/glow card with 44px touch targets. Source pins only — visual
// proof still needs a headed screenshot, which this test does not claim.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const read = (rel) => readFileSync(join(root, rel), 'utf8');

const threejs = read('prototypes/avatar-webgpu/avatar-threejs.js');
const avatarWeb = read('src/avatar_web.rs');
const dialogs = read('src/ui/dialogs.rs');
const studio = dialogs.slice(
  dialogs.indexOf('fn avatar_studio'),
  dialogs.indexOf('fn shortcut_panel'),
);

test('threejs wires applyAvatarMaterialsAndLighting exactly once', () => {
  assert.match(threejs, /from '\.\/avatar-materials\.js'/);
  const calls = threejs.match(/applyAvatarMaterialsAndLighting\(THREE, \{/g) ?? [];
  assert.equal(calls.length, 1);
  assert.match(threejs, /renderer, scene, model, character: charName/);
  assert.match(threejs, /avatarLook\.dispose\(\)/);
});

test('old hemi/key/fill/rim rig and duplicate material spec are gone', () => {
  for (const gone of [
    'HemisphereLight',
    'DirectionalLight',
    'avatar-style',
    'premiumMaterial',
    'ShadowMaterial',
  ]) {
    assert.ok(!threejs.includes(gone), `avatar-threejs.js still contains ${gone}`);
  }
});

test('embedded allowlist serves materials module, not removed style module', () => {
  assert.ok(avatarWeb.includes('/prototypes/avatar-webgpu/avatar-materials.js'));
  assert.ok(avatarWeb.includes('include_bytes!("../prototypes/avatar-webgpu/avatar-materials.js")'));
  const assetsBlock = avatarWeb.slice(0, avatarWeb.indexOf('pub const CHARACTERS'));
  assert.ok(!assetsBlock.includes('avatar-style'), 'allowlist still embeds avatar-style.js');
});

test('avatar studio premium card: gradient, glow shadow, selected highlight', () => {
  assert.ok(studio.length > 1000, 'avatar_studio slice not found');
  const gradients = studio.match(/\.linear_gradient\(/g) ?? [];
  assert.ok(gradients.length >= 2, `expected >=2 gradients, got ${gradients.length}`);
  assert.match(studio, /\.shadow\(\s*6\.0, 24\.0/); // card elevation
  assert.match(studio, /a: 0\.35/); // selected-shape accent glow
  assert.match(studio, /a: 0\.30/); // live-viewport accent glow
  // Lead a11y kept through the tier/premium merge resolution.
  assert.match(studio, /\.role\("tablist"\)/);
  assert.match(studio, /COLOR_NAMES/);
  assert.match(studio, /\.role\("radiogroup"\)[\s\S]{0,80}\.label\("Preview pose"\)/);
  assert.match(studio, /\.role\("img"\)/);
});

test('avatar studio touch targets are 44px', () => {
  // Pose pills, tabs, reset, variation, upload, motion, done, open-3D.
  for (const key of [
    'avatar-pose-',
    'avatar-tab-',
    'studio-reset',
    'avatar-variation',
    'avatar-upload',
    'avatar-motion',
    'avatar-studio-done',
    'avatar-threejs-open',
  ]) {
    const at = studio.indexOf(key);
    assert.ok(at >= 0, `${key} missing`);
    // Pose key precedes its a11y label/checked lines before h(44).
    const window_ = studio.slice(Math.max(0, at - 400), at + 1400);
    assert.match(window_, /\.h\(44(?:\.0?)?\)/, `${key} is not h(44)`);
  }
  assert.ok(!/\.h\(3[0-9](?:\.0)?\)/.test(studio), 'sub-40px height remains in avatar_studio');
  assert.ok(!/\.h\(42(?:\.0)?\)/.test(studio), '42px height remains in avatar_studio');
});
