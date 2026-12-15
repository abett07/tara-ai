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
  eyeRadius: 0.0135,
  // Scalp fit vs lod0 front profile (zmax y0.08=0.103,y0.10=0.095,y0.12=0.080,
  // top y=0.145): old radii [0.088,0.104,0.098]@y0.042 put shell/cards
  // 7-11mm inside forehead. This ellipsoid clears skin by ~2-5mm.
  scalpCenter: [0, 0.048, 0.008], scalpRadii: [0.092, 0.102, 0.104],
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
export function createSkinMaterialTSL(THREE, TSL, { lutTexture, curvature = 0.45, microPore = true } = {}) { // integrated: microPore=false for small widget (skip aliasing/waste)
  const { vec2, vec3, float, texture, uv, positionLocal, normalLocal,
    normalWorld, transformNormalToView, dot, normalize, mix, smoothstep,
    floor, uniform, abs } = TSL;
  const evalSH = shNode(TSL);
  const hash = hashNode(TSL);
  const keyDir = normalize(vec3(...KEY_DIR));
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.50, metalness: 0.0, clearcoat: 0.08,
    clearcoatRoughness: 0.5, sheen: 0.35, sheenRoughness: 0.6,
  });
  mat.sheenColor = new THREE.Color('#E8A37C');
  const p = positionLocal;
  // Freckles: sparse fine spots confined to nose/cheek band (measured ICT
  // landmarks: nose y~0.0-0.02, cheeks |x|<0.055), not whole-face dirt.
  const cheekBand = smoothstep(-0.022, 0.002, p.y)
    .mul(float(1.0).sub(smoothstep(0.030, 0.055, p.y)))
    .mul(float(1.0).sub(smoothstep(0.042, 0.068, abs(p.x))));
  const spot = smoothstep(0.965, 0.998, hash(floor(p.mul(1050.0))))
    .mul(smoothstep(0.35, 0.65, normalWorld.z)).mul(cheekBand);
  let albedo = mix(vec3(0.46, 0.27, 0.175),
    vec3(0.46, 0.27, 0.175).mul(vec3(0.55, 0.42, 0.36)), spot.mul(0.55));
  // Lip tint: mouth band y~-0.036 (mouthSmile centroid), front-facing only.
  const lipMask = smoothstep(-0.047, -0.041, p.y)
    .mul(float(1.0).sub(smoothstep(-0.031, -0.025, p.y)))
    .mul(float(1.0).sub(smoothstep(0.020, 0.030, abs(p.x))))
    .mul(smoothstep(0.45, 0.75, normalWorld.z));
  albedo = mix(albedo, vec3(0.40, 0.125, 0.105), lipMask.mul(0.65));
  mat.colorNode = albedo;
  const ndotl = dot(normalize(normalWorld), keyDir);
  const lut = texture(lutTexture, vec2(ndotl.mul(0.5).add(0.5), float(curvature * 0.5))).rgb;
  const ambient = evalSH(normalize(normalWorld)).mul(0.55);
  // LUT diffuse + SH as emissive term, scaled so standard lighting on top
  // does not double-expose; red bleed at terminator comes from lut itself.
  mat.emissiveNode = albedo.mul(lut.mul(vec3(1.0, 0.89, 0.76)).mul(0.30).add(ambient.mul(0.35)));
  const micro = vec3(hash(floor(p.mul(900.0))),
    hash(floor(p.mul(900.0)).add(7.0)), hash(floor(p.mul(900.0)).add(13.0))).sub(0.5);
  if (microPore) mat.normalNode = transformNormalToView(normalize(normalLocal.add(micro.mul(0.07))));
  mat.roughnessNode = float(0.50);
  return mat;
}

