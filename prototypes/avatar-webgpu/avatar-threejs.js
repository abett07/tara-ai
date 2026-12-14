// Three.js avatar GLB prototype (Lane D, 2026-12-13).
// Owner authorized vendoring Three.js + loading avatar GLB. Vendored
// three@0.187.0 (MIT, see vendor/three/LICENSE + docs/Avatar Three.js GLB.md)
// is loaded offline via import map; no CDN at runtime. WebGPURenderer is
// tried first, WebGLRenderer is the labelled fallback, and a plain 2D
// canvas is the last resort. The shipping path remains the native CPU GLB
// renderer; nothing here replaces it. Every frame is gated by the exact A1
// frame-budget policy (83ms focused / 250ms unfocused / static reduced
// motion / paused hidden). No frame-time claim is made without measurement.

import * as THREE from 'three';
import { WebGPURenderer } from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { decide, frameDue } from './frame-budget.js';
import {
  POSES, CROSSFADE_MS, CROSSFADE_SECONDS, FROZEN_TIMES,
} from './avatar-animations.js';

export { POSES };
export const CHARACTERS = [
  'bean', 'cloud', 'cube', 'droplet', 'frog',
  'heart', 'pebble', 'star', 'triangle',
];
export const DEFAULT_GLB_URL = '../../assets/avatars/cloud.glb';

export function glbUrlForCharacter(name) {
  const safe = CHARACTERS.includes(name) ? name : 'cloud';
  return `../../assets/avatars/${safe}.glb`;
}

