// T.A.R.A. sparse blendshape contract — Agent4 (CONTRACT.md 2026-12-14 lock).
// Exact shared schema with Agent1 (renderer) / Agent2 (LOD buffers):
//   morphIndex : Uint32Array   vertex index per sparse entry
//   morphDelta : Float32Array  f32x3 position delta per entry (parallel, same length)
//   rangeTable : 52 x {offset u32, count u32} into the sparse arrays
//   weights    : Float32Array(52)
//   activeList : Uint32Array(32) morph indices with weight > 0.005, sorted desc
//   activeCount: u32, tier-capped Low 8 / Mid 16 / High 32
// Normal/tangent morph deltas are NOT in v1: recompute/approximate in shader.
// Data source rule: deltas must come from ICT-FaceKit / MakeHuman real data.
// This module contains NO morph data and invents none; it only packs/evaluates
// buffers supplied by Agent2's topology lane.
export const MORPH_COUNT = 52;
export const ACTIVE_THRESHOLD = 0.005;
export const TIER_CAPS = { low: 8, mid: 16, high: 32 };
export const ARKIT52 = [
  'browDownLeft','browDownRight','browInnerUp','browOuterUpLeft','browOuterUpRight',
  'cheekPuff','cheekSquintLeft','cheekSquintRight','eyeBlinkLeft','eyeBlinkRight',
  'eyeLookDownLeft','eyeLookDownRight','eyeLookInLeft','eyeLookInRight',
  'eyeLookOutLeft','eyeLookOutRight','eyeLookUpLeft','eyeLookUpRight',
  'eyeSquintLeft','eyeSquintRight','eyeWideLeft','eyeWideRight','jawForward',
  'jawLeft','jawOpen','jawRight','mouthClose','mouthDimpleLeft','mouthDimpleRight',
  'mouthFrownLeft','mouthFrownRight','mouthFunnel','mouthLeft','mouthLowerDownLeft',
  'mouthLowerDownRight','mouthPressLeft','mouthPressRight','mouthPucker','mouthRight',
  'mouthRollLower','mouthRollUpper','mouthShrugLower','mouthShrugUpper',
  'mouthSmileLeft','mouthSmileRight','mouthStretchLeft','mouthStretchRight',
  'mouthUpperUpLeft','mouthUpperUpRight','noseSneerLeft','noseSneerRight','tongueOut'];

// Pack per-morph sparse entries [{indices:Uint32Array, deltas:Float32Array}]
// (length 52, ARKIT52 order) into the contract buffers. Entries whose delta
// magnitude is <= epsilon are dropped at pack time (face/neck verts only is
// the data producer's job; typical stored set is ~3-6K verts total).
export function packSparseMorphs(perMorph, epsilon = 1e-5) {
  if (perMorph.length !== MORPH_COUNT) throw new Error(`need 52 morphs, got ${perMorph.length}`);
  let total = 0;
  const kept = perMorph.map(({ indices, deltas }) => {
    if (deltas.length !== indices.length * 3) throw new Error('delta/index length mismatch');
    const idx = [], del = [];
    for (let k = 0; k < indices.length; k++) {
      const dx = deltas[k * 3], dy = deltas[k * 3 + 1], dz = deltas[k * 3 + 2];
      if (Math.hypot(dx, dy, dz) <= epsilon) continue;
      idx.push(indices[k]); del.push(dx, dy, dz);
    }
    total += idx.length;
    return { idx, del };
  });
  const morphIndex = new Uint32Array(total);
  const morphDelta = new Float32Array(total * 3);
  const rangeTable = new Uint32Array(MORPH_COUNT * 2); // {offset,count} pairs
  let offset = 0;
  kept.forEach(({ idx, del }, m) => {
    morphIndex.set(idx, offset);
    morphDelta.set(del, offset * 3);
    rangeTable[m * 2] = offset;
    rangeTable[m * 2 + 1] = idx.length;
    offset += idx.length;
  });
  return { morphIndex, morphDelta, rangeTable, entryCount: total };
}

// Build weights f32[52] + active list u32[32] for a {name: weight} pose.
// Only |weight| > 0.005, sorted by |weight| desc, tier-capped.
export function buildActiveList(poseWeights, tier = 'mid') {
  const cap = TIER_CAPS[tier] ?? TIER_CAPS.mid;
  const weights = new Float32Array(MORPH_COUNT);
  for (const [name, w] of Object.entries(poseWeights)) {
    const i = ARKIT52.indexOf(name);
    if (i >= 0) weights[i] = w;
  }
  const order = [...weights.keys()]
    .filter(i => Math.abs(weights[i]) > ACTIVE_THRESHOLD)
    .sort((a, b) => Math.abs(weights[b]) - Math.abs(weights[a]))
    .slice(0, cap);
  const activeList = new Uint32Array(32);
  activeList.set(order);
  return { weights, activeList, activeCount: order.length, cap };
}

// CPU evaluator = WebGL2 / low-end fallback path. Flat typed-array loops
// (SIMD-able; in Rust/wgpu native this is the same loop over the same
// buffers, or a compute/vertex-shader fetch on WebGPU). Applies ONLY active
// morphs' sparse entries onto a copy of base positions (f32x3 interleaved
// position view; contract vertex stride 48B handled by renderer lane).
export function evaluateSparseCPU(basePositions, packed, weights, activeList, activeCount, out) {
  out.set(basePositions);
  const { morphIndex, morphDelta, rangeTable } = packed;
  for (let a = 0; a < activeCount; a++) {
    const m = activeList[a], w = weights[m];
    const offset = rangeTable[m * 2], count = rangeTable[m * 2 + 1];
    for (let k = 0; k < count; k++) {
      const v = morphIndex[offset + k] * 3, d = (offset + k) * 3;
      out[v] += morphDelta[d] * w;
      out[v + 1] += morphDelta[d + 1] * w;
      out[v + 2] += morphDelta[d + 2] * w;
    }
  }
  return out;
}
