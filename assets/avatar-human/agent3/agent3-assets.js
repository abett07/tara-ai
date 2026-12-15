// Agent 3 asset/material pass (T.A.R.A. avatar, contract 2026-12-14).
// Bust V1 assets, topology-agnostic: attach to ICT-FaceKit bust buffers
// (Agent 2, contract schema 48B stride) at anchor points. This module
// embeds NO basis-model data and generates NO face topology.
//   - Eyes: dual-layer (parallax iris shader + wet cornea shell + tearline)
//   - Hair: messy top-bun hair CARDS, strand alpha texture, alpha-to-
//     coverage, Kajiya-Kay anisotropic highlight (never a clay blob)
//   - Outfit: dark techwear hoodie collar + HDR purple emissive piping,
//     neon hoop earrings, metal buckle/zipper material
//   - Skin: pre-integrated LUT (skin-lut.mjs) 1 fetch + SH ambient +
//     freckle/pore micro-normal (Tier 0/1; Tier 2 SSSS spec in
//     avatar-materials.js MATERIAL_TIERS)
// THREE is dependency-injected like avatar-materials.js.
import {
  CHARACTER_MATERIAL_SPEC, STUDIO_SH_L2, SH_GLSL, NEON_PURPLE_HDR,
} from './avatar-materials.js';

export const ASSET_ANCHORS = Object.freeze({
  // Metres, head-centred, +Y up, +Z facing camera. ICT bust normalized to
  // metres (contract fix 5); integrator refines from ICT landmark verts.
  eyeLeft: [-0.032, 0.012, 0.082], eyeRight: [0.032, 0.012, 0.082],
  eyeRadius: 0.0145,
  hairDomeCenter: [0, 0.055, -0.012], hairDomeRadius: 0.098,
  bunCenter: [0, 0.155, -0.045], bunRadius: 0.042,
  earLeft: [-0.082, -0.005, 0.0], earRight: [0.082, -0.005, 0.0],
  collarCenter: [0, -0.155, 0.01], collarRadius: 0.115,
});

const KEY_DIR = [0.45, 0.75, 0.65];
function keyDirVec(THREE) { return new THREE.Vector3(...KEY_DIR).normalize(); }
function shUniform(THREE) { return { value: STUDIO_SH_L2.map(c => new THREE.Vector3(...c)) }; }

const VERT = `varying vec3 vN; varying vec3 vW; varying vec3 vL; varying vec2 vUv;
  void main(){ vN = normalize(mat3(modelMatrix) * normal); vL = position; vUv = uv;
    vec4 w = modelMatrix * vec4(position,1.0); vW = w.xyz;
    gl_Position = projectionMatrix * viewMatrix * w; }`;

