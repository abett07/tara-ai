// Schema unit tests. Fixture deltas below are a 3-vertex arithmetic fixture
// for buffer-layout verification ONLY — not character morph data, never shipped.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ARKIT52, packSparseMorphs, buildActiveList, evaluateSparseCPU } from './sparse-morphs.js';

function fixture() {
  const per = ARKIT52.map(() => ({ indices: new Uint32Array(0), deltas: new Float32Array(0) }));
  per[ARKIT52.indexOf('jawOpen')] = {
    indices: new Uint32Array([1, 2]),
    deltas: new Float32Array([0, -0.1, 0, 0, -0.05, 0.01]) };
  per[ARKIT52.indexOf('eyeBlinkLeft')] = {
    indices: new Uint32Array([0, 1]),
    deltas: new Float32Array([0, -0.02, 0, 1e-9, 0, 0]) }; // 2nd entry below epsilon
  return packSparseMorphs(per);
}
test('contract buffers: parallel arrays + 52 range table', () => {
  const p = fixture();
  assert.equal(p.rangeTable.length, 104);
  assert.equal(p.morphDelta.length, p.morphIndex.length * 3);
  assert.equal(p.entryCount, 3); // epsilon entry dropped
  const jaw = ARKIT52.indexOf('jawOpen');
  assert.equal(p.rangeTable[jaw * 2 + 1], 2);
});
test('active list: >0.005 only, sorted, tier caps 8/16/32', () => {
  const pose = {}; ARKIT52.forEach((n, i) => pose[n] = 0.01 + i * 0.01);
  pose.browDownLeft = 0.004; // below threshold
  for (const [tier, cap] of [['low', 8], ['mid', 16], ['high', 32]]) {
    const a = buildActiveList(pose, tier);
    assert.equal(a.weights.length, 52);
    assert.equal(a.activeList.length, 32);
    assert.equal(a.activeCount, cap);
    assert.ok(![...a.activeList.slice(0, a.activeCount)].includes(0));
  }
  const few = buildActiveList({ jawOpen: 0.8, eyeBlinkLeft: 1, mouthSmileLeft: 0.5 }, 'mid');
  assert.equal(few.activeCount, 3);
  assert.equal(ARKIT52[few.activeList[0]], 'eyeBlinkLeft');
});
test('CPU evaluator applies only active sparse entries', () => {
  const p = fixture();
  const base = new Float32Array(9);
  const { weights, activeList, activeCount } = buildActiveList({ jawOpen: 0.5 }, 'low');
  const out = evaluateSparseCPU(base, p, weights, activeList, activeCount, new Float32Array(9));
  assert.ok(Math.abs(out[4] - -0.05) < 1e-6);
  assert.ok(Math.abs(out[7] - -0.025) < 1e-6);
  assert.equal(out[1], 0); // blink not active
});
