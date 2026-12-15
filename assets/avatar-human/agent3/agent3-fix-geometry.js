// Agent 3 FIX PASS geometry (Abett audit 2026-12-14 17:48):
//  FIX 2: ~190 hair cards merged into ONE BufferGeometry (1 draw call).
//  FIX 3: lathe lampshade collar + stiff fringe replaced — draped hoodie
//         garment sculpted over ICT neck/shoulder rings (measured slices:
//         neck y=-0.09 x=+-0.057, shoulders y=-0.15 x=+-0.124, bust bottom
//         y=-0.193) with hood drape behind neck, front zipper V, wrinkle
//         folds; layered curved hair cards hugging scalp ellipsoid + bun,
//         swept side-part fringe (no vertical slats).
// No face topology generated here; garment/hair are authored asset geometry
// fitted to Agent 2 ICT anchors (ICT_ANCHORS in agent3-tsl.js).
import { ICT_ANCHORS } from './agent3-tsl.js';

function rng(seed) {
  let s = seed;
  return () => { s = (s * 1103515245 + 12345) & 0x7fffffff; return s / 0x7fffffff; };
}

// Merge indexed geometries (position/normal/uv + optional aTangent) into
// one BufferGeometry. Applies optional matrix per part.
export function mergeGeometries(THREE, parts) {
  let vCount = 0, iCount = 0;
  const hasTangent = parts.some(p => p.geometry.attributes.aTangent);
  for (const p of parts) {
    vCount += p.geometry.attributes.position.count;
    iCount += p.geometry.index ? p.geometry.index.count : p.geometry.attributes.position.count;
  }
  const pos = new Float32Array(vCount * 3);
  const nor = new Float32Array(vCount * 3);
  const uv = new Float32Array(vCount * 2);
  const tan = hasTangent ? new Float32Array(vCount * 3) : null;
  const idx = new Uint32Array(iCount);
  const v = new THREE.Vector3(), n = new THREE.Vector3(), t = new THREE.Vector3();
  const nm = new THREE.Matrix3();
  let vo = 0, io = 0;
  for (const p of parts) {
    const g = p.geometry;
    const m = p.matrix || new THREE.Matrix4();
    nm.getNormalMatrix(m);
    for (let i = 0; i < g.attributes.position.count; i += 1) {
      v.fromBufferAttribute(g.attributes.position, i).applyMatrix4(m);
      n.fromBufferAttribute(g.attributes.normal, i).applyMatrix3(nm).normalize();
      pos.set([v.x, v.y, v.z], (vo + i) * 3);
      nor.set([n.x, n.y, n.z], (vo + i) * 3);
      if (g.attributes.uv) uv.set([g.attributes.uv.getX(i), g.attributes.uv.getY(i)], (vo + i) * 2);
      if (tan) {
        if (g.attributes.aTangent) {
          t.fromBufferAttribute(g.attributes.aTangent, i).transformDirection(m);
        } else t.set(0, -1, 0);
        tan.set([t.x, t.y, t.z], (vo + i) * 3);
      }
    }
    if (g.index) {
      for (let i = 0; i < g.index.count; i += 1) idx[io + i] = g.index.getX(i) + vo;
      io += g.index.count;
    } else {
      for (let i = 0; i < g.attributes.position.count; i += 1) idx[io + i] = vo + i;
      io += g.attributes.position.count;
    }
    vo += g.attributes.position.count;
  }
  const out = new THREE.BufferGeometry();
  out.setAttribute('position', new THREE.BufferAttribute(pos, 3));
  out.setAttribute('normal', new THREE.BufferAttribute(nor, 3));
  out.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
  if (tan) out.setAttribute('aTangent', new THREE.BufferAttribute(tan, 3));
  out.setIndex(new THREE.BufferAttribute(idx, 1));
  return out;
}

