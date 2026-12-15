// GPU tier classifier pins (SWARM2-RESPAWN avatar RTX tier fix).
// Regression fixture is the headed RTX 4050 proof of 2026-12-14:
// vendor=nvidia architecture=lovelace, device/description blank,
// isFallbackAdapter undefined, limits 16384 / 4294967292 / 1024,
// badge "WebGPU vendor=nvidia arch=lovelace", fps 59.9-60.0.
// The old name-only classifier capped that adapter at Tier 1 Medium.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import {
  QUALITY_CONFIGS,
  adapterInfoOf,
  classifyAdapter,
  detectGpuTier,
  hasStrongLimits,
} from './gpu-tier.js';

const STRONG = {
  maxTextureDimension2D: 16384,
  maxBufferSize: 4294967292,
  maxComputeWorkgroupSizeX: 1024,
};
const WEAK = {
  maxTextureDimension2D: 8192,
  maxBufferSize: 268435456,
  maxComputeWorkgroupSizeX: 256,
};

test('headed RTX 4050 proof fixture: blank name nvidia/lovelace -> Tier 2 High', () => {
  const r = classifyAdapter({
    vendor: 'nvidia',
    architecture: 'lovelace',
    device: '',
    description: '',
    isFallbackAdapter: undefined,
    limits: STRONG,
  });
  assert.equal(r.tier, 2);
  assert.equal(r.config.name, 'High');
  assert.equal(r.source, 'vendor-arch');
  assert.match(r.reasons.join(';'), /nvidia\/lovelace/);
});

test('discrete-only archs need strong limits for High, else Medium', () => {
  for (const [vendor, architecture] of [
    ['nvidia', 'lovelace'],
    ['nvidia', 'blackwell'],
    ['amd', 'rdna-4'],
  ]) {
    assert.equal(
      classifyAdapter({ vendor, architecture, limits: STRONG }).tier, 2,
      `${vendor}/${architecture} strong`);
    assert.equal(
      classifyAdapter({ vendor, architecture, limits: WEAK }).tier, 1,
      `${vendor}/${architecture} weak`);
    assert.equal(
      classifyAdapter({ vendor, architecture }).tier, 1,
      `${vendor}/${architecture} no limits`);
  }
});

test('ambiguous iGPU/discrete archs cap at Medium even with strong limits', () => {
  // AMD 680M iGPU (prior default adapter amd/rdna-2) must not go High;
  // same for rdna-3, Intel xe (Iris Xe vs Arc), Apple base vs Pro,
  // and older NVIDIA discrete archs whose floor is below RTX 4050.
  for (const [vendor, architecture] of [
    ['amd', 'rdna-2'],
    ['amd', 'rdna-3'],
    ['intel', 'xe'],
    ['intel', 'gen-12lp'],
    ['apple', 'apple-8'],
    ['nvidia', 'ampere'],
    ['nvidia', 'turing'],
    ['nvidia', 'pascal'],
  ]) {
    const r = classifyAdapter({ vendor, architecture, limits: STRONG });
    assert.equal(r.tier, 1, `${vendor}/${architecture}`);
    assert.equal(r.source, 'vendor-arch');
  }
});

test('low/mobile archs and software adapters are Tier 0', () => {
  for (const [vendor, architecture] of [
    ['intel', 'gen-9'],
    ['amd', 'vega'],
    ['qualcomm', 'adreno'],
    ['arm', 'mali'],
    ['nvidia', 'kepler'],
    ['google', 'swiftshader'],
  ]) {
    assert.equal(
      classifyAdapter({ vendor, architecture, limits: STRONG }).tier, 0,
      `${vendor}/${architecture}`);
  }
  assert.equal(classifyAdapter({
    vendor: 'nvidia', architecture: 'lovelace',
    isFallbackAdapter: true, limits: STRONG,
  }).tier, 0);
  assert.equal(classifyAdapter({
    description: 'Google SwiftShader', limits: STRONG,
  }).tier, 0);
});

test('explicit names still win over vendor/arch', () => {
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4050 Laptop GPU', limits: STRONG,
  }).tier, 2);
  assert.equal(classifyAdapter({
    vendor: 'nvidia', architecture: 'turing',
    description: 'NVIDIA GeForce RTX 2070', limits: STRONG,
  }).tier, 2);
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce GTX 1650', limits: STRONG,
  }).tier, 1);
  assert.equal(classifyAdapter({
    vendor: 'amd', architecture: 'rdna-2',
    description: 'AMD Radeon 680M', limits: STRONG,
  }).tier, 1);
  assert.equal(classifyAdapter({
    description: 'Intel(R) UHD Graphics 620', limits: STRONG,
  }).tier, 0);
  assert.equal(classifyAdapter({
    description: 'Apple M2 Pro', limits: STRONG,
  }).tier, 2);
  assert.equal(classifyAdapter({
    description: 'Apple M1', limits: STRONG,
  }).tier, 1);
});

