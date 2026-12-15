// Agent 3 FIX PASS (Abett audit 2026-12-14 17:48) — TSL port.
// Skin LUT+SH, dual-layer eye, Kajiya-Kay hair authored in Three.js TSL
// NodeMaterial so ONE codebase compiles to WGSL (WebGPURenderer r187) and
// GLSL (WebGL2 fallback). No raw GLSL ShaderMaterial, no onBeforeCompile.
// THREE + TSL are dependency-injected (vendored three, no CDN).
import { STUDIO_SH_L2, NEON_PURPLE_HDR } from './avatar-materials.js';

// Anchors measured from Agent 2 ICT lod0 buffers (metres, +Y up, +Z front):
// eyeBlink morph weighted centroids, bbox 0.248x0.338x0.223, neck slice
// y=-0.09 x=+-0.057 z=[-0.062,0.062], shoulder slice y=-0.15 x=+-0.124.
export const ICT_ANCHORS = Object.freeze({
  eyeLeft: [0.0329, 0.0365, 0.0953], eyeRight: [-0.0329, 0.0365, 0.0953],
  eyeRadius: 0.0112,
  scalpCenter: [0, 0.042, 0.002], scalpRadii: [0.088, 0.104, 0.098],
  bunCenter: [0, 0.163, -0.048], bunRadius: 0.041,
  earLeft: [0.090, 0.008, -0.002], earRight: [-0.090, 0.008, -0.002],
  neckRing: { y: -0.088, rx: 0.060, rz: 0.062, cz: 0.0 },
  shoulderRing: { y: -0.152, rx: 0.128, rz: 0.088, cz: -0.012 },
  bustBottomY: -0.193,
});

const KEY_DIR = [0.45, 0.75, 0.65];

function shNode(TSL) {
  const { Fn, vec3, float } = TSL;
  const c = STUDIO_SH_L2.map(v => vec3(v[0], v[1], v[2]));
  // L2 SH basis matching avatar-materials.js SH_GLSL evalSHL2.
  return Fn(([n]) => {
    const x = n.x, y = n.y, z = n.z;
    return c[0].mul(0.282095)
      .add(c[1].mul(y.mul(0.488603)))
      .add(c[2].mul(z.mul(0.488603)))
      .add(c[3].mul(x.mul(0.488603)))
      .add(c[4].mul(x.mul(y).mul(1.092548)))
      .add(c[5].mul(y.mul(z).mul(1.092548)))
      .add(c[6].mul(z.mul(z).mul(3.0).sub(1.0).mul(0.315392)))
      .add(c[7].mul(x.mul(z).mul(1.092548)))
      .add(c[8].mul(x.mul(x).sub(y.mul(y)).mul(0.546274)))
      .max(vec3(0.0));
  });
}

function hashNode(TSL) {
  const { Fn, float, fract, sin, dot, vec3 } = TSL;
  return Fn(([p]) => fract(sin(dot(p, vec3(127.1, 311.7, 74.7))).mul(43758.5453)));
}