// ------------------------------------------------------------- hair cards
// One curved card: root on scalp ellipsoid, flowing along `flow` direction
// hugging the ellipsoid (projected back to surface + lift), tip droop.
// aTangent = flow direction per vertex for Kajiya-Kay.
function hairCard(THREE, center, radii, rootDir, flow, len, width, lift, curl) {
  const seg = 7;
  const positions = [], normals = [], uvs = [], tangents = [], indices = [];
  const root = new THREE.Vector3(
    center[0] + rootDir.x * radii[0],
    center[1] + rootDir.y * radii[1],
    center[2] + rootDir.z * radii[2]);
  const side = new THREE.Vector3().crossVectors(rootDir, flow).normalize();
  if (side.lengthSq() < 0.01) side.set(1, 0, 0);
  let p = root.clone();
  let dir = flow.clone().normalize();
  const step = len / seg;
  for (let i = 0; i <= seg; i += 1) {
    const t = i / seg;
    // hug scalp: pull toward ellipsoid surface, lift decays root->tip
    const rel = p.clone().sub(new THREE.Vector3(...center));
    const surf = new THREE.Vector3(
      center[0] + rel.x / Math.max(0.2, Math.abs(rel.x) / radii[0] || 1) * Math.sign(rel.x || 1) * 0 + rel.x,
      p.y, p.z);
    const liftNow = lift * (1 - t * 0.7) + Math.sin(t * Math.PI) * 0.004;
    const out = rel.clone().normalize();
    const centerP = p.clone().addScaledVector(out, liftNow);
    const w = width * (1 - t * 0.45) * 0.5;
    const l = centerP.clone().addScaledVector(side, -w);
    const r = centerP.clone().addScaledVector(side, w);
    positions.push(l.x, l.y, l.z, r.x, r.y, r.z);
    normals.push(out.x, out.y, out.z, out.x, out.y, out.z);
    tangents.push(dir.x, dir.y, dir.z, dir.x, dir.y, dir.z);
    uvs.push(0, t, 1, t);
    if (i < seg) {
      const a = i * 2;
      indices.push(a, a + 1, a + 2, a + 1, a + 3, a + 2);
      // advance: flow bends down (gravity) + curl sideways, stays near scalp
      dir = dir.clone()
        .add(new THREE.Vector3(curl * 0.35, -0.55, 0).multiplyScalar(step * 2.2))
        .normalize();
      p = p.clone().addScaledVector(dir, step);
      // project back toward ellipsoid shell so cards hug, not float
      const q = new THREE.Vector3(
        (p.x - center[0]) / radii[0], (p.y - center[1]) / radii[1], (p.z - center[2]) / radii[2]);
      const ql = q.length();
      if (ql > 1.02) {
        p = new THREE.Vector3(center[0] + q.x / ql * radii[0] * 1.01,
          center[1] + q.y / ql * radii[1] * 1.01,
          center[2] + q.z / ql * radii[2] * 1.01);
      }
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  g.setAttribute('normal', new THREE.Float32BufferAttribute(normals, 3));
  g.setAttribute('uv', new THREE.Float32BufferAttribute(uvs, 2));
  g.setAttribute('aTangent', new THREE.Float32BufferAttribute(tangents, 3));
  g.setIndex(indices);
  return g;
}

export function createMergedHairGeometry(THREE, { cardTarget = 300 } = {}) {
  const rand = rng(20261214);
  const { scalpCenter, scalpRadii, bunCenter, bunRadius } = ICT_ANCHORS;
  const parts = [];
  const bunDir = new THREE.Vector3(0, 0.75, -0.66).normalize();
  // Scalp layers: roots over crown/sides/back, flow swept back toward bun
  // (messy top-bun pull), face opening preserved at front-low.
  let placed = 0, guard = 0;
  while (placed < cardTarget && guard < cardTarget * 4) {
    guard += 1;
    const theta = rand() * Math.PI * 2;          // around Y, 0 = +Z front
    const phi = 0.12 + Math.pow(rand(), 0.8) * 1.25; // from crown
    const dir = new THREE.Vector3(
      Math.sin(phi) * Math.sin(theta), Math.cos(phi), Math.sin(phi) * Math.cos(theta));
    if (dir.z > 0.45 && dir.y < 0.45) continue;  // face opening
    if (dir.y < -0.25) continue;
    // flow: toward bun + downward drape on sides/back
    const flow = bunDir.clone().multiplyScalar(0.85)
      .add(new THREE.Vector3(dir.x * 0.35, -0.55, dir.z * 0.2)).normalize();
    const len = 0.055 + rand() * 0.075;
    parts.push({ geometry: hairCard(THREE, scalpCenter, scalpRadii, dir, flow,
      len, 0.022 + rand() * 0.018, 0.0025 + rand() * 0.0035, (rand() - 0.5) * 0.6) });
    placed += 1;
  }
  // Swept side-part fringe: curved cards sweeping diagonally across the
  // hairline (left part), hugging forehead — replaces stiff vertical slats.
  for (let i = 0; i < 40; i += 1) {
    const t = i / 39;
    const theta = -0.95 + t * 1.55;              // across front hairline
    const phi = 0.78 + Math.sin(t * Math.PI) * 0.10;
    const dir = new THREE.Vector3(
      Math.sin(phi) * Math.sin(theta), Math.cos(phi), Math.sin(phi) * Math.cos(theta));
    const flow = new THREE.Vector3(0.85, -0.18, 0.28).normalize(); // sweep right
    parts.push({ geometry: hairCard(THREE, scalpCenter, scalpRadii, dir, flow,
      0.045 + rand() * 0.03, 0.019 + rand() * 0.011, 0.004, 0.25) });
  }
  // Crown sweep: front-top quadrant swept back to bun (face-opening rule
  // above starves this quadrant; reference is pulled-back, not bald).
  for (let i = 0; i < 64; i += 1) {
    const theta = -0.85 + rand() * 1.7;
    const phi = 0.28 + rand() * 0.62;
    const dir = new THREE.Vector3(
      Math.sin(phi) * Math.sin(theta), Math.cos(phi), Math.sin(phi) * Math.cos(theta));
    const flow = new THREE.Vector3(dir.x * 0.25, 0.55, -0.85).normalize();
    parts.push({ geometry: hairCard(THREE, scalpCenter, scalpRadii, dir, flow,
      0.07 + rand() * 0.05, 0.020 + rand() * 0.014, 0.004, (rand() - 0.5) * 0.4) });
  }
  // Bun cluster: cards wrapping the bun sphere.
  for (let i = 0; i < 48; i += 1) {
    const theta = rand() * Math.PI * 2;
    const phi = rand() * Math.PI * 0.95;
    const dir = new THREE.Vector3(
      Math.sin(phi) * Math.sin(theta), Math.cos(phi), Math.sin(phi) * Math.cos(theta));
    const flow = new THREE.Vector3(-dir.z, -0.25, dir.x).normalize();
    parts.push({ geometry: hairCard(THREE, bunCenter,
      [bunRadius, bunRadius * 0.92, bunRadius], dir, flow,
      0.04 + rand() * 0.045, 0.024 + rand() * 0.016, 0.002, (rand() - 0.5) * 0.8) });
  }
  // Loose face-framing strands.
  for (const sx of [-1, 1]) {
    for (let i = 0; i < 8; i += 1) {
      const dir = new THREE.Vector3(sx * 0.82, 0.42 - i * 0.05, 0.42).normalize();
      const flow = new THREE.Vector3(sx * 0.12, -1, 0.10).normalize();
      parts.push({ geometry: hairCard(THREE, scalpCenter, scalpRadii, dir, flow,
        0.11 + rand() * 0.06, 0.010 + rand() * 0.006, 0.002, sx * 0.15) });
    }
  }
  const merged = mergeGeometries(THREE, parts);
  merged.userData = { cardCount: parts.length };
  return merged;
}

// ------------------------------------------------- draped hoodie garment
// Sculpted garment surface over ICT neck/shoulder rings: profile rings from
// collar (neck) flaring over shoulders to bust bottom, elliptical sections
// matching measured ICT slices + garment ease, wrinkle folds, front zipper
// V notch, hood drape lump behind neck. NOT a lathe lampshade.
export function createDrapedHoodieGeometry(THREE) {
  // [y, rx, rz, cz] rings top->bottom, ease over ICT slices.
  const rings = [
    [-0.072, 0.064, 0.066, 0.002],  // collar top at neck
    [-0.088, 0.070, 0.072, 0.000],  // neck ring (ICT +-0.057)
    [-0.105, 0.082, 0.078, -0.004],
    [-0.125, 0.104, 0.086, -0.008], // shoulder slope
    [-0.150, 0.126, 0.090, -0.012], // shoulders (ICT +-0.124)
    [-0.172, 0.134, 0.090, -0.010],
    [-0.196, 0.120, 0.082, -0.006], // hem below bust bottom
  ];
  const radial = 72;
  const positions = [], uvs = [], indices = [];
  for (let ri = 0; ri < rings.length; ri += 1) {
    const [y, rx, rz, cz] = rings[ri];
    const t = ri / (rings.length - 1);
    for (let i = 0; i <= radial; i += 1) {
      const a = (i / radial) * Math.PI * 2; // 0 = +Z front
      const sa = Math.sin(a), ca = Math.cos(a);
      // wrinkle folds: stronger at sides/hem, none at zipper line
      const fold = Math.sin(a * 9 + t * 3.0) * 0.0035 * t
        + Math.sin(a * 17 - t * 5.0) * 0.0016 * t;
      // hood drape: extra bulk behind neck (ca<0) near top rings
      const hood = Math.max(0, -ca) ** 3 * (1 - t) ** 2 * 0.030;
      // front V: collar dips at front centre
      const vDip = Math.max(0, ca) ** 6 * (1 - t) * -0.018;
      const rScale = 1 + fold * 8;
      positions.push(
        sa * rx * rScale,
        y + vDip + Math.sin(a * 7) * 0.0012 * t,
        cz + ca * rz * rScale - hood);
      uvs.push(i / radial * 4, t * 2);
    }
  }
  for (let ri = 0; ri < rings.length - 1; ri += 1) {
    for (let i = 0; i < radial; i += 1) {
      const a = ri * (radial + 1) + i, b = a + radial + 1;
      indices.push(a, b, a + 1, a + 1, b, b + 1);
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  g.setAttribute('uv', new THREE.Float32BufferAttribute(uvs, 2));
  g.setIndex(indices);
  g.computeVertexNormals();
  return g;
}

// Piping: collar rim + two zipper lines + shoulder seams, merged 1 geometry.
export function createPipingGeometry(THREE) {
  const parts = [];
  const rimPts = [];
  for (let i = 0; i < 64; i += 1) {
    const a = (i / 64) * Math.PI * 2;
    const vDip = Math.max(0, Math.cos(a)) ** 6 * -0.018;
    const hood = Math.max(0, -Math.cos(a)) ** 3 * 0.030;
    rimPts.push(new THREE.Vector3(
      Math.sin(a) * 0.065, -0.070 + vDip, 0.002 + Math.cos(a) * 0.067 - hood));
  }
  parts.push({ geometry: new THREE.TubeGeometry(
    new THREE.CatmullRomCurve3(rimPts, true), 128, 0.0016, 8, true) });
  for (const sx of [-1, 1]) { // zipper piping pair down the front
    const pts = [
      new THREE.Vector3(sx * 0.006, -0.088, 0.070),
      new THREE.Vector3(sx * 0.008, -0.125, 0.080),
      new THREE.Vector3(sx * 0.010, -0.160, 0.084),
      new THREE.Vector3(sx * 0.010, -0.194, 0.080),
    ];
    parts.push({ geometry: new THREE.TubeGeometry(
      new THREE.CatmullRomCurve3(pts), 32, 0.0016, 8) });
    // shoulder seam piping
    const seam = [
      new THREE.Vector3(sx * 0.058, -0.082, 0.030),
      new THREE.Vector3(sx * 0.105, -0.118, 0.018),
      new THREE.Vector3(sx * 0.127, -0.152, 0.004),
    ];
    parts.push({ geometry: new THREE.TubeGeometry(
      new THREE.CatmullRomCurve3(seam), 24, 0.0015, 8) });
  }
  return mergeGeometries(THREE, parts);
}

export function createMergedEyesGeometry(THREE, { cornea = false } = {}) {
  const { eyeLeft, eyeRight, eyeRadius } = ICT_ANCHORS;
  const parts = [eyeLeft, eyeRight].map(c => {
    const g = cornea
      ? new THREE.SphereGeometry(eyeRadius * 1.035, 40, 28, 0, Math.PI * 2, 0, Math.PI * 0.52)
      : new THREE.SphereGeometry(eyeRadius, 40, 28);
    const m = new THREE.Matrix4();
    if (cornea) m.makeRotationX(Math.PI / 2);
    m.setPosition(c[0], c[1], c[2] + 0.001); // iris disc proud of eyelid rim
    return { geometry: g, matrix: m };
  });
  return mergeGeometries(THREE, parts);
}

export function createMergedHoopsGeometry(THREE) {
  const { earLeft, earRight } = ICT_ANCHORS;
  const parts = [earLeft, earRight].map(c => {
    // ~66deg: hoop reads as a ring from front/3-4, not an edge-on stick.
    const m = new THREE.Matrix4().makeRotationY(1.15);
    m.setPosition(c[0] + Math.sign(c[0]) * 0.001, c[1] - 0.030, c[2]);
    return { geometry: new THREE.TorusGeometry(0.019, 0.0021, 10, 44), matrix: m };
  });
  return mergeGeometries(THREE, parts);
}

// Brows: curved ribbons over measured brow anchors (browDown centroid
// x=+-0.042 y=0.061 z=0.086; inner brow y=0.058 z=0.094), merged 1 geometry.
export function createMergedBrowsGeometry(THREE) {
  const parts = [];
  for (const sx of [-1, 1]) {
    const seg = 12, positions = [], normals = [], uvs = [], indices = [];
    for (let i = 0; i <= seg; i += 1) {
      const t = i / seg;                       // inner -> outer
      const x = sx * (0.013 + t * 0.040);
      const y = 0.0575 + Math.sin(t * Math.PI * 0.85) * 0.0045 - t * t * 0.003;
      const z = 0.101 - Math.abs(x) * 0.36 + 0.0015;
      const w = 0.0026 * (1 - Math.abs(t - 0.35) * 0.9); // taper both ends
      positions.push(x, y - w, z, x, y + w, z);
      normals.push(0, 0.25, 0.97, 0, 0.25, 0.97);
      uvs.push(t, 0, t, 1);
      if (i < seg) { const a = i * 2; indices.push(a, a + 1, a + 2, a + 1, a + 3, a + 2); }
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
    g.setAttribute('normal', new THREE.Float32BufferAttribute(normals, 3));
    g.setAttribute('uv', new THREE.Float32BufferAttribute(uvs, 2));
    g.setIndex(indices);
    parts.push({ geometry: g });
  }
  return mergeGeometries(THREE, parts);
}

// Hair density shell: scalp cap + bun sphere under the merged cards.
// Varying hairline (a tilted spherical cap cannot do this: enlarged enough
// to clear the forehead it covers it to brow level; old cap was buried
// 7-11mm inside the forehead, leaving bald front + black side slabs).
// phiMax(theta): front 1.02 (hairline y~0.101), side 1.62 (y~0.043, above
// ear), back 2.00 (nape y~0.006). Shell = scalp ellipsoid x1.015, under
// cards (lift 0.0025+). Dark matte underlay only.
export function createHairShellGeometry(THREE) {
  const { scalpCenter, scalpRadii, bunCenter, bunRadius } = ICT_ANCHORS;
  const radial = 64, rings = 20, grow = 1.015;
  const positions = [], normals = [], uvs = [], indices = [];
  for (let j = 0; j <= rings; j += 1) {
    for (let i = 0; i <= radial; i += 1) {
      const theta = (i / radial) * Math.PI * 2; // 0 = +Z front
      const c = Math.cos(theta);
      const phiMax = c >= 0 ? 1.62 - 0.60 * c : 1.62 - 0.38 * c;
      const phi = (j / rings) * phiMax;
      const dir = [Math.sin(phi) * Math.sin(theta), Math.cos(phi),
        Math.sin(phi) * Math.cos(theta)];
      positions.push(
        scalpCenter[0] + dir[0] * scalpRadii[0] * grow,
        scalpCenter[1] + dir[1] * scalpRadii[1] * grow,
        scalpCenter[2] + dir[2] * scalpRadii[2] * grow);
      const n = [dir[0] / scalpRadii[0], dir[1] / scalpRadii[1],
        dir[2] / scalpRadii[2]];
      const nl = Math.hypot(...n) || 1;
      normals.push(n[0] / nl, n[1] / nl, n[2] / nl);
      uvs.push(i / radial, j / rings);
    }
  }
  for (let j = 0; j < rings; j += 1) {
    for (let i = 0; i < radial; i += 1) {
      const a = j * (radial + 1) + i, b = a + radial + 1;
      indices.push(a, b, a + 1, a + 1, b, b + 1);
    }
  }
  const cap = new THREE.BufferGeometry();
  cap.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  cap.setAttribute('normal', new THREE.Float32BufferAttribute(normals, 3));
  cap.setAttribute('uv', new THREE.Float32BufferAttribute(uvs, 2));
  cap.setIndex(indices);
  const bun = new THREE.SphereGeometry(bunRadius * 0.96, 32, 24);
  const m2 = new THREE.Matrix4().makeScale(1, 0.92, 1);
  m2.setPosition(bunCenter[0], bunCenter[1], bunCenter[2]);
  return mergeGeometries(THREE, [{ geometry: cap }, { geometry: bun, matrix: m2 }]);
}