test('name floor: sub-4050-class discrete names are Medium, never High', () => {
  // Verifier finding on 716e4fb: RTX 3050 Laptop and RX 6400 matched
  // the broad High regexes despite the RTX 4050-class High floor.
  // Strong limits must not promote them back.
  for (const description of [
    'NVIDIA GeForce RTX 3050 Laptop GPU',
    'NVIDIA GeForce RTX 3050 Ti Laptop GPU',
    'NVIDIA GeForce RTX 2050',
    'NVIDIA GeForce RTX 2060',
    'NVIDIA RTX A2000 Laptop GPU',
    'AMD Radeon RX 6400',
    'AMD Radeon RX 6500 XT',
    'AMD Radeon RX 6300',
    'AMD Radeon Pro W6400',
  ]) {
    const r = classifyAdapter({ description, limits: STRONG });
    assert.equal(r.tier, 1, description);
    assert.equal(r.source, 'name', description);
  }
});

test('name floor: at/above-floor discrete names stay High', () => {
  for (const description of [
    'NVIDIA GeForce RTX 4050 Laptop GPU',
    'NVIDIA GeForce RTX 3060',
    'NVIDIA GeForce RTX 5050',
    'AMD Radeon RX 6600',
    'AMD Radeon RX 7600',
    'AMD Radeon RX 9070 XT',
  ]) {
    const r = classifyAdapter({ description, limits: STRONG });
    assert.equal(r.tier, 2, description);
    assert.equal(r.source, 'name', description);
  }
});

test('bare family name without a model never earns name-High', () => {
  // "GeForce RTX" / "Radeon RX" alone say nothing about the floor:
  // fall through to vendor/architecture or the capped limits verdict.
  const bare = classifyAdapter({
    description: 'NVIDIA GeForce RTX', limits: STRONG,
  });
  assert.equal(bare.tier, 1);
  assert.equal(bare.source, 'limits');
  assert.equal(classifyAdapter({
    vendor: 'nvidia', architecture: 'ampere',
    description: 'NVIDIA GeForce RTX', limits: STRONG,
  }).tier, 1);
  assert.equal(classifyAdapter({
    description: 'AMD Radeon RX', limits: STRONG,
  }).tier, 1);
  // ...but a blank-model lovelace adapter still earns vendor-arch High.
  const lovelace = classifyAdapter({
    vendor: 'nvidia', architecture: 'lovelace',
    description: 'NVIDIA GeForce RTX', limits: STRONG,
  });
  assert.equal(lovelace.tier, 2);
  assert.equal(lovelace.source, 'vendor-arch');
});

test('unknown identity: strong limits cap at Medium, weak/absent Low', () => {
  const strong = classifyAdapter({ limits: STRONG });
  assert.equal(strong.tier, 1);
  assert.equal(strong.source, 'limits');
  assert.match(strong.reasons.join(';'), /never auto-High/);
  assert.equal(classifyAdapter({ limits: WEAK }).tier, 0);
  assert.equal(classifyAdapter({}).tier, 0);
  assert.equal(classifyAdapter({
    vendor: 'acme', architecture: 'mystery-9', limits: STRONG,
  }).tier, 1);
});

test('limits demote a name verdict, never promote it', () => {
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4050',
    limits: { maxTextureDimension2D: 4096, maxBufferSize: 2 ** 32 },
  }).tier, 1);
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce GTX 1650',
    limits: { maxTextureDimension2D: 2048, maxBufferSize: 2 ** 32 },
  }).tier, 0);
});

test('demotion review: below-guaranteed buffer/compute demote, caps do not', () => {
  // Egregiously tiny present limits demote a High name even when the
  // texture dimension is large (texture-only demotion missed this).
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4090',
    limits: { ...STRONG, maxBufferSize: 128 * 1024 * 1024 },
  }).tier, 1);
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4090',
    limits: { ...STRONG, maxComputeWorkgroupSizeX: 192 },
  }).tier, 1);
  // Quarter-scale buffer/compute cascade straight to Low.
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4090',
    limits: { ...STRONG, maxBufferSize: 1024 },
  }).tier, 0);
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4090',
    limits: { ...STRONG, maxComputeWorkgroupSizeX: 64 },
  }).tier, 0);
  // Quarter-scale limits cascade Medium->Low.
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4090',
    limits: {
      maxTextureDimension2D: 2048, maxBufferSize: 1024,
      maxComputeWorkgroupSizeX: 64,
    },
  }).tier, 0);
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce GTX 1650',
    limits: { ...STRONG, maxBufferSize: 32 * 1024 * 1024 },
  }).tier, 0);
  // Browser caps at/above WebGPU guaranteed minimums do not demote a
  // named adapter, and absent limits never demote it either.
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4090',
    limits: {
      maxTextureDimension2D: 16384, maxBufferSize: 2 ** 30,
      maxComputeWorkgroupSizeX: 512,
    },
  }).tier, 2);
  assert.equal(classifyAdapter({
    description: 'NVIDIA GeForce RTX 4090',
  }).tier, 2);
});

