// Three.js avatar GLB renderer — integrated into the T.A.R.A. app
// (2026-12-14, owner go-ahead). The app embeds this module, the vendored
// three@0.187.0 build, and the bundled GLBs (src/avatar_web.rs) and opens
// assets/avatar-web/index.html from the avatar studio card; the same page
// also runs from a static repo-root server. No CDN at runtime.
//
// Renderer order, always labelled in the status/badge: WebGPURenderer with
// a real WebGPU backend first, WebGL fallback second (three's WebGL2
// backend or WebGLRenderer), plain 2D canvas last. `renderer=webgl`
// forces the labelled WebGL path (used for headless screenshot proof,
// where the WebGPU surface does not composite into captures on this host).
// Every frame is gated by the exact A1 frame-budget policy (83ms focused /
// 250ms unfocused / static reduced motion / paused hidden).
//
// Premium look (avatar-materials.js, materials lane): one call to
// applyAvatarMaterialsAndLighting owns renderer ACES/sRGB/PCFSoft config,
// PMREM room environment, hemi/key/fill/rim/bounce rig, physical materials
// (Cloud pearl #F4F7FB, Bean sage #7FB069, gradient blush) and the contact
// shadow. No second lighting/material spec lives in this file. Poses
// idle/talking/happy/thinking crossfade GLB clip actions.
//
// GPU quality tier (gpu-tier.js): classified from adapter vendor +
// architecture + limits, not the adapter name alone — the headed RTX
// 4050 proof reported vendor=nvidia architecture=lovelace with a blank
// device/description. The tier is reported in the status line and
// returned as gpuTier/qualityConfig; it does not yet drive render
// scale (DRS wiring is a later lane, needs headed re-proof).

import * as THREE from 'three';
import { WebGPURenderer } from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { decide, frameDue } from './frame-budget.js';
import { detectGpuTier } from './gpu-tier.js';
import {
  applyAvatarMaterialsAndLighting,
  classifyAvatarPart,
  paletteForCharacter,
} from './avatar-materials.js';

export const POSES = ['idle', 'talking', 'happy', 'thinking'];
export const CHARACTERS = [
  'bean', 'cloud', 'cube', 'droplet', 'frog',
  'heart', 'pebble', 'star', 'triangle',
];
export const DEFAULT_GLB_URL = '../../assets/avatars/cloud.glb';

export function glbUrlForCharacter(name) {
  const safe = CHARACTERS.includes(name) ? name : 'cloud';
  return `../../assets/avatars/${safe}.glb`;
}

export function characterFromGlbUrl(glbUrl) {
  const file = String(glbUrl).split('/').pop() ?? '';
  const name = file.replace(/\.glb$/i, '').toLowerCase();
  return CHARACTERS.includes(name) ? name : 'cloud';
}

// GLB meshes carry no UVs; derive cheek UVs from the XY bounding box so the
// radial blush gradient fades at the edges instead of a hard disc.
function ensurePlanarUvs(geometry) {
  if (geometry.getAttribute('uv')) return;
  geometry.computeBoundingBox();
  const { min, max } = geometry.boundingBox;
  const pos = geometry.getAttribute('position');
  const uv = new Float32Array(pos.count * 2);
  for (let i = 0; i < pos.count; i += 1) {
    uv[i * 2] = (pos.getX(i) - min.x) / Math.max(max.x - min.x, 0.0001);
    uv[i * 2 + 1] = (pos.getY(i) - min.y) / Math.max(max.y - min.y, 0.0001);
  }
  geometry.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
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
    backend: '2d',
    setPose(p) { if (POSES.includes(p)) { setPoseState(p); draw(); } },
    stop() {},
  };
}

