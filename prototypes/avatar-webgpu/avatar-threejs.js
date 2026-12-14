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
// Premium look (avatar-style.js): Cloud pearl #F4F7FB, Bean sage #7FB069,
// ACES tone mapping, warm key + cool fill + rim + hemisphere 0.55, PCFSoft
// shadows + contact blob, MeshPhysicalMaterial body/eye/glint, gradient
// blush. Poses idle/talking/happy/thinking crossfade GLB clip actions.

import * as THREE from 'three';
import { WebGPURenderer } from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { decide, frameDue } from './frame-budget.js';
import {
  POSES, CROSSFADE_MS, CROSSFADE_SECONDS, FROZEN_TIMES,
} from './avatar-animations.js';
import { BODY_COLORS, LIGHTING, RENDERER_SPEC, materialSpecFor } from './avatar-style.js';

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

export function characterFromGlbUrl(glbUrl) {
  const file = String(glbUrl).split('/').pop() ?? '';
  const name = file.replace(/\.glb$/i, '').toLowerCase();
  return CHARACTERS.includes(name) ? name : 'cloud';
}

function radialTexture(stops, size = 128) {
  const c = document.createElement('canvas');
  c.width = c.height = size;
  const ctx = c.getContext('2d');
  const g = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  for (const [offset, color] of stops) g.addColorStop(offset, color);
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, size, size);
  const texture = new THREE.CanvasTexture(c);
  texture.colorSpace = THREE.SRGBColorSpace;
  return texture;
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

function premiumMaterial(mesh, character, blushTexture) {
  const spec = materialSpecFor(mesh.material?.name ?? '', character);
  const params = {
    roughness: spec.roughness,
    clearcoat: spec.clearcoat,
    clearcoatRoughness: spec.clearcoatRoughness ?? 0.35,
    metalness: 0,
  };
  if (spec.color) params.color = new THREE.Color(spec.color);
  else if (mesh.material?.color) params.color = mesh.material.color.clone();
  if (spec.emissive) {
    params.emissive = new THREE.Color(spec.emissive);
    params.emissiveIntensity = spec.emissiveIntensity ?? 1;
  }
  if (spec.gradientBlush) {
    ensurePlanarUvs(mesh.geometry);
    params.map = blushTexture;
    params.transparent = true;
    params.depthWrite = false;
    params.polygonOffset = true;
    params.polygonOffsetFactor = -1;
  }
  mesh.castShadow = spec.castShadow;
  mesh.receiveShadow = false;
  return new THREE.MeshPhysicalMaterial(params);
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
    character: null,
    bodyColor: null,
    clips: [],
    clipDurations: {},
    morphMeshes: 0,
    get pose() { return getPose(); },
    frozen: true,
    reducedMotion: true,
    setPose(p) { if (POSES.includes(p)) { setPoseState(p); draw(); } },
    stop() {},
  };
}

// Starts the Three.js avatar on `canvas`, loading `glbUrl` (default bundled
// cloud.glb). Options: character, pose, forceWebGL, onStatus, onFrame.
// Returns { path, backend, character, bodyColor, clips, morphMeshes,
// setPose, stop } where path is 'three-webgpu' | 'three-webgl-fallback' |
// 'fallback-2d' and backend is 'webgpu' | 'webgl' | '2d'. The label is
// derived from the renderer's real backend, never assumed.
export async function startThreeAvatar(canvas, {
  glbUrl = DEFAULT_GLB_URL,
  character = null,
  pose = 'idle',
  forceWebGL = false,
  onStatus = () => {},
  onFrame = null,
  // null = follow prefers-reduced-motion; true/false forces the freeze.
  reducedMotion = null,
  // Freeze the clip at this many seconds (deterministic stills/QA shots).
  stillAt = null,
} = {}) {
  const charName = CHARACTERS.includes(character) ? character : characterFromGlbUrl(glbUrl);
  let currentPose = POSES.includes(pose) ? pose : 'idle';
  const setPoseState = (p) => { currentPose = p; };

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
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = RENDERER_SPEC.toneMappingExposure;
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  if ('onDeviceLost' in renderer) {
    renderer.onDeviceLost = (info) => {
      onStatus(`GPU device lost (${info?.message ?? 'unknown'}) — native fallback required`);
    };
  }

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(35, canvas.width / canvas.height, 0.1, 100);
  camera.position.set(0, 0.35, 4.4);
  camera.lookAt(0, 0, 0);

  const hemi = new THREE.HemisphereLight(
    LIGHTING.hemisphere.sky, LIGHTING.hemisphere.ground, LIGHTING.hemisphere.intensity);
  scene.add(hemi);
  const key = new THREE.DirectionalLight(LIGHTING.key.color, LIGHTING.key.intensity);
  key.position.set(...LIGHTING.key.position);
  key.castShadow = true;
  key.shadow.mapSize.set(1024, 1024);
  key.shadow.camera.left = -2;
  key.shadow.camera.right = 2;
  key.shadow.camera.top = 2;
  key.shadow.camera.bottom = -2;
  key.shadow.camera.near = 0.5;
  key.shadow.camera.far = 12;
  key.shadow.bias = -0.0005;
  scene.add(key);
  const fill = new THREE.DirectionalLight(LIGHTING.fill.color, LIGHTING.fill.intensity);
  fill.position.set(...LIGHTING.fill.position);
  scene.add(fill);
  const rim = new THREE.DirectionalLight(LIGHTING.rim.color, LIGHTING.rim.intensity);
  rim.position.set(...LIGHTING.rim.position);
  scene.add(rim);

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

  const blushTexture = radialTexture([
    [0, 'rgba(244,143,177,0.85)'],
    [0.55, 'rgba(244,143,177,0.45)'],
    [1, 'rgba(244,143,177,0)'],
  ]);
  let morphMeshes = 0;
  model.traverse((node) => {
    if (!node.isMesh) return;
    if (node.morphTargetInfluences?.length) morphMeshes += 1;
    node.material = premiumMaterial(node, charName, blushTexture);
  });

  // Ground: PCFSoft shadow catcher + soft contact blob under the model.
  const groundY = (-size.y * scale) / 2 - 0.03;
  const catcher = new THREE.Mesh(
    new THREE.PlaneGeometry(6, 6),
    new THREE.ShadowMaterial({ opacity: 0.18 }));
  catcher.rotation.x = -Math.PI / 2;
  catcher.position.y = groundY;
  catcher.receiveShadow = true;
  scene.add(catcher);
  const blob = new THREE.Mesh(
    new THREE.PlaneGeometry(2.3, 1.5),
    new THREE.MeshBasicMaterial({
      map: radialTexture([[0, 'rgba(10,14,24,0.42)'], [0.6, 'rgba(10,14,24,0.18)'], [1, 'rgba(10,14,24,0)']]),
      transparent: true,
      depthWrite: false,
    }));
  blob.rotation.x = -Math.PI / 2;
  blob.position.y = groundY + 0.005;
  scene.add(blob);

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
    backend,
    character: charName,
    bodyColor: BODY_COLORS[charName] ?? null,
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