test('vendor/arch normalization: case, spaces, underscores', () => {
  assert.equal(classifyAdapter({
    vendor: ' NVIDIA ', architecture: 'Ada Lovelace', limits: STRONG,
  }).tier, 2);
  assert.equal(classifyAdapter({
    vendor: 'AMD', architecture: 'rdna_2', limits: STRONG,
  }).tier, 1);
});

test('hasStrongLimits matches the measured RTX limits', () => {
  assert.equal(hasStrongLimits(STRONG), true);
  assert.equal(hasStrongLimits(WEAK), false);
  assert.equal(hasStrongLimits({}), false);
  assert.equal(hasStrongLimits(undefined), false);
  // Absent compute limit does not block; present-but-small does.
  assert.equal(hasStrongLimits({
    maxTextureDimension2D: 16384, maxBufferSize: 2 ** 31,
  }), true);
  assert.equal(hasStrongLimits({ ...STRONG, maxComputeWorkgroupSizeX: 256 }), false);
});

test('quality configs keep contract morph caps 8/16/32', () => {
  assert.equal(QUALITY_CONFIGS[0].max_active_morphs, 8);
  assert.equal(QUALITY_CONFIGS[1].max_active_morphs, 16);
  assert.equal(QUALITY_CONFIGS[2].max_active_morphs, 32);
  assert.equal(QUALITY_CONFIGS[2].target_fps, 120);
});

test('adapterInfoOf reads non-enumerable info fields explicitly', () => {
  // Chromium adapter.info fields are non-enumerable: {...info} === {}.
  const info = {};
  for (const [k, v] of Object.entries({
    vendor: 'nvidia', architecture: 'lovelace', device: '', description: '',
  })) {
    Object.defineProperty(info, k, { value: v, enumerable: false });
  }
  assert.deepEqual({ ...info }, {});
  const adapter = {
    info,
    isFallbackAdapter: undefined,
    limits: STRONG,
    features: new Set(['texture-compression-bc']),
  };
  const picked = adapterInfoOf(adapter);
  assert.equal(picked.vendor, 'nvidia');
  assert.equal(picked.architecture, 'lovelace');
  assert.equal(classifyAdapter(picked).tier, 2);
});

test('detectGpuTier: fake navigator with blank-name RTX adapter -> High', async () => {
  const info = {};
  for (const [k, v] of Object.entries({
    vendor: 'nvidia', architecture: 'lovelace', device: '', description: '',
  })) {
    Object.defineProperty(info, k, { value: v, enumerable: false });
  }
  const nav = {
    gpu: {
      requestAdapter: async () => ({
        info,
        isFallbackAdapter: undefined,
        limits: STRONG,
        features: new Set(['texture-compression-bc']),
      }),
    },
  };
  const r = await detectGpuTier(nav);
  assert.equal(r.tier, 2);
  assert.equal(r.adapter.vendor, 'nvidia');
  assert.equal(r.adapter.architecture, 'lovelace');
  assert.equal(r.adapter.via, 'high-performance');
});

test('detectGpuTier: missing navigator.gpu and null adapters -> Tier 0', async () => {
  const missing = await detectGpuTier({});
  assert.equal(missing.tier, 0);
  assert.equal(missing.adapter, null);
  const nulled = await detectGpuTier({
    gpu: { requestAdapter: async () => null },
  });
  assert.equal(nulled.tier, 0);
  assert.equal(nulled.tried.length, 4);
});

test('wiring: avatar-threejs imports detectGpuTier, allowlist serves gpu-tier.js', () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const root = join(here, '..', '..');
  const threejs = readFileSync(
    join(root, 'prototypes/avatar-webgpu/avatar-threejs.js'), 'utf8');
  const avatarWeb = readFileSync(join(root, 'src/avatar_web.rs'), 'utf8');
  assert.match(threejs, /from '\.\/gpu-tier\.js'/);
  assert.match(threejs, /detectGpuTier\(\)/);
  assert.ok(avatarWeb.includes('/prototypes/avatar-webgpu/gpu-tier.js'));
  assert.ok(avatarWeb.includes(
    'include_bytes!("../prototypes/avatar-webgpu/gpu-tier.js")'));
});
