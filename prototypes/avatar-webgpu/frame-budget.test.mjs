// Mirrors the Rust tests in src/avatar_frame_budget.rs.
// Run: node --test frame-budget.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decide, frameDue, maxFramesPerSecond } from './frame-budget.js';

const req = (over = {}) => ({
  visibility: 'visible-focused',
  animating: true,
  reducedMotion: false,
  surfacePx: 128,
  ...over,
});

test('focused animates at 83ms cap (~12fps, not 60)', () => {
  assert.deepEqual(decide(req()), { kind: 'animate', intervalMs: 83 });
  assert.equal(maxFramesPerSecond(83), 12);
});

test('unfocused animates at 250ms', () => {
  assert.deepEqual(decide(req({ visibility: 'visible-unfocused' })), {
    kind: 'animate',
    intervalMs: 250,
  });
});

test('hidden and minimized pause', () => {
  assert.deepEqual(decide(req({ visibility: 'hidden' })), { kind: 'paused' });
  assert.deepEqual(decide(req({ visibility: 'minimized' })), { kind: 'paused' });
});

test('reduced motion and not-animating are static', () => {
  assert.deepEqual(decide(req({ reducedMotion: true })), { kind: 'static' });
  assert.deepEqual(decide(req({ animating: false })), { kind: 'static' });
});

test('zero surface pauses', () => {
  assert.deepEqual(decide(req({ surfacePx: 0 })), { kind: 'paused' });
});

test('large surface doubles interval, capped at 1000ms', () => {
  assert.deepEqual(decide(req({ surfacePx: 512 })), {
    kind: 'animate',
    intervalMs: 166,
  });
  assert.deepEqual(
    decide(req({ visibility: 'visible-unfocused', surfacePx: 4096 })),
    { kind: 'animate', intervalMs: 500 },
  );
});

test('frameDue gates on elapsed time', () => {
  const anim = decide(req());
  assert.equal(frameDue(anim, null), true);
  assert.equal(frameDue(anim, 82), false);
  assert.equal(frameDue(anim, 83), true);
  assert.equal(frameDue({ kind: 'static' }, null), true);
  assert.equal(frameDue({ kind: 'static' }, 10000), false);
  assert.equal(frameDue({ kind: 'paused' }, null), false);
});
