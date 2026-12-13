// Dependency-free WebGPU avatar prototype seam (Lane C, 2026-12-13).
//
// Three.js is NOT vendored in this repo and must not be fetched without an
// owner/coordinator decision, so this prototype uses plain WebGPU + WGSL to
// prove the seam: feature-detect, render a shaded character stand-in with
// the four native poses (idle/talking/happy/thinking), gate every frame
// through the A1 frame-budget policy, and fall back cleanly when WebGPU is
// unavailable. The shipping path remains the native CPU GLB renderer
// (src/avatar3d.rs); nothing here replaces it.
//
// Not proven here: GLB loading, morph/clip animation, reference-video
// match, GPU frame time on any device. See docs/Avatar WebGPU Feasibility.md.

import { decide, frameDue } from './frame-budget.js';

export const POSES = ['idle', 'talking', 'happy', 'thinking'];

// Pose motion parameters (bob amplitude Hz/px, squash, tilt rad). Stand-ins
// for the native morph clips until GLB animation is wired.
const POSE_MOTION = {
  idle: { bobHz: 0.5, bobPx: 0.02, squash: 0.0, tilt: 0.0 },
  talking: { bobHz: 3.0, bobPx: 0.03, squash: 0.06, tilt: 0.0 },
  happy: { bobHz: 1.5, bobPx: 0.08, squash: 0.1, tilt: 0.0 },
  thinking: { bobHz: 0.25, bobPx: 0.01, squash: 0.0, tilt: 0.18 },
};

const WGSL = /* wgsl */ `
struct Uniforms {
  mvp: mat4x4<f32>,
  color: vec4<f32>,
  light_dir: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) normal: vec3<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> VsOut {
  var out: VsOut;
  out.pos = u.mvp * vec4<f32>(position, 1.0);
  out.normal = normal;
  return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let n = normalize(in.normal);
  let diffuse = max(dot(n, normalize(u.light_dir.xyz)), 0.0);
  let rim = pow(1.0 - abs(n.z), 3.0) * 0.35;
  let rgb = u.color.rgb * (0.35 + 0.65 * diffuse) + vec3<f32>(rim);
  return vec4<f32>(rgb, 1.0);
}
`;

function sphereGeometry(rings = 24, sectors = 32) {
  const positions = [];
  const normals = [];
  const indices = [];
  for (let r = 0; r <= rings; r++) {
    const phi = (r / rings) * Math.PI;
    for (let s = 0; s <= sectors; s++) {
      const theta = (s / sectors) * Math.PI * 2;
      const x = Math.sin(phi) * Math.cos(theta);
      const y = Math.cos(phi);
      const z = Math.sin(phi) * Math.sin(theta);
      positions.push(x, y, z);
      normals.push(x, y, z);
    }
  }
  for (let r = 0; r < rings; r++) {
    for (let s = 0; s < sectors; s++) {
      const a = r * (sectors + 1) + s;
      const b = a + sectors + 1;
      indices.push(a, b, a + 1, b, b + 1, a + 1);
    }
  }
  return {
    positions: new Float32Array(positions),
    normals: new Float32Array(normals),
    indices: new Uint32Array(indices),
  };
}

function mvpMatrix(tSeconds, pose, aspect) {
  const m = POSE_MOTION[pose] ?? POSE_MOTION.idle;
  const bob = Math.sin(tSeconds * m.bobHz * Math.PI * 2) * m.bobPx;
  const squash = 1 + Math.sin(tSeconds * m.bobHz * Math.PI * 2) * m.squash;
  const rotY = Math.sin(tSeconds * 0.4) * 0.35;
  const cosY = Math.cos(rotY);
  const sinY = Math.sin(rotY);
  const cosT = Math.cos(m.tilt);
  const sinT = Math.sin(m.tilt);
  const scale = 0.72;
  // Column-major: perspective-ish ortho fit, tilt (z), yaw (y), squash/bob.
  const sx = scale / Math.max(aspect, 0.5);
  const sy = scale * squash;
  return new Float32Array([
    sx * (cosY * cosT), sx * (cosY * sinT), -sx * sinY, 0,
    -sy * sinT, sy * cosT, 0, 0,
    scale * sinY * cosT, scale * sinY * sinT, scale * cosY, 0,
    0, bob, 0, 1,
  ]);
}

export async function detectWebGpu() {
  if (!('gpu' in navigator)) return { ok: false, reason: 'navigator.gpu missing' };
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) return { ok: false, reason: 'no WebGPU adapter' };
  return { ok: true, adapter };
}

