// WGSL sparse-morph compute (Agent 1, contract approval 2026-12-14 17:33).
// PACKING RULE: 48B vertex stride read as flat array<f32> (12 floats/vertex,
// equivalent to 3 x vec4<f32>); morphDelta f32x3 (12B) via flat array<f32>
// indexing (3 floats/entry). NEVER array<vec3<f32>> — WGSL vec3 aligns to
// 16B and would explode the 48B stride / 12B delta packing.
export const WGSL_MORPH_COMPUTE = /* wgsl */ `
struct Params { vertexCount: u32, activeCount: u32, pad0: u32, pad1: u32 };
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> basePositions: array<f32>;   // flat f32x3
@group(0) @binding(2) var<storage, read_write> interleaved: array<f32>; // flat, stride 12 floats = 48B
@group(0) @binding(3) var<storage, read> morphIndex: array<u32>;
@group(0) @binding(4) var<storage, read> morphDelta: array<f32>;    // flat f32x3, 12B/entry
@group(0) @binding(5) var<storage, read> rangeTable: array<u32>;    // 52 x {offset,count}
@group(0) @binding(6) var<storage, read> weights: array<f32>;       // f32[52]
@group(0) @binding(7) var<storage, read> activeList: array<u32>;    // u32[32]

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let v = gid.x;
  if (v >= params.vertexCount) { return; }
  // Position slot of the 48B interleaved vertex: floats [v*12 .. v*12+2].
  var p = vec3<f32>(basePositions[v * 3u], basePositions[v * 3u + 1u], basePositions[v * 3u + 2u]);
  for (var a = 0u; a < params.activeCount; a++) {
    let morph = activeList[a];
    let w = weights[morph];
    let offset = rangeTable[morph * 2u];
    let count = rangeTable[morph * 2u + 1u];
    // Sparse scan for this vertex (v1 proof; production uses per-vertex
    // reverse index or vertex-shader fetch — schema unchanged).
    for (var e = offset; e < offset + count; e++) {
      if (morphIndex[e] == v) {
        p += vec3<f32>(morphDelta[e * 3u], morphDelta[e * 3u + 1u], morphDelta[e * 3u + 2u]) * w;
      }
    }
  }
  interleaved[v * 12u] = p.x;
  interleaved[v * 12u + 1u] = p.y;
  interleaved[v * 12u + 2u] = p.z;
}
`;

export async function runWgslMorphProof({ interleaved, basePositions, morphIndex,
  morphDelta, rangeTable, weights, activeList, activeCount }) {
  if (!navigator.gpu) throw new Error('navigator.gpu missing');
  const adapter = await navigator.gpu.requestAdapter({ powerPreference: 'high-performance' })
    ?? await navigator.gpu.requestAdapter();
  if (!adapter) throw new Error('requestAdapter null');
  const device = await adapter.requestDevice();
  const vertexCount = basePositions.length / 3;
  const rangeFlat = new Uint32Array(104);
  rangeTable.forEach((r, i) => { rangeFlat[i * 2] = r.offset; rangeFlat[i * 2 + 1] = r.count; });
  const mk = (data, usage) => {
    const buf = device.createBuffer({ size: Math.max(16, data.byteLength), usage, mappedAtCreation: true });
    new data.constructor(buf.getMappedRange()).set(data);
    buf.unmap();
    return buf;
  };
  const STORAGE = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST;
  const params = new Uint32Array([vertexCount, activeCount, 0, 0]);
  const buffers = [
    mk(params, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST),
    mk(basePositions, STORAGE),
    mk(interleaved, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC),
    mk(morphIndex, STORAGE),
    mk(morphDelta, STORAGE),
    mk(rangeFlat, STORAGE),
    mk(weights, STORAGE),
    mk(activeList, STORAGE),
  ];
  const module = device.createShaderModule({ code: WGSL_MORPH_COMPUTE });
  const pipeline = device.createComputePipeline({ layout: 'auto', compute: { module, entryPoint: 'main' } });
  const bindGroup = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: buffers.map((buffer, binding) => ({ binding, resource: { buffer } })),
  });
  const t0 = performance.now();
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginComputePass();
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, bindGroup);
  pass.dispatchWorkgroups(Math.ceil(vertexCount / 64));
  pass.end();
  const readback = device.createBuffer({
    size: interleaved.byteLength, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  encoder.copyBufferToBuffer(buffers[2], 0, readback, 0, interleaved.byteLength);
  device.queue.submit([encoder.finish()]);
  await readback.mapAsync(GPUMapMode.READ);
  const out = new Float32Array(readback.getMappedRange().slice(0));
  readback.unmap();
  const ms = performance.now() - t0;
  const info = adapter.info ?? {};
  return { out, ms, adapterInfo: info };
}