function fallback2d(canvas, getPose, onStatus, reason, setPoseState) {
  const ctx = canvas.getContext('2d');
  const draw = () => {
    const { width: w, height: h } = canvas;
    ctx.fillStyle = '#14171f';
    ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = '#73bfff';
    ctx.beginPath();
    ctx.arc(w / 2, h / 2, Math.min(w, h) * 0.32, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#e8ecf4';
    ctx.font = `${Math.max(12, h * 0.07)}px system-ui, sans-serif`;
    ctx.textAlign = 'center';
    ctx.fillText(getPose(), w / 2, h * 0.92);
  };
  draw();
  onStatus(`Three.js GLB unavailable (${reason}) — 2D fallback; native renderer remains shipping path`);
  return {
    path: 'fallback-2d',
    clips: [],
    clipDurations: {},
    morphMeshes: 0,
    get pose() { return getPose(); },
    frozen: true,
    setPose(p) { if (POSES.includes(p)) { setPoseState(p); draw(); } },
    stop() {},
  };
}

// Starts the Three.js avatar on `canvas`, loading `glbUrl` (default bundled
// cloud.glb). Returns { path, setPose, stop, clips, morphMeshes } where
// path is 'three-webgpu' | 'three-webgl-fallback' | 'fallback-2d'.
export async function startThreeAvatar(canvas, {
  glbUrl = DEFAULT_GLB_URL,
  pose = 'idle',
  onStatus = () => {},
  onFrame = null,
  // null = follow prefers-reduced-motion; true/false forces the freeze.
  reducedMotion = null,
  // Freeze the clip at this many seconds (deterministic stills/QA shots).
  stillAt = null,
} = {}) {
  let currentPose = POSES.includes(pose) ? pose : 'idle';
  const setPoseState = (p) => { currentPose = p; };

  let renderer = null;
  let path = 'three-webgpu';
  try {
    if (!('gpu' in navigator)) throw new Error('navigator.gpu missing');
    renderer = new WebGPURenderer({ canvas, antialias: true });
    await Promise.race([
      renderer.init(),
      new Promise((_, reject) => setTimeout(() => reject(new Error("WebGPU init timeout 5s")), 5000)),
    ]);
  } catch (webgpuError) {
    try {
      renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
      path = 'three-webgl-fallback';
      onStatus(`WebGPU unavailable (${webgpuError.message}) — WebGL fallback`);
    } catch (webglError) {
      return fallback2d(canvas, () => currentPose, onStatus,
        `WebGPU: ${webgpuError.message}; WebGL: ${webglError.message}`, setPoseState);
    }
  }
  renderer.setSize(canvas.width, canvas.height, false);
  renderer.setClearColor(0x14171f, 1);
  if ('onDeviceLost' in renderer) {
    renderer.onDeviceLost = (info) => {
      onStatus(`GPU device lost (${info?.message ?? 'unknown'}) — native fallback required`);
    };
  }

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(35, canvas.width / canvas.height, 0.1, 100);
  camera.position.set(0, 0.4, 4.2);
  camera.lookAt(0, 0, 0);
  scene.add(new THREE.HemisphereLight(0xffffff, 0x33415c, 1.6));
  const key = new THREE.DirectionalLight(0xffffff, 2.2);
  key.position.set(2, 3, 4);
  scene.add(key);

  let gltf;
  try {
    gltf = await new GLTFLoader().loadAsync(glbUrl);
  } catch (loadError) {
    renderer.dispose?.();
    return fallback2d(canvas, () => currentPose, onStatus,
      `GLB load failed: ${loadError.message}`, setPoseState);
  }

  const model = gltf.scene;
  const box = new THREE.Box3().setFromObject(model);
  const size = box.getSize(new THREE.Vector3());
  const center = box.getCenter(new THREE.Vector3());
  const scale = 2.2 / Math.max(size.x, size.y, size.z, 0.001);
  model.scale.setScalar(scale);
  model.position.set(-center.x * scale, -center.y * scale, -center.z * scale);
  scene.add(model);

  let morphMeshes = 0;
  model.traverse((node) => {
    if (node.isMesh && node.morphTargetInfluences?.length) morphMeshes += 1;
  });

  const mixer = new THREE.AnimationMixer(model);
  const actions = new Map();
  for (const clip of gltf.animations) {
    actions.set(clip.name, mixer.clipAction(clip));
  }
  const reducedQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
  const isFrozen = () => stillAt !== null
    || (reducedMotion !== null ? reducedMotion : reducedQuery.matches);
  let activeAction = null;
  let staticDirty = true;
  const playPose = (p) => {
    const next = actions.get(p) ?? actions.get('idle');
    if (!next) return;
    if (isFrozen()) {
      // Reduced motion: hold the representative frozen frame, no fade,
      // no mixer advance. setPose swaps stills instantly.
      for (const action of actions.values()) {
        if (action !== next) action.stop();
      }
      next.reset().setLoop(THREE.LoopRepeat);
      next.time = stillAt !== null ? stillAt : (FROZEN_TIMES[p] ?? 0);
      next.paused = true;
      next.setEffectiveWeight(1).play();
      activeAction = next;
      staticDirty = true;
      return;
    }
    if (next === activeAction && !next.paused) return;
    next.reset().setLoop(THREE.LoopRepeat).fadeIn(CROSSFADE_SECONDS).play();
    if (activeAction && activeAction !== next) {
      activeAction.fadeOut(CROSSFADE_SECONDS);
    }
    activeAction = next;
  };
  playPose(currentPose);

  let raf = 0;
  let stopped = false;
  let lastFrameMs = null;
  let lastTickMs = null;
  const onReducedChange = () => {
    playPose(currentPose);
    lastFrameMs = null;
    lastTickMs = null;
  };
  reducedQuery.addEventListener?.('change', onReducedChange);
  const frame = (nowMs) => {
    if (stopped) return;
    raf = requestAnimationFrame(frame);
    const decision = decide({
      visibility: document.hidden
        ? 'hidden'
        : document.hasFocus() ? 'visible-focused' : 'visible-unfocused',
      animating: true,
      reducedMotion: isFrozen(),
      surfacePx: Math.min(canvas.width, canvas.height),
    });
    const elapsed = lastFrameMs === null ? null : nowMs - lastFrameMs;
    if (!frameDue(decision, elapsed)) return;
    const dt = lastTickMs === null ? 0 : Math.min((nowMs - lastTickMs) / 1000, 0.25);
    lastFrameMs = nowMs;
    lastTickMs = nowMs;
    if (decision.kind === 'animate') {
      mixer.update(dt);
    } else if (staticDirty) {
      mixer.update(0);
      staticDirty = false;
    }
    const renderStart = performance.now();
    renderer.render(scene, camera);
    if (onFrame) onFrame({ renderMs: performance.now() - renderStart, intervalMs: elapsed, pose: currentPose, path });
  };
  raf = requestAnimationFrame(frame);
  onStatus(
    `${path} active; GLB ${glbUrl.split('/').pop()} clips=[${[...actions.keys()].join(',')}] ` +
    `morphMeshes=${morphMeshes}; crossfade ${CROSSFADE_MS}ms` +
    `${isFrozen() ? '; reduced-motion frozen frame' : ''}; ` +
    `frame cap per A1 budget (83ms focused / 250ms unfocused)`);

  return {
    path,
    clips: [...actions.keys()],
    clipDurations: Object.fromEntries(
      gltf.animations.map((clip) => [clip.name, clip.duration])),
    morphMeshes,
    get pose() { return currentPose; },
    get frozen() { return isFrozen(); },
    setPose(p) {
      if (POSES.includes(p)) { currentPose = p; playPose(p); lastFrameMs = null; }
    },
    stop() {
      stopped = true;
      reducedQuery.removeEventListener?.('change', onReducedChange);
      cancelAnimationFrame(raf);
      mixer.stopAllAction();
      renderer.dispose?.();
    },
  };
}