// Starts the Three.js avatar on `canvas`, loading `glbUrl` (default bundled
// cloud.glb). Options: character, pose, forceWebGL, onStatus, onFrame.
// Returns { path, backend, character, bodyColor, clips, morphMeshes,
// gpuTier, qualityConfig, setPose, stop } where path is 'three-webgpu' |
// 'three-webgl-fallback' | 'fallback-2d' and backend is 'webgpu' |
// 'webgl' | '2d'. The label is derived from the renderer's real
// backend, never assumed. gpuTier is the detectGpuTier() result (null
// when WebGL was forced); classification failure never blocks rendering.
export async function startThreeAvatar(canvas, {
  glbUrl = DEFAULT_GLB_URL,
  character = null,
  pose = 'idle',
  forceWebGL = false,
  onStatus = () => {},
  onFrame = null,
} = {}) {
  const charName = CHARACTERS.includes(character) ? character : characterFromGlbUrl(glbUrl);
  let currentPose = POSES.includes(pose) ? pose : 'idle';
  const setPoseState = (p) => { currentPose = p; };

  // Classify before renderer init so the status line can name the tier
  // the adapter actually earns (blank-name RTX included). Observational
  // only for now; a classification error must never block the avatar.
  let gpuTier = null;
  if (!forceWebGL) {
    try {
      gpuTier = await detectGpuTier();
    } catch {
      gpuTier = null;
    }
  }

  let renderer = null;
  let path = 'three-webgpu';
  let backend = 'webgpu';
  try {
    if (!forceWebGL && !navigator.gpu) throw new Error('navigator.gpu missing');
    renderer = new WebGPURenderer({ canvas, antialias: true, alpha: true, forceWebGL });
    await Promise.race([
      renderer.init(),
      new Promise((_, reject) => setTimeout(() => reject(new Error('WebGPU init timeout 5s')), 5000)),
    ]);
    if (renderer.backend?.isWebGPUBackend !== true) {
      backend = 'webgl';
      path = 'three-webgl-fallback';
      onStatus(forceWebGL
        ? 'WebGL fallback (forced) — WebGPU not used'
        : 'WebGPU unavailable — WebGL fallback');
    }
  } catch (webgpuError) {
    try {
      renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true });
      backend = 'webgl';
      path = 'three-webgl-fallback';
      onStatus(`WebGPU unavailable (${webgpuError.message}) — WebGL fallback`);
    } catch (webglError) {
      return fallback2d(canvas, () => currentPose, onStatus,
        `WebGPU: ${webgpuError.message}; WebGL: ${webglError.message}`, setPoseState);
    }
  }
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setSize(canvas.width, canvas.height, false);
  renderer.setClearColor(0x000000, 0);
  // Tone mapping / colour space / shadow map are configured by
  // applyAvatarMaterialsAndLighting once the model is loaded.
  if ('onDeviceLost' in renderer) {
    renderer.onDeviceLost = (info) => {
      onStatus(`GPU device lost (${info?.message ?? 'unknown'}) — native fallback required`);
    };
  }

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(35, canvas.width / canvas.height, 0.1, 100);
  camera.position.set(0, 0.35, 4.4);
  camera.lookAt(0, 0, 0);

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

  // Cheek meshes carry no UVs in the shipped GLBs; derive planar UVs so
  // the materials lane can apply its gradient-blush alphaMap instead of
  // the flat-translucent fallback.
  let morphMeshes = 0;
  model.traverse((node) => {
    if (!node.isMesh) return;
    if (node.morphTargetInfluences?.length) morphMeshes += 1;
    const mats = Array.isArray(node.material) ? node.material : [node.material];
    if (mats.some((m) => classifyAvatarPart(node.name, m?.name) === 'cheek')) {
      ensurePlanarUvs(node.geometry);
    }
  });

  const avatarLook = applyAvatarMaterialsAndLighting(THREE, {
    renderer, scene, model, character: charName,
  });

  const mixer = new THREE.AnimationMixer(model);
  const actions = new Map();
  for (const clip of gltf.animations) {
    actions.set(clip.name, mixer.clipAction(clip));
  }
  let activeAction = null;
  const playPose = (p) => {
    const next = actions.get(p) ?? actions.get('idle');
    if (!next || next === activeAction) return;
    next.reset().setLoop(THREE.LoopRepeat).fadeIn(0.15).play();
    activeAction?.fadeOut(0.15);
    activeAction = next;
  };
  playPose(currentPose);

  let raf = 0;
  let stopped = false;
  let lastFrameMs = null;
  let lastTickMs = null;
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
  const frame = (nowMs) => {
    if (stopped) return;
    raf = requestAnimationFrame(frame);
    const decision = decide({
      visibility: document.hidden
        ? 'hidden'
        : document.hasFocus() ? 'visible-focused' : 'visible-unfocused',
      animating: true,
      reducedMotion: reducedMotion.matches,
      surfacePx: Math.min(canvas.width, canvas.height),
    });
    const elapsed = lastFrameMs === null ? null : nowMs - lastFrameMs;
    if (!frameDue(decision, elapsed)) return;
    const dt = lastTickMs === null ? 0 : Math.min((nowMs - lastTickMs) / 1000, 0.25);
    lastFrameMs = nowMs;
    lastTickMs = nowMs;
    if (decision.kind === 'animate') mixer.update(dt);
    const renderStart = performance.now();
    renderer.render(scene, camera);
    if (onFrame) onFrame({ renderMs: performance.now() - renderStart, intervalMs: elapsed, pose: currentPose, path });
  };
  raf = requestAnimationFrame(frame);
  const tierLabel = gpuTier
    ? `gpuTier=${gpuTier.tier} ${gpuTier.config.name} (${gpuTier.identity}; ${gpuTier.source})`
    : 'gpuTier=unclassified';
  onStatus(
    `${path} active; GLB ${glbUrl.split('/').pop()} clips=[${[...actions.keys()].join(',')}] ` +
    `morphMeshes=${morphMeshes} materials=${avatarLook.materials.total} ` +
    `env=${avatarLook.environment.ok ? 'pmrem' : 'unavailable'}; ${tierLabel}; ` +
    `frame cap per A1 budget (83ms focused / 250ms unfocused)`);

  return {
    path,
    backend,
    character: charName,
    bodyColor: paletteForCharacter(charName).body,
    avatarLook,
    gpuTier,
    qualityConfig: gpuTier?.config ?? null,
    clips: [...actions.keys()],
    morphMeshes,
    setPose(p) {
      if (POSES.includes(p)) { currentPose = p; playPose(p); lastFrameMs = null; }
    },
    stop() {
      stopped = true;
      cancelAnimationFrame(raf);
      mixer.stopAllAction();
      avatarLook.dispose();
      renderer.dispose?.();
    },
  };
}