// Starts the avatar on `canvas`. Returns a handle { path, setPose, stop }
// where path is 'webgpu' or 'fallback-2d'. onStatus(text) reports the path
// and frame cap so the UI never claims a GPU rate it did not measure.
export async function startAvatar(canvas, { pose = 'idle', color = [0.45, 0.75, 1.0], onStatus = () => {} } = {}) {
  let currentPose = POSES.includes(pose) ? pose : 'idle';
  const detected = await detectWebGpu().catch((e) => ({ ok: false, reason: String(e) }));
  if (!detected.ok) {
    return startFallback2d(canvas, () => currentPose, color, onStatus, detected.reason,
      (p) => { currentPose = p; });
  }

  const device = await detected.adapter.requestDevice();
  const context = canvas.getContext('webgpu');
  const format = navigator.gpu.getPreferredCanvasFormat();
  context.configure({ device, format, alphaMode: 'opaque' });

  const geo = sphereGeometry();
  const makeBuffer = (data, usage) => {
    const buf = device.createBuffer({ size: data.byteLength, usage, mappedAtCreation: true });
    new data.constructor(buf.getMappedRange()).set(data);
    buf.unmap();
    return buf;
  };
  const posBuf = makeBuffer(geo.positions, GPUBufferUsage.VERTEX);
  const normBuf = makeBuffer(geo.normals, GPUBufferUsage.VERTEX);
  const idxBuf = makeBuffer(geo.indices, GPUBufferUsage.INDEX);
  const uniformBuf = device.createBuffer({
    size: 64 + 16 + 16,
    usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
  });

  const module = device.createShaderModule({ code: WGSL });
  const pipeline = device.createRenderPipeline({
    layout: 'auto',
    vertex: {
      module,
      entryPoint: 'vs_main',
      buffers: [
        { arrayStride: 12, attributes: [{ shaderLocation: 0, offset: 0, format: 'float32x3' }] },
        { arrayStride: 12, attributes: [{ shaderLocation: 1, offset: 0, format: 'float32x3' }] },
      ],
    },
    fragment: { module, entryPoint: 'fs_main', targets: [{ format }] },
    primitive: { topology: 'triangle-list', cullMode: 'back' },
    depthStencil: { format: 'depth24plus', depthWriteEnabled: true, depthCompare: 'less' },
  });
  const bindGroup = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: [{ binding: 0, resource: { buffer: uniformBuf } }],
  });

  let depthTex = null;
  let raf = 0;
  let stopped = false;
  let lastFrameMs = null;
  const startMs = performance.now();
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

  device.lost.then(() => {
    if (!stopped) onStatus('WebGPU device lost — native fallback required');
  });

  const frame = (nowMs) => {
    if (stopped) return;
    raf = requestAnimationFrame(frame);
    const decision = decide({
      visibility: document.hidden
        ? 'hidden'
        : document.hasFocus()
          ? 'visible-focused'
          : 'visible-unfocused',
      animating: true,
      reducedMotion: reducedMotion.matches,
      surfacePx: Math.min(canvas.width, canvas.height),
    });
    const elapsed = lastFrameMs === null ? null : nowMs - lastFrameMs;
    if (!frameDue(decision, elapsed)) return;
    lastFrameMs = nowMs;

    if (!depthTex || depthTex.width !== canvas.width || depthTex.height !== canvas.height) {
      depthTex?.destroy();
      depthTex = device.createTexture({
        size: [canvas.width, canvas.height],
        format: 'depth24plus',
        usage: GPUTextureUsage.RENDER_ATTACHMENT,
      });
    }
    const t = (nowMs - startMs) / 1000;
    const uniforms = new Float32Array(24);
    uniforms.set(mvpMatrix(t, currentPose, canvas.width / canvas.height), 0);
    uniforms.set([...color, 1], 16);
    uniforms.set([0.4, 0.8, 0.6, 0], 20);
    device.queue.writeBuffer(uniformBuf, 0, uniforms);

    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: context.getCurrentTexture().createView(),
        clearValue: { r: 0.08, g: 0.09, b: 0.12, a: 1 },
        loadOp: 'clear',
        storeOp: 'store',
      }],
      depthStencilAttachment: {
        view: depthTex.createView(),
        depthClearValue: 1,
        depthLoadOp: 'clear',
        depthStoreOp: 'store',
      },
    });
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, bindGroup);
    pass.setVertexBuffer(0, posBuf);
    pass.setVertexBuffer(1, normBuf);
    pass.setIndexBuffer(idxBuf, 'uint32');
    pass.drawIndexed(geo.indices.length);
    pass.end();
    device.queue.submit([encoder.finish()]);
  };
  raf = requestAnimationFrame(frame);
  onStatus('WebGPU path active; frame cap per A1 budget (83ms focused / 250ms unfocused)');

  return {
    path: 'webgpu',
    setPose(p) { if (POSES.includes(p)) { currentPose = p; lastFrameMs = null; } },
    stop() { stopped = true; cancelAnimationFrame(raf); depthTex?.destroy(); },
  };
}

function startFallback2d(canvas, getPose, color, onStatus, reason, setPoseState) {
  const ctx = canvas.getContext('2d');
  const [r, g, b] = color.map((c) => Math.round(c * 255));
  const draw = () => {
    const { width: w, height: h } = canvas;
    ctx.fillStyle = '#14171f';
    ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = `rgb(${r},${g},${b})`;
    ctx.beginPath();
    ctx.arc(w / 2, h / 2, Math.min(w, h) * 0.32, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#e8ecf4';
    ctx.font = `${Math.max(12, h * 0.07)}px system-ui, sans-serif`;
    ctx.textAlign = 'center';
    ctx.fillText(getPose(), w / 2, h * 0.92);
  };
  draw();
  onStatus(`WebGPU unavailable (${reason}) — 2D fallback shown; native renderer remains shipping path`);
  return {
    path: 'fallback-2d',
    setPose(p) { if (POSES.includes(p)) { setPoseState(p); draw(); } },
    stop() {},
  };
}
