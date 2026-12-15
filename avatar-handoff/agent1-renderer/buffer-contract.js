// SHARED BUFFER CONTRACT (Abett lock 2026-12-14 17:29 CST) — exact schema,
// no variants. Agent1 renderer / Agent2 LOD / Agent4 sparse morphs all use
// this. Vertex interleaved stride 48B: position f32x3 @0, normal f32x3 @12,
// uv f32x2 @24, tangent f32x4 @32 (w=handedness). Index u32. Morph sparse:
// morphIndex u32[] + morphDelta f32x3[] parallel. Range table 52 x
// {offset u32, count u32}. Weights f32[52]. Active list u32[32] +
// activeCount, weight > 0.005, tier caps Low 8 / Mid 16 / High 32.
// Normal/tangent morph deltas NOT in v1: shader/CPU approximates, noted.

export const VERTEX_STRIDE_BYTES = 48;
export const VERTEX_STRIDE_FLOATS = 12;
export const OFFSETS = { position: 0, normal: 12, uv: 24, tangent: 32 };
export const MORPH_COUNT = 52;
export const ACTIVE_MAX = 32;
export const ACTIVE_EPSILON = 0.005;
export const TIER_MORPH_CAPS = { 0: 8, 1: 16, 2: 32 };

// ARKit 52 blendshape vocabulary (order = range-table index).
export const ARKIT_52 = [
  'browDownLeft', 'browDownRight', 'browInnerUp', 'browOuterUpLeft',
  'browOuterUpRight', 'cheekPuff', 'cheekSquintLeft', 'cheekSquintRight',
  'eyeBlinkLeft', 'eyeBlinkRight', 'eyeLookDownLeft', 'eyeLookDownRight',
  'eyeLookInLeft', 'eyeLookInRight', 'eyeLookOutLeft', 'eyeLookOutRight',
  'eyeLookUpLeft', 'eyeLookUpRight', 'eyeSquintLeft', 'eyeSquintRight',
  'eyeWideLeft', 'eyeWideRight', 'jawForward', 'jawLeft', 'jawOpen',
  'jawRight', 'mouthClose', 'mouthDimpleLeft', 'mouthDimpleRight',
  'mouthFrownLeft', 'mouthFrownRight', 'mouthFunnel', 'mouthLeft',
  'mouthLowerDownLeft', 'mouthLowerDownRight', 'mouthPressLeft',
  'mouthPressRight', 'mouthPucker', 'mouthRight', 'mouthRollLower',
  'mouthRollUpper', 'mouthShrugLower', 'mouthShrugUpper',
  'mouthSmileLeft', 'mouthSmileRight', 'mouthStretchLeft',
  'mouthStretchRight', 'mouthUpperUpLeft', 'mouthUpperUpRight',
  'noseSneerLeft', 'noseSneerRight', 'tongueOut',
];

export function makeWeights() { return new Float32Array(MORPH_COUNT); }
export function makeActiveList() { return new Uint32Array(ACTIVE_MAX); }

// Rebuild active list from weights; returns activeCount (tier-capped,
// strongest weights win when over cap).
export function rebuildActiveList(weights, activeList, tier) {
  const cap = TIER_MORPH_CAPS[tier] ?? ACTIVE_MAX;
  const candidates = [];
  for (let i = 0; i < MORPH_COUNT; i++) {
    if (weights[i] > ACTIVE_EPSILON) candidates.push(i);
  }
  candidates.sort((a, b) => weights[b] - weights[a]);
  const count = Math.min(candidates.length, cap, ACTIVE_MAX);
  activeList.fill(0);
  for (let i = 0; i < count; i++) activeList[i] = candidates[i];
  return count;
}

// Apply active sparse morphs into interleaved position slots.
// basePositions: f32x3 per vertex (contract base). Returns entries touched.
export function applySparseMorphs({ interleaved, basePositions, morphIndex,
  morphDelta, rangeTable, weights, activeList, activeCount }) {
  const vertexCount = basePositions.length / 3;
  for (let v = 0; v < vertexCount; v++) {
    const o = v * VERTEX_STRIDE_FLOATS;
    interleaved[o] = basePositions[v * 3];
    interleaved[o + 1] = basePositions[v * 3 + 1];
    interleaved[o + 2] = basePositions[v * 3 + 2];
  }
  let touched = 0;
  for (let a = 0; a < activeCount; a++) {
    const morph = activeList[a];
    const w = weights[morph];
    const { offset, count } = rangeTable[morph];
    for (let e = offset; e < offset + count; e++) {
      const v = morphIndex[e];
      const o = v * VERTEX_STRIDE_FLOATS;
      interleaved[o] += morphDelta[e * 3] * w;
      interleaved[o + 1] += morphDelta[e * 3 + 1] * w;
      interleaved[o + 2] += morphDelta[e * 3 + 2] * w;
      touched++;
    }
  }
  return touched;
}

export function contractBufferBytes({ vertexCount, indexCount, morphEntries }) {
  return {
    vertexBytes: vertexCount * VERTEX_STRIDE_BYTES,
    indexBytes: indexCount * 4,
    morphIndexBytes: morphEntries * 4,
    morphDeltaBytes: morphEntries * 12,
    rangeTableBytes: MORPH_COUNT * 8,
    weightsBytes: MORPH_COUNT * 4,
    activeListBytes: ACTIVE_MAX * 4 + 4,
  };
}
