// Pre-integrated skin LUT generator (Agent 3, T.A.R.A. avatar materials).
//
// Tier 0/1 skin shading: instead of screen-space SSS, the diffuse term is
// pre-integrated over a curved surface patch and baked into a 256x256 LUT:
//   x axis: NdotL in [-1, 1]      (terminator softening + red bleed)
//   y axis: curvature 1/r in [0, MAX_CURVATURE]  (1/cm, r = local radius)
// One texture fetch in the shader replaces the whole scattering integral.
//
// Method (Penner 2011, "Pre-Integrated Skin Shading"; diffusion profile
// from d'Eon et al.): for a point whose normal makes angle theta with the
// light on a sphere of radius r, integrate over the great-circle arc phi:
//   LUT(theta, r) = ∫ max(cos(theta+phi),0) * R(d(phi)) dphi / ∫ R(d(phi)) dphi
//   d(phi) = chord distance = 2 r sin(|phi|/2)
//   R(d)   = sum of 6 Gaussians (per-channel; red scatters widest, which is
//            exactly why the terminator bleeds red/orange, not grey).
// Flat surface (curvature 0) degenerates to clamped lambert, as it must.
//
// Usage:
//   node skin-lut.mjs [outDir]     -> writes skin-lut.png + skin-lut.bin
//                                     + skin-lut.json in outDir (default .)
// Importable: buildSkinLut() returns { size, data:Uint8Array RGBA, meta }.
// No dependencies; PNG is written with node:zlib only.

export const LUT_SIZE = 256;
export const MAX_CURVATURE = 2.0; // 1/cm  => smallest radius 0.5 cm (nose/ear scale)

// d'Eon diffusion profile: weights + variances (mm^2). Red channel uses the
// full wide profile; green/blue are scaled narrower (blood absorbs them).
const PROFILE_W = [0.233, 0.100, 0.118, 0.113, 0.358, 0.078];
const PROFILE_V = [0.0064, 0.0484, 0.187, 0.567, 1.99, 7.41];
const CHANNEL_SCALE = [1.0, 0.45, 0.28]; // R, G, B scatter width multipliers
// Stylized-avatar scatter boost: physical profile at head scale gives a
// terminator bleed of only ~0.06 red (measured); x4 width gives ~0.21 red
// at curvature 1/cm, matching the warm reference-sheet terminator.
const SCATTER_SCALE = 4.0;

function diffusion(dMm, channel) {
  const s = CHANNEL_SCALE[channel] * SCATTER_SCALE;
  let sum = 0;
  for (let i = 0; i < PROFILE_W.length; i += 1) {
    const v = PROFILE_V[i] * s * s;
    sum += PROFILE_W[i] * Math.exp(-(dMm * dMm) / (2 * v));
  }
  return sum;
}

