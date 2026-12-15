import { test } from 'node:test';
import assert from 'node:assert/strict';
import { BODY_COLORS, LIGHTING, RENDERER_SPEC, materialSpecFor } from './avatar-style.js';

test('premium body colors: Cloud pearl, Bean sage', () => {
  assert.equal(BODY_COLORS.cloud, '#F4F7FB');
  assert.equal(BODY_COLORS.bean, '#7FB069');
  assert.equal(materialSpecFor('body', 'cloud').color, '#F4F7FB');
  assert.equal(materialSpecFor('body', 'bean').color, '#7FB069');
  // Characters without an override keep their GLB body color.
  assert.equal(materialSpecFor('body', 'frog').color, null);
});

test('premium material parameters', () => {
  const body = materialSpecFor('body', 'cloud');
  assert.equal(body.roughness, 0.42);
  assert.equal(body.clearcoat, 0.55);
  const eye = materialSpecFor('eye', 'cloud');
  assert.equal(eye.roughness, 0.12);
  assert.equal(eye.clearcoat, 1.0);
  const glint = materialSpecFor('glint', 'bean');
  assert.equal(glint.emissive, '#FFFFFF');
  assert.ok(glint.emissiveIntensity > 0);
  const cheek = materialSpecFor('cheek', 'bean');
  assert.equal(cheek.gradientBlush, true);
  assert.equal(cheek.transparent, true);
});

test('premium lighting and renderer spec', () => {
  assert.equal(LIGHTING.hemisphere.intensity, 0.55);
  assert.ok(LIGHTING.key.color && LIGHTING.fill.color && LIGHTING.rim.color);
  assert.notEqual(LIGHTING.key.color, LIGHTING.fill.color);
  assert.equal(RENDERER_SPEC.toneMapping, 'ACESFilmic');
  assert.equal(RENDERER_SPEC.shadowMap, 'PCFSoft');
  assert.equal(RENDERER_SPEC.contactShadow, true);
});
