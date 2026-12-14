import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  POSES, MORPHS, CLIP_DURATIONS, CROSSFADE_MS, FROZEN_TIMES,
  isPose, crossfadeWeight,
} from './avatar-animations.js';

test('clip contract: four poses, morph order, authored durations', () => {
  assert.deepEqual(POSES, ['idle', 'talking', 'happy', 'thinking']);
  assert.deepEqual(MORPHS, ['blink', 'mouthOpen', 'smile']);
  assert.equal(CLIP_DURATIONS.idle, 3.6);
  assert.equal(CLIP_DURATIONS.talking, 0.9);
  assert.equal(CLIP_DURATIONS.happy, 1.2);
  assert.equal(CLIP_DURATIONS.thinking, 2.8);
  for (const pose of POSES) assert.ok(isPose(pose));
  assert.ok(!isPose('wave'));
});

test('crossfade is 280ms, eased and clamped', () => {
  assert.equal(CROSSFADE_MS, 280);
  assert.equal(crossfadeWeight(0), 0);
  assert.equal(crossfadeWeight(280), 1);
  assert.equal(crossfadeWeight(9999), 1);
  assert.equal(crossfadeWeight(-50), 0);
  assert.equal(crossfadeWeight(140), 0.5);
  // Smoothstep: slower than linear at the edges, monotonic throughout.
  assert.ok(crossfadeWeight(70) < 0.25);
  let prev = 0;
  for (let ms = 0; ms <= 280; ms += 20) {
    const w = crossfadeWeight(ms);
    assert.ok(w >= prev);
    prev = w;
  }
});

test('frozen times sit inside their clips', () => {
  for (const pose of POSES) {
    assert.ok(FROZEN_TIMES[pose] > 0, pose);
    assert.ok(FROZEN_TIMES[pose] < CLIP_DURATIONS[pose], pose);
  }
});