// ------------------------------------------------------------------ eyes
// Dual-layer: iris sphere (parallax pattern in TSL) + cornea shell
// (MeshPhysicalNodeMaterial clearcoat). Tearline band in iris emissive.
export function createIrisMaterialTSL(THREE, TSL, { radius = ICT_ANCHORS.eyeRadius } = {}) {
  const { vec2, vec3, float, positionLocal, normalWorld, cameraPosition,
    positionWorld, normalize, dot, mix, smoothstep, sin, atan, length, pow, max, abs } = TSL;
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.12, metalness: 0.0, clearcoat: 1.0, clearcoatRoughness: 0.05,
  });
  const keyDir = normalize(vec3(...KEY_DIR));
  const N = normalize(normalWorld);
  const V = normalize(cameraPosition.sub(positionWorld));
  // Merged eye geometry: positionLocal is bust-space, so recenter on the
  // measured eye anchors before patterning (else r>>1 => all-white sclera).
  const p0 = vec2(abs(positionLocal.x).sub(ICT_ANCHORS.eyeLeft[0]),
    positionLocal.y - ICT_ANCHORS.eyeLeft[1]).div(float(radius));
  const p = p0.sub(V.xy.mul(0.12).mul(float(1.0).sub(dot(p0, p0).mul(0.5)))); // parallax < iris radius
  const r = length(p);
  const ang = atan(p.y, p.x);
  const fibres = sin(ang.mul(46.0).add(sin(r.mul(24.0)).mul(2.2))).mul(0.5).add(0.5);
  // r in eyeball radii: pupil ~0.15, iris edge ~0.44, sclera beyond.
  let iris = mix(vec3(0.42, 0.20, 0.05), vec3(0.85, 0.50, 0.16), smoothstep(0.14, 0.42, r));
  iris = iris.mul(fibres.mul(0.5).add(0.78));
  iris = mix(iris, vec3(0.10, 0.06, 0.03), smoothstep(0.38, 0.46, r)); // limbal
  iris = mix(vec3(0.01, 0.01, 0.01), iris, smoothstep(0.10, 0.16, r)); // pupil
  const sclera = vec3(0.88, 0.85, 0.80)
    .mul(max(dot(N, keyDir), 0.0).mul(0.18).add(0.82));
  mat.colorNode = mix(iris, sclera, smoothstep(0.46, 0.54, r));
  const H = normalize(keyDir.add(V));
  const ndh = max(dot(N, H), 0.0);
  const wet = pow(ndh, 260.0).mul(1.1).add(pow(ndh, 36.0).mul(0.16));
  const tear = smoothstep(0.34, 0.50, p.y.negate())
    .mul(smoothstep(0.62, 0.46, r)).mul(0.45);
  // Small iris emissive so amber reads at widget size / in shadow.
  mat.emissiveNode = vec3(wet).add(tear.mul(vec3(0.8, 0.85, 1.0)))
    .add(iris.mul(0.20));
  return mat;
}

export function createCorneaMaterialTSL(THREE) {
  return new THREE.MeshPhysicalNodeMaterial({
    color: 0xffffff, transparent: true, opacity: 0.06, roughness: 0.03,
    metalness: 0, clearcoat: 1, clearcoatRoughness: 0.03,
    envMapIntensity: 1.4, depthWrite: false,
  });
}

// ------------------------------------------------------------------ hair
// Kajiya-Kay dual band + strand alpha, alpha-to-coverage. Strand direction
// comes from a per-vertex tangent attribute baked into the merged hair
// geometry (attribute 'aTangent'), so cards hug scalp flow direction.
export function createHairMaterialTSL(THREE, TSL, { strandTexture } = {}) {
  const { vec3, float, texture, uv, normalWorld, cameraPosition,
    positionWorld, normalize, dot, attribute, pow, max, sqrt, abs } = TSL;
  const evalSH = shNode(TSL);
  const mat = new THREE.MeshStandardNodeMaterial({
    roughness: 0.5, metalness: 0.0, side: THREE.DoubleSide,
    alphaToCoverage: false, transparent: false,
  });
  const alpha = texture(strandTexture, uv()).a;
  mat.opacityNode = alpha;
  mat.alphaTest = 0.18; // cutout; 0.25 ate card coverage (patchy)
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
  const base = vec3(0.032, 0.020, 0.012); // dark brown (linear), readable vs black bg
  const diffuse = base; // albedo only; renderer lights apply (no double-light)
  const rim = pow(float(1.0).sub(abs(dot(N, V))), 2.5);
  mat.colorNode = diffuse;
  mat.emissiveNode = kk1.mul(vec3(1.0, 0.9, 0.8)).mul(0.10)
    .add(kk2.mul(vec3(0.55, 0.3, 0.95)).mul(0.05))
    .add(rim.mul(vec3(0.4, 0.18, 0.75)).mul(0.04));
  return mat;
}

// ------------------------------------------------------- fabric / neon
export function createFabricMaterialTSL(THREE, TSL) {
  const { vec3, float, positionLocal, sin } = TSL;
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.86, metalness: 0.0, sheen: 0.35, sheenRoughness: 0.6,
    side: THREE.DoubleSide,
  });
  mat.sheenColor = new THREE.Color('#8A6BC9');
  // Procedural weave shading from local position (no UV dependency).
  const weave = sin(positionLocal.x.mul(1400.0)).mul(sin(positionLocal.y.mul(1400.0)))
    .mul(0.05).add(0.95);
  mat.colorNode = vec3(0.030, 0.033, 0.048).mul(weave); // black techwear (linear)
  mat.roughnessNode = float(0.86);
  return mat;
}

export function createNeonMaterialTSL(THREE, TSL) {
  const { vec3 } = TSL;
  const mat = new THREE.MeshPhysicalNodeMaterial({
    roughness: 0.35, metalness: 0.0,
  });
  mat.colorNode = vec3(0.05, 0.02, 0.08);
  // HDR purple, saturated: x1.7 keeps hue under ACES (x4 blew to white-pink).
  mat.emissiveNode = vec3(0.48, 0.06, 1.0).mul(1.1);
  return mat;
}

export function createMetalMaterialTSL(THREE) {
  return new THREE.MeshPhysicalNodeMaterial({
    color: 0xc9cdd6, metallic: 0.95, roughness: 0.2, envMapIntensity: 1.2,
  });
}