export function buildSkinLut({ size = LUT_SIZE, maxCurvature = MAX_CURVATURE, samples = 256 } = {}) {
  const data = new Uint8Array(size * size * 4);
  for (let y = 0; y < size; y += 1) {
    const curvature = (y / (size - 1)) * maxCurvature; // 1/cm
    const rMm = curvature > 1e-6 ? 10 / curvature : Infinity; // radius in mm
    // Per-row arc weights are shared by every NdotL in the row.
    const rowPhi = new Float64Array(samples);
    const rowW = new Array(samples);
    const rowDen = [0, 0, 0];
    if (Number.isFinite(rMm)) {
      for (let sIdx = 0; sIdx < samples; sIdx += 1) {
        const phi = ((sIdx + 0.5) / samples) * 2 * Math.PI - Math.PI;
        rowPhi[sIdx] = phi;
        const dMm = 2 * rMm * Math.abs(Math.sin(phi / 2));
        rowW[sIdx] = [diffusion(dMm, 0), diffusion(dMm, 1), diffusion(dMm, 2)];
        for (let c = 0; c < 3; c += 1) rowDen[c] += rowW[sIdx][c];
      }
    }
    const rowVals = new Float64Array(size * 3);
    for (let x = 0; x < size; x += 1) {
      const ndotl = (x / (size - 1)) * 2 - 1;
      const theta = Math.acos(Math.max(-1, Math.min(1, ndotl)));
      if (!Number.isFinite(rMm)) {
        const v = Math.max(0, ndotl);
        rowVals[x * 3] = v; rowVals[x * 3 + 1] = v; rowVals[x * 3 + 2] = v;
        continue;
      }
      const num = [0, 0, 0];
      for (let sIdx = 0; sIdx < samples; sIdx += 1) {
        const lit = Math.max(0, Math.cos(theta + rowPhi[sIdx]));
        if (lit === 0) continue;
        for (let c = 0; c < 3; c += 1) num[c] += lit * rowW[sIdx][c];
      }
      for (let c = 0; c < 3; c += 1) rowVals[x * 3 + c] = num[c] / rowDen[c];
    }
    // Renormalize per channel so a fully-facing point (NdotL=1) is white at
    // every curvature; without this the wide red profile leaks energy and
    // highlights tint cyan. Terminator bleed ratios are preserved.
    const peak = [rowVals[(size - 1) * 3], rowVals[(size - 1) * 3 + 1], rowVals[(size - 1) * 3 + 2]];
    for (let x = 0; x < size; x += 1) {
      const i = (y * size + x) * 4;
      for (let c = 0; c < 3; c += 1) {
        const v = peak[c] > 1e-6 ? rowVals[x * 3 + c] / peak[c] : rowVals[x * 3 + c];
        data[i + c] = Math.round(255 * Math.min(1, v));
      }
      data[i + 3] = 255;
    }
  }
  return {
    size,
    data,
    meta: {
      size, maxCurvature,
      xAxis: 'NdotL [-1,1]', yAxis: 'curvature 1/r [0,2] 1/cm',
      profile: 'dEon 6-gaussian', channelScale: CHANNEL_SCALE, samples,
    },
  };
}

// ------------------------------------------------------------ PNG writer
import { deflateSync } from 'node:zlib';
import { writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';

const CRC_TABLE = (() => {
  const t = new Int32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c;
  }
  return t;
})();
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, body) {
  const len = Buffer.alloc(4); len.writeUInt32BE(body.length);
  const td = Buffer.concat([Buffer.from(type, 'ascii'), body]);
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
}
export function lutToPng({ size, data }) {
  const raw = Buffer.alloc(size * (1 + size * 4));
  for (let y = 0; y < size; y += 1) {
    // PNG rows top-to-bottom; flip so curvature 0 (flat) is the bottom row,
    // matching texture v=0 at bottom in WebGL UV space.
    const srcY = size - 1 - y;
    raw[y * (1 + size * 4)] = 0;
    Buffer.from(data.buffer, srcY * size * 4, size * 4)
      .copy(raw, y * (1 + size * 4) + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0); ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; ihdr[9] = 6; // 8-bit RGBA
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const outDir = process.argv[2] ?? '.';
  mkdirSync(outDir, { recursive: true });
  const t0 = Date.now();
  const lut = buildSkinLut();
  writeFileSync(join(outDir, 'skin-lut.png'), lutToPng(lut));
  writeFileSync(join(outDir, 'skin-lut.bin'), Buffer.from(lut.data));
  writeFileSync(join(outDir, 'skin-lut.json'), JSON.stringify(lut.meta, null, 2));
  // sanity: flat row = clamped lambert; high curvature bleeds past terminator
  const at = (ndotl, curv) => {
    const x = Math.round(((ndotl + 1) / 2) * (lut.size - 1));
    const y = Math.round((curv / MAX_CURVATURE) * (lut.size - 1));
    const i = (y * lut.size + x) * 4;
    return [lut.data[i], lut.data[i + 1], lut.data[i + 2]];
  };
  console.log(`skin LUT ${lut.size}x${lut.size} built in ${Date.now() - t0}ms -> ${outDir}`);
  console.log('flat  NdotL=0.0 curv=0   ', at(0, 0), '(expect ~0,0,0)');
  console.log('flat  NdotL=0.5 curv=0   ', at(0.5, 0), '(expect ~128 grey)');
  console.log('curv  NdotL=0.0 curv=0.5 ', at(0, 0.5), '(expect red bleed R>G>B)');
  console.log('curv  NdotL=-0.3 curv=1.0', at(-0.3, 1.0), '(expect faint red past terminator)');
  console.log('curv  NdotL=1.0 curv=2.0 ', at(1, 2.0), '(expect near white)');
}