// ------------------------------------------------------------------ skin
// MeshPhysicalNodeMaterial: albedo+freckles in colorNode; pre-integrated
// LUT (ONE texture fetch) + SH ambient injected via emissiveNode so the
// terminator red-bleed survives standard-material lighting on both
// backends. Pore micro-normal perturbs normalNode.
export function createSkinMaterialTSL(THREE, TSL, { lutTexture, curvature = 0.45, microPore = true } = {}) {
  // UX pivot 17:57: compact widget skips micro-pore/SSSS (aliasing/waste at
  // 96-160px); studio close-up keeps it. Skin LUT stays on both.
  const { vec2, vec3, float, texture, uv, positionLocal, normalLocal,
    normalWorld, transformNormalToView, dot, normalize, mix, smoothstep,
    floor, uniform } = TSL;
  const evalSH = shNode(TSL);
  const hash = hashNode(TSL);
  const keyDir = normalize(vec3(...KEY_DIR));
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.42, metalness: 0.0, clearcoat: 0.18,
    clearcoatRoughness: 0.5, sheen: 0.35, sheenRoughness: 0.6,
  });
  mat.sheenColor = new THREE.Color('#E8A37C');
  const p = positionLocal;
  const spot = smoothstep(0.985, 0.999, hash(floor(p.mul(760.0))))
    .mul(smoothstep(0.15, 0.55, normalWorld.z));
  const albedo = mix(vec3(0.62, 0.42, 0.30),
    vec3(0.62, 0.42, 0.30).mul(vec3(0.52, 0.36, 0.28)), spot.mul(0.85));
  mat.colorNode = albedo;
  const ndotl = dot(normalize(normalWorld), keyDir);
  const lut = texture(lutTexture, vec2(ndotl.mul(0.5).add(0.5), float(curvature * 0.5))).rgb;
  const ambient = evalSH(normalize(normalWorld)).mul(0.55);
  // LUT diffuse + SH as emissive term, scaled so standard lighting on top
  // does not double-expose; red bleed at terminator comes from lut itself.
  mat.emissiveNode = albedo.mul(lut.mul(vec3(1.0, 0.89, 0.76)).mul(0.38).add(ambient.mul(0.45)));
  const micro = vec3(hash(floor(p.mul(900.0))),
    hash(floor(p.mul(900.0)).add(7.0)), hash(floor(p.mul(900.0)).add(13.0))).sub(0.5);
  if (microPore) {
    mat.normalNode = transformNormalToView(normalize(normalLocal.add(micro.mul(0.07))));
  }
  mat.roughnessNode = float(0.42);
  return mat;
}

// ------------------------------------------------------------------ eyes
// Dual-layer: iris sphere (parallax pattern in TSL) + cornea shell
// (MeshPhysicalNodeMaterial clearcoat). Tearline band in iris emissive.
export function createIrisMaterialTSL(THREE, TSL, { radius = ICT_ANCHORS.eyeRadius } = {}) {
  const { vec2, vec3, float, positionLocal, normalLocal, normalWorld, cameraPosition,
    positionWorld, normalize, dot, mix, smoothstep, sin, atan, length, pow, max } = TSL;
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.12, metalness: 0.0, clearcoat: 1.0, clearcoatRoughness: 0.05,
  });
  const keyDir = normalize(vec3(...KEY_DIR));
  const N = normalize(normalWorld);
  const V = normalize(cameraPosition.sub(positionWorld));
  const p0 = normalLocal.xy.mul(2.2); // merged geometry: pattern from sphere normal, not offset position
  const p = p0.sub(V.xy.mul(0.30).mul(float(1.0).sub(dot(p0, p0).mul(0.5))));
  const r = length(p);
  const ang = atan(p.y, p.x);
  const fibres = sin(ang.mul(46.0).add(sin(r.mul(24.0)).mul(2.2))).mul(0.5).add(0.5);
  let iris = mix(vec3(0.15, 0.06, 0.02), vec3(0.66, 0.36, 0.10), smoothstep(0.12, 0.78, r));
  iris = iris.mul(fibres.mul(0.5).add(0.72));
  iris = mix(iris, vec3(0.04, 0.03, 0.02), smoothstep(0.80, 0.97, r)); // limbal
  iris = mix(vec3(0.008, 0.008, 0.008), iris, smoothstep(0.28, 0.37, r)); // pupil
  const sclera = vec3(0.93, 0.90, 0.86)
    .mul(max(dot(N, keyDir), 0.0).mul(0.18).add(0.82));
  mat.colorNode = mix(iris, sclera, smoothstep(0.97, 1.04, r));
  const H = normalize(keyDir.add(V));
  const ndh = max(dot(N, H), 0.0);
  const wet = pow(ndh, 260.0).mul(1.7).add(pow(ndh, 36.0).mul(0.16));
  const tear = smoothstep(0.72, 0.97, p.y.negate())
    .mul(smoothstep(1.05, 0.85, r)).mul(0.45);
  mat.emissiveNode = vec3(wet).add(tear.mul(vec3(0.8, 0.85, 1.0)));
  return mat;
}