// ------------------------------------------------------------------ skin
export function createSkinMaterial(THREE, { lutTexture, camera, curvature = 0.45, skinColor = '#C98F66' } = {}) {
  return new THREE.ShaderMaterial({
    uniforms: {
      uLut: { value: lutTexture }, uSH: shUniform(THREE),
      uKeyDir: { value: keyDirVec(THREE) },
      uKeyColor: { value: new THREE.Color('#FFE3C2').multiplyScalar(1.15) },
      uSkin: { value: new THREE.Color(skinColor) },
      uCurvature: { value: curvature }, uCamPos: { value: camera.position },
    },
    vertexShader: VERT,
    fragmentShader: `precision highp float;
      varying vec3 vN; varying vec3 vW; varying vec3 vL; varying vec2 vUv;
      uniform sampler2D uLut; uniform vec3 uSH[9]; uniform vec3 uKeyDir; uniform vec3 uKeyColor;
      uniform vec3 uSkin; uniform float uCurvature; uniform vec3 uCamPos;
      ${SH_GLSL}
      float hash(vec3 p){ return fract(sin(dot(p, vec3(127.1,311.7,74.7))) * 43758.5453); }
      void main(){
        vec3 N = normalize(vN);
        vec3 micro = vec3(hash(floor(vL*900.0)), hash(floor(vL*900.0)+7.0), hash(floor(vL*900.0)+13.0)) - 0.5;
        vec3 Nm = normalize(N + micro * 0.07); // pore micro-normal
        float ndotl = dot(N, uKeyDir);
        vec3 lut = texture2D(uLut, vec2(ndotl*0.5+0.5, uCurvature*0.5)).rgb; // ONE fetch
        vec3 ambient = evalSHL2(N, uSH) * 0.55;
        float spot = smoothstep(0.93, 0.995, hash(floor(vL*760.0))) * smoothstep(0.15,0.55,N.z);
        vec3 albedo = mix(uSkin, uSkin*vec3(0.52,0.36,0.28), spot*0.85); // freckles
        vec3 diffuse = albedo * (lut * uKeyColor + ambient);
        vec3 V = normalize(uCamPos - vW);
        vec3 H = normalize(uKeyDir + V);
        float spec = pow(max(dot(Nm,H),0.0), 90.0)*0.35 + pow(max(dot(Nm,H),0.0), 18.0)*0.12;
        float rim = pow(1.0 - max(dot(N,V),0.0), 3.0) * 0.25;
        gl_FragColor = vec4(diffuse + spec*uKeyColor + rim*vec3(0.45,0.25,0.8), 1.0);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
}

// ------------------------------------------------------------------ eyes
// Dual-layer: iris disc/sphere with parallax pattern + transparent cornea
// shell (wet specular) + tearline band in the iris shader.
export function createIrisMaterial(THREE, { camera } = {}) {
  return new THREE.ShaderMaterial({
    uniforms: { uCamPos: { value: camera.position }, uKeyDir: { value: keyDirVec(THREE) }, uRadius: { value: ASSET_ANCHORS.eyeRadius } },
    vertexShader: VERT,
    fragmentShader: `precision highp float;
      varying vec3 vN; varying vec3 vW; varying vec3 vL; varying vec2 vUv;
      uniform vec3 uCamPos; uniform vec3 uKeyDir; uniform float uRadius;
      void main(){
        vec3 N = normalize(vN);
        vec3 V = normalize(uCamPos - vW);
        vec2 p = vL.xy / uRadius;
        p -= V.xy * 0.30 * (1.0 - dot(p,p)*0.5); // parallax iris depth 0.30
        float r = length(p);
        float ang = atan(p.y, p.x);
        float fibres = 0.5 + 0.5*sin(ang*46.0 + sin(r*24.0)*2.2);
        vec3 iris = mix(vec3(0.15,0.06,0.02), vec3(0.66,0.36,0.10), smoothstep(0.12,0.78,r));
        iris *= 0.72 + 0.5*fibres;
        iris = mix(iris, vec3(0.04,0.03,0.02), smoothstep(0.80,0.97,r)); // limbal ring
        iris = mix(vec3(0.008), iris, smoothstep(0.28,0.37,r));          // pupil
        vec3 sclera = vec3(0.93,0.90,0.86) * (0.82 + 0.18*max(dot(N,uKeyDir),0.0));
        vec3 col = mix(iris, sclera, smoothstep(0.97,1.04,r));
        vec3 H = normalize(uKeyDir + V);
        float wet = pow(max(dot(N,H),0.0), 260.0)*1.7 + pow(max(dot(N,H),0.0), 36.0)*0.16;
        float tear = smoothstep(0.72,0.97,-p.y) * smoothstep(1.05,0.85,r) * 0.45; // tearline
        gl_FragColor = vec4(col + wet + tear*vec3(0.8,0.85,1.0), 1.0);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
}

export function createEyeAssembly(THREE, { camera, radius = ASSET_ANCHORS.eyeRadius } = {}) {
  const group = new THREE.Group();
  group.name = 'eye-assembly';
  const ball = new THREE.Mesh(
    new THREE.SphereGeometry(radius, 48, 32), createIrisMaterial(THREE, { camera }));
  ball.name = 'iris-parallax';
  // Cornea shell: slightly larger, front cap only, clearcoat wet layer.
  const cornea = new THREE.Mesh(
    new THREE.SphereGeometry(radius * 1.035, 48, 32, 0, Math.PI * 2, 0, Math.PI * 0.52),
    new THREE.MeshPhysicalMaterial({
      color: 0xffffff, transparent: true, opacity: 0.14, roughness: 0.03,
      metalness: 0, clearcoat: 1, clearcoatRoughness: 0.03,
      envMapIntensity: 1.4, depthWrite: false,
    }));
  cornea.rotation.x = Math.PI / 2; // cap faces +Z
  cornea.name = 'cornea-wet-shell';
  group.add(ball, cornea);
  return group;
}

// ------------------------------------------------------------------ hair
// Strand alpha texture drawn procedurally (no external asset, no paid gen).
export function createStrandAlphaTexture(THREE, size = 256) {
  const data = new Uint8Array(size * size * 4);
  let seed = 1234567;
  const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
  const strands = [];
  for (let i = 0; i < 460; i += 1) {
    strands.push({ x: rand() * size, w: 0.6 + rand() * 1.8, drift: (rand() - 0.5) * 26, len: 0.55 + rand() * 0.45 });
  }
  for (let y = 0; y < size; y += 1) {
    const v = y / size; // 0 root -> 1 tip
    for (let x = 0; x < size; x += 1) {
      let a = 0;
      for (const s of strands) {
        if (v > s.len) continue;
        const sx = s.x + s.drift * v * v;
        const d = Math.abs(x - sx);
        a = Math.max(a, Math.exp(-(d * d) / (2 * s.w * s.w)) * (1 - v * 0.55));
      }
      const i = (y * size + x) * 4;
      data[i] = 255; data[i + 1] = 255; data[i + 2] = 255;
      data[i + 3] = Math.round(255 * Math.min(1, a * 2.4));
    }
  }
  const tex = new THREE.DataTexture(data, size, size);
  tex.wrapS = tex.wrapT = THREE.RepeatWrapping;
  tex.needsUpdate = true;
  return tex;
}

export function createHairMaterial(THREE, { camera, strandTexture } = {}) {
  return new THREE.ShaderMaterial({
    uniforms: {
      uSH: shUniform(THREE), uKeyDir: { value: keyDirVec(THREE) },
      uCamPos: { value: camera.position },
      uBase: { value: new THREE.Color('#2A1B12') },
      uStrands: { value: strandTexture },
    },
    side: THREE.DoubleSide, alphaToCoverage: true, transparent: false,
    vertexShader: VERT,
    fragmentShader: `precision highp float;
      varying vec3 vN; varying vec3 vW; varying vec3 vL; varying vec2 vUv;
      uniform vec3 uSH[9]; uniform vec3 uKeyDir; uniform vec3 uCamPos; uniform vec3 uBase;
      uniform sampler2D uStrands;
      ${SH_GLSL}
      void main(){
        float alpha = texture2D(uStrands, vUv).a;
        if (alpha < 0.08) discard;
        vec3 N = normalize(vN);
        if (!gl_FrontFacing) N = -N;
        vec3 down = vec3(0.0,-1.0,0.0);
        vec3 T = normalize(down - N * dot(N, down) + vec3(0.001)); // strand direction
        vec3 V = normalize(uCamPos - vW);
        vec3 H = normalize(uKeyDir + V);
        float th = dot(T, H);
        float kk1 = pow(sqrt(max(0.0, 1.0 - th*th)), 90.0);   // Kajiya-Kay primary
        vec3 T2 = normalize(T + N * 0.35);
        float th2 = dot(T2, H);
        float kk2 = pow(sqrt(max(0.0, 1.0 - th2*th2)), 26.0); // secondary, purple
        vec3 col = uBase * (evalSHL2(N, uSH)*0.55 + max(dot(N,uKeyDir),0.0)*0.5)
          + kk1 * vec3(1.0,0.9,0.8) * 0.32 + kk2 * vec3(0.55,0.3,0.95) * 0.28;
        float rim = pow(1.0 - abs(dot(N,V)), 2.5);
        col += rim * vec3(0.4,0.18,0.75) * 0.32;
        gl_FragColor = vec4(col, alpha); // alpha-to-coverage
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
}

// Messy top-bun hair cards: layered curved card strips over a dome + bun
// card cluster + loose face-framing strands. Cards are bent plane strips
// (authored asset geometry), NOT a solid blob and NOT face topology.
export function createHairCards(THREE, { camera, cardCount = 140 } = {}) {
  const strandTexture = createStrandAlphaTexture(THREE);
  const material = createHairMaterial(THREE, { camera, strandTexture });
  const group = new THREE.Group();
  group.name = 'hair-cards-topbun';
  let seed = 987654;
  const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
  const { hairDomeCenter, hairDomeRadius, bunCenter, bunRadius } = ASSET_ANCHORS;

  function card(center, radius, theta, phi, len, width, droop) {
    const geo = new THREE.PlaneGeometry(width, len, 1, 6);
    const pos = geo.attributes.position;
    const dir = new THREE.Vector3(
      Math.sin(phi) * Math.sin(theta), Math.cos(phi), Math.sin(phi) * Math.cos(theta));
    const origin = new THREE.Vector3(...center).addScaledVector(dir, radius);
    const down = new THREE.Vector3(0, -1, 0);
    const tangent = down.clone().addScaledVector(dir, -down.dot(dir)).normalize();
    const side = new THREE.Vector3().crossVectors(dir, tangent).normalize();
    for (let i = 0; i < pos.count; i += 1) {
      const x = pos.getX(i); const y = pos.getY(i);
      const t = (y / len) + 0.5; // 0 root, 1 tip
      const p = origin.clone()
        .addScaledVector(side, x)
        .addScaledVector(tangent, t * len * 0.82)
        .addScaledVector(dir, Math.sin(t * Math.PI) * 0.012 - t * t * droop);
      pos.setXYZ(i, p.x, p.y, p.z);
    }
    geo.computeVertexNormals();
    const mesh = new THREE.Mesh(geo, material);
    mesh.name = 'hair-card';
    return mesh;
  }

  for (let i = 0; i < cardCount; i += 1) {
    const theta = rand() * Math.PI * 2;
    const phi = 0.18 + rand() * 0.82; // crown to sides, face opening at front-low
    if (Math.cos(theta) > 0.25 && phi > 0.72) continue; // keep face clear
    group.add(card(hairDomeCenter, hairDomeRadius, theta, phi,
      0.065 + rand() * 0.06, 0.010 + rand() * 0.010, 0.02 + rand() * 0.03));
  }
  for (let i = 0; i < 42; i += 1) { // bun cluster
    const theta = rand() * Math.PI * 2;
    const phi = rand() * 1.5;
    group.add(card(bunCenter, bunRadius, theta, phi,
      0.05 + rand() * 0.05, 0.016 + rand() * 0.012, 0.008 + rand() * 0.02));
  }
  for (const sx of [-1, 1]) { // loose face-framing strands
    for (let i = 0; i < 7; i += 1) {
      group.add(card([sx * 0.072, 0.075, 0.055], 0.02, sx * 0.4, 1.15,
        0.13 + rand() * 0.06, 0.010 + rand() * 0.008, 0.01));
    }
  }
  group.userData.dispose = () => { strandTexture.dispose(); material.dispose(); };
  return group;
}

// ---------------------------------------------------------------- outfit
export function createNeonMaterial(THREE) {
  const spec = { ...CHARACTER_MATERIAL_SPEC.emissiveNeon };
  spec.emissive = new THREE.Color(...NEON_PURPLE_HDR); // vec3(0.7,0.2,1.0) x4
  return new THREE.MeshPhysicalMaterial(spec);
}
export function createFabricMaterial(THREE) {
  return new THREE.MeshPhysicalMaterial({ ...CHARACTER_MATERIAL_SPEC.fabric });
}
export function createMetalMaterial(THREE) {
  return new THREE.MeshPhysicalMaterial({ ...CHARACTER_MATERIAL_SPEC.metal });
}

// Hoodie collar (lathe) + HDR purple piping (tube along collar rim + zipper
// line) + hoop earrings. Bust V1 outfit scope.
export function createHoodieCollar(THREE) {
  const group = new THREE.Group();
  group.name = 'hoodie-collar';
  const fabric = createFabricMaterial(THREE);
  const neon = createNeonMaterial(THREE);
  const pts = [];
  for (let i = 0; i <= 10; i += 1) {
    const t = i / 10;
    pts.push(new THREE.Vector2(0.085 + Math.sin((1-t) * Math.PI * 0.62) * 0.075, -(1-t) * 0.16));
  }
  fabric.side = THREE.DoubleSide;
  const collar = new THREE.Mesh(new THREE.LatheGeometry(pts, 64), fabric);
  collar.name = 'collar-fabric';
  group.add(collar);
  const rimCurve = new THREE.CatmullRomCurve3(
    Array.from({ length: 48 }, (_, i) => {
      const a = (i / 48) * Math.PI * 2;
      return new THREE.Vector3(Math.cos(a) * 0.088, 0.004 + Math.sin(a) * 0.006, Math.sin(a) * 0.088);
    }), true);
  const piping = new THREE.Mesh(new THREE.TubeGeometry(rimCurve, 96, 0.0028, 8, true), neon);
  piping.name = 'neon-piping-rim';
  group.add(piping);
  const zipCurve = new THREE.CatmullRomCurve3([
    new THREE.Vector3(0, 0.0, 0.089), new THREE.Vector3(0, -0.07, 0.128),
    new THREE.Vector3(0, -0.15, 0.152),
  ]);
  const zipPiping = new THREE.Mesh(new THREE.TubeGeometry(zipCurve, 32, 0.0025, 8), neon);
  zipPiping.name = 'neon-piping-zipper';
  group.add(zipPiping);
  const zipper = new THREE.Mesh(new THREE.BoxGeometry(0.012, 0.03, 0.006), createMetalMaterial(THREE));
  zipper.position.set(0, -0.055, 0.13);
  zipper.name = 'zipper-metal';
  group.add(zipper);
  group.position.set(...ASSET_ANCHORS.collarCenter);
  return group;
}

export function createHoopEarring(THREE) {
  const hoop = new THREE.Mesh(
    new THREE.TorusGeometry(0.016, 0.0018, 12, 48), createNeonMaterial(THREE));
  hoop.name = 'neon-hoop-earring';
  hoop.rotation.y = Math.PI / 2;
  return hoop;
}