export function createCorneaMaterialTSL(THREE) {
  return new THREE.MeshPhysicalNodeMaterial({
    color: 0xffffff, transparent: true, opacity: 0.07, roughness: 0.03,
    metalness: 0, clearcoat: 1, clearcoatRoughness: 0.03,
    envMapIntensity: 1.4, depthWrite: false,
  });
}

// ------------------------------------------------------------------ hair
// Kajiya-Kay dual band + strand alpha, alpha-to-coverage. Strand direction
// comes from a per-vertex tangent attribute baked into the merged hair
// geometry (attribute 'aTangent'), so cards hug scalp flow direction.
export function createHairMaterialTSL(THREE, TSL, { strandTexture, rimStrength = 0.32 } = {}) {
  // UX pivot: widget uses rimStrength ~0.85 so hair/bun silhouette reads at
  // 96-160px; studio close-up uses 0.32.
  const { vec2, vec3, float, texture, uv, normalWorld, cameraPosition,
    positionWorld, normalize, dot, attribute, pow, max, sqrt, abs } = TSL;
  const evalSH = shNode(TSL);
  const mat = new THREE.MeshStandardNodeMaterial({
    roughness: 0.42, metalness: 0.0, side: THREE.DoubleSide,
    alphaToCoverage: true, transparent: false,
  });
  const alpha = texture(strandTexture, uv().mul(vec2(3.0, 1.0))).a;
  mat.opacityNode = alpha;
  mat.alphaTest = 0.03;
  const keyDir = normalize(vec3(...KEY_DIR));
  const N = normalize(normalWorld);
  const T = normalize(attribute('aTangent', 'vec3'));
  const V = normalize(cameraPosition.sub(positionWorld));
  const H = normalize(keyDir.add(V));
  const th = dot(T, H);
  const kk1 = pow(sqrt(max(float(0.0), float(1.0).sub(th.mul(th)))), 90.0);
  const T2 = normalize(T.add(N.mul(0.35)));
  const th2 = dot(T2, H);
  const kk2 = pow(sqrt(max(float(0.0), float(1.0).sub(th2.mul(th2)))), 26.0);
  const base = vec3(0.10, 0.062, 0.04);
  const diffuse = base.mul(evalSH(N).mul(0.55)
    .add(max(dot(N, keyDir), 0.0).mul(0.5)));
  const rim = pow(float(1.0).sub(abs(dot(N, V))), 2.5);
  mat.colorNode = diffuse;
  mat.emissiveNode = kk1.mul(vec3(1.0, 0.9, 0.8)).mul(0.32)
    .add(kk2.mul(vec3(0.55, 0.3, 0.95)).mul(0.08))
    .add(rim.mul(vec3(0.4, 0.18, 0.75)).mul(rimStrength));
  return mat;
}

// ------------------------------------------------------- fabric / neon
export function createFabricMaterialTSL(THREE, TSL) {
  const { vec3, float, positionLocal, sin } = TSL;
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.86, metalness: 0.0, sheen: 0.55, sheenRoughness: 0.6,
    side: THREE.DoubleSide,
  });
  mat.sheenColor = new THREE.Color('#8A6BC9');
  // Procedural weave shading from local position (no UV dependency).
  const weave = sin(positionLocal.x.mul(1400.0)).mul(sin(positionLocal.y.mul(1400.0)))
    .mul(0.05).add(0.95);
  mat.colorNode = vec3(0.149, 0.157, 0.196).mul(weave);
  mat.roughnessNode = float(0.86);
  return mat;
}

export function createNeonMaterialTSL(THREE, TSL) {
  const { vec3 } = TSL;
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.35, metalness: 0.0,
  });
  mat.colorNode = vec3(0.05, 0.02, 0.08);
  // HDR purple vec3(0.7,0.2,1.0) x4 — bloom-ready on both backends.
  mat.emissiveNode = vec3(...NEON_PURPLE_HDR).mul(1.0); // HDR, ACES-safe without bloom
  return mat;
}

export function createMetalMaterialTSL(THREE) {
  return new THREE.MeshPhysicalNodeMaterial({
    color: 0xc9cdd6, metallic: 0.95, roughness: 0.2, envMapIntensity: 1.2,
  });
}
