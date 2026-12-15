// Auto GPU tier detection for the Three.js avatar page.
//
// Why vendor/architecture matter: on the headed RTX 4050 proof
// (2026-12-14, Brave/WebGPU, PRIME + NVIDIA ICD) the adapter reported
// vendor="nvidia" architecture="lovelace" with device/description BLANK
// and isFallbackAdapter undefined, at 59.9-60.0 fps. A classifier that
// keys only off the adapter name therefore capped a proven RTX 4050 at
// Tier 1 Medium. This module classifies, in order:
//   1. fallback/software adapters            -> Tier 0
//   2. an explicit device/description name   -> name table
//   3. vendor + architecture (blank name)    -> architecture table
//   4. unknown identity                      -> limits only, capped Medium
// Limits gate the architecture-High verdict and can demote; they never
// promote an unknown or ambiguous adapter to High.
//
// Architecture table principle: an architecture earns High only when it
// is discrete-only AND its weakest gaming part meets the High floor
// (RTX 4050 class). Architectures spanning iGPU and discrete parts
// (AMD rdna-2/rdna-3: 680M/780M iGPU vs RX discrete; Intel xe: Iris Xe
// vs Arc; Apple: base vs Pro/Max) are ambiguous without a name and cap
// at Medium. Older NVIDIA discrete archs (ampere/turing/pascal) cap at
// Medium because their floor (RTX 3050 / GTX 1650 class) is below the
// High floor and the name is blank.
//
// Tier table targets (not claims): Low 30fps, Medium 60fps, High 120fps.
// Morph caps follow the shared-buffer contract: Low 8 / Mid 16 / High 32.

export const QUALITY_CONFIGS = {
  0: { // Low / iGPU: Intel UHD, Vega, mobile, software fallback
    tier: 0, name: 'Low', lod_level: 2, render_scale: 0.75,
    render_scale_min: 0.65, render_scale_max: 0.8,
    use_ssss: false, skin: 'preintegrated-lut-256', bloom: 'none',
    max_active_morphs: 8, texture_max_dim: 1024,
    target_fps: 30, vram_budget_mb: 400,
  },
  1: { // Mid: Iris Xe, GTX 1650, M1, 680M/780M, ambiguous archs
    tier: 1, name: 'Medium', lod_level: 1, render_scale: 0.92,
    render_scale_min: 0.85, render_scale_max: 1.0,
    use_ssss: false, skin: 'lut+micro-normal', bloom: 'quarter-res',
    max_active_morphs: 16, texture_max_dim: 2048,
    target_fps: 60, vram_budget_mb: 1200,
  },
  2: { // High: RTX 4050+ class
    tier: 2, name: 'High', lod_level: 0, render_scale: 1.0,
    render_scale_min: 0.85, render_scale_max: 1.0,
    use_ssss: true, skin: 'screen-space-sss+dual-specular', bloom: 'half-res-kawase',
    max_active_morphs: 32, texture_max_dim: 4096,
    target_fps: 120, vram_budget_mb: 3500,
  },
};

// Name table obeys the same High floor as the architecture table
// (RTX 4050 class): sub-floor discrete parts (RTX 2050/2060/3050,
// RX 6300/6400/6500, workstation equivalents) are Medium even with
// strong limits -- limits never promote. A bare family name with no
// model number ("GeForce RTX", "Radeon RX") matches neither table and
// falls through to vendor/architecture or the capped limits verdict.
const HIGH_NAME = [
  /rtx\s?(20[7-9]\d|30[6-9]\d|40[5-9]\d|50[5-9]\d|[6-9]\d{3})(?!\d)/i,
  /rtx\s?a[3-9]\d{3}(?!\d)/i, /quadro\s?rtx\s?[4-9]\d{3}(?!\d)/i,
  /radeon\s?rx\s?(6[6-9]\d{2}|7[6-9]\d{2}|9\d{3})(?!\d)/i,
  /radeon\s?pro\s?w(66|68|79|9\d)\d{2}(?!\d)/i,
  /apple\s?m[2-9]\s?(pro|max|ultra)/i, /apple\s?m[3-9]\b/i,
  /arc\s?[ab][5-9]\d{2}/i,
];
const MID_NAME = [
  /rtx\s?(20[5-6]\d|305\d)(?!\d)/i,
  /rtx\s?a[12]\d{3}(?!\d)/i, /quadro\s?rtx\s?3\d{3}(?!\d)/i,
  /radeon\s?rx\s?(6[3-5]\d{2}|7[0-5]\d{2})(?!\d)/i,
  /radeon\s?pro\s?w(6[3-5]|75)\d{2}(?!\d)/i,
  /iris.*\bxe\b/i, /gtx\s?16\d{2}/i, /gtx\s?10[6-9]0/i,
  /apple\s?m1\b/i, /apple\s?m2\b/i,
  /radeon\s?(680m|780m|760m|660m|740m|840m|880m|890m)/i,
  /arc\s?[ab][3-4]\d{2}/i,
  /radeon\s?rx\s?5[5-9]\d{2}/i, /geforce\s?mx/i,
];
const LOW_NAME = [
  /intel.*(uhd|hd)\s?graphics/i, /vega\s?\d/i, /radeon\s?graphics/i,
  /mali/i, /adreno/i, /powervr/i, /swiftshader/i, /llvmpipe/i,
  /microsoft basic render/i, /software/i,
];

// vendor -> architecture -> verdict when the name is blank.
// 'high' still requires strong limits (see classifyAdapter).
const ARCH_TABLE = {
  nvidia: {
    // Discrete-only, floor at/above RTX 4050 class.
    lovelace: 'high', 'ada-lovelace': 'high', ada: 'high',
    blackwell: 'high',
    // Discrete, but floor below High or name-ambiguous.
    ampere: 'medium', turing: 'medium', volta: 'medium', pascal: 'medium',
    maxwell: 'low', kepler: 'low', fermi: 'low',
  },
  amd: {
    'rdna-4': 'high', // RX 9000 discrete-only
    // rdna-2/rdna-3 span 680M/780M-class iGPUs and RX discrete: ambiguous.
    'rdna-3': 'medium', 'rdna-2': 'medium', 'rdna-1': 'medium', rdna: 'medium',
    vega: 'low', gcn: 'low',
  },
  intel: {
    // xe spans Iris Xe iGPU and Arc discrete: ambiguous.
    xe: 'medium', 'xe-lpg': 'medium', 'xe-hpg': 'medium', 'xe-2': 'medium',
    'gen-12lp': 'medium', 'gen-12': 'medium',
    'gen-11': 'low', 'gen-9': 'low', 'gen-8': 'low',
  },
  apple: {
    // Base vs Pro/Max/Ultra cannot be told apart from architecture.
    'apple-7': 'medium', 'apple-8': 'medium', 'apple-9': 'medium',
    'apple-10': 'medium',
  },
  qualcomm: { adreno: 'low' },
  arm: { mali: 'low', valhall: 'low', bifrost: 'low' },
  imagination: { powervr: 'low' },
  google: { swiftshader: 'low' },
};

function norm(value) {
  return String(value ?? '').trim().toLowerCase().replace(/[\s_]+/g, '-');
}

// Strong limits as measured on the RTX 4050 headed proof:
// maxTextureDimension2D=16384, maxBufferSize=4294967292 (~4GiB),
// maxComputeWorkgroupSizeX=1024. Absent compute limit does not block;
// a present-but-small one does.
export function hasStrongLimits(limits = {}) {
  const tex = limits?.maxTextureDimension2D ?? 0;
  const buf = limits?.maxBufferSize ?? 0;
  const compute = limits?.maxComputeWorkgroupSizeX ?? 0;
  return tex >= 16384 && buf >= 2 ** 31 && (compute === 0 || compute >= 512);
}

// info: {vendor, architecture, device, description, isFallbackAdapter,
//        limits: {maxBufferSize, maxTextureDimension2D,
//                 maxComputeWorkgroupSizeX}}
// Returns {tier, config, reasons, identity, source} where source is
// 'fallback' | 'name' | 'vendor-arch' | 'limits'.
export function classifyAdapter(info = {}) {
  const vendor = norm(info.vendor);
  const arch = norm(info.architecture);
  const nameHay = [info.device, info.description].filter(Boolean).join(' ');
  const identity = [vendor, arch, nameHay].filter(Boolean).join(' ') || '(empty)';
  const reasons = [];
  let tier = null;
  let source = null;

  if (info.isFallbackAdapter === true) {
    tier = 0; source = 'fallback';
    reasons.push('isFallbackAdapter=true');
  } else if (/swiftshader|llvmpipe|microsoft basic render|software/i.test(nameHay)
    || (vendor === 'google' && arch === 'swiftshader')) {
    tier = 0; source = 'fallback';
    reasons.push('software adapter identity');
  } else if (HIGH_NAME.some((r) => r.test(nameHay))) {
    tier = 2; source = 'name';
    reasons.push(`high-end name match: ${nameHay}`);
  } else if (MID_NAME.some((r) => r.test(nameHay))) {
    tier = 1; source = 'name';
    reasons.push(`mid name match: ${nameHay}`);
  } else if (LOW_NAME.some((r) => r.test(nameHay))) {
    tier = 0; source = 'name';
    reasons.push(`low/iGPU name match: ${nameHay}`);
  }

  if (tier === null && vendor && arch) {
    const verdict = ARCH_TABLE[vendor]?.[arch];
    if (verdict === 'high') {
      source = 'vendor-arch';
      if (hasStrongLimits(info.limits)) {
        tier = 2;
        reasons.push(
          `blank name, ${vendor}/${arch} discrete-only arch at/above High floor`
          + ' + strong limits -> High');
      } else {
        tier = 1;
        reasons.push(
          `blank name, ${vendor}/${arch} discrete-only arch but limits`
          + ' weak/absent -> Medium (High requires strong limits)');
      }
    } else if (verdict === 'medium') {
      tier = 1; source = 'vendor-arch';
      reasons.push(
        `blank name, ${vendor}/${arch} ambiguous or below-High-floor arch`
        + ' -> Medium (never auto-High without a name)');
    } else if (verdict === 'low') {
      tier = 0; source = 'vendor-arch';
      reasons.push(`blank name, ${vendor}/${arch} low/mobile arch -> Low`);
    }
  }

  if (tier === null) {
    // Unknown identity: decide from limits only, conservatively.
    source = 'limits';
    if (hasStrongLimits(info.limits)) {
      tier = 1;
      reasons.push('unknown identity, strong limits -> Medium (never auto-High)');
    } else {
      tier = 0;
      reasons.push('unknown identity, weak/absent limits -> Low');
    }
  }

  // Limits can demote, never promote past the identity verdict.
  // Demotion review (2026-12-14): texture dimension alone missed a
  // High name reporting egregiously tiny buffer/compute limits, so
  // present-but-below-WebGPU-guaranteed limits (texture <8192,
  // buffer <256MiB, computeWorkgroupSizeX <256) demote High->Medium
  // and quarter-scale limits demote Medium->Low (cascading). Absent
  // limits (0) never demote a named adapter, and browser caps at or
  // above the guaranteed minimums (e.g. a 1GiB maxBufferSize cap) do
  // not demote either: identity wins over API caps. Blank-name High
  // still requires the full strong limits above.
  const tex = info.limits?.maxTextureDimension2D ?? 0;
  const buf = info.limits?.maxBufferSize ?? 0;
  const compute = info.limits?.maxComputeWorkgroupSizeX ?? 0;
  if (tier === 2 && ((tex > 0 && tex < 8192)
    || (buf > 0 && buf < 256 * 1024 * 1024)
    || (compute > 0 && compute < 256))) {
    tier = 1;
    reasons.push(
      `limits tex=${tex} buf=${buf} computeX=${compute}`
      + ' below WebGPU guaranteed minimums demote High->Medium');
  }
  if (tier === 1 && ((tex > 0 && tex < 4096)
    || (buf > 0 && buf < 64 * 1024 * 1024)
    || (compute > 0 && compute < 128))) {
    tier = 0;
    reasons.push(
      `limits tex=${tex} buf=${buf} computeX=${compute}`
      + ' quarter-scale demote Medium->Low');
  }

  return { tier, config: { ...QUALITY_CONFIGS[tier] }, reasons, identity, source };
}

// adapter.info fields are non-enumerable in Chromium: spreading the
// object yields {} and silently loses vendor/architecture. Pick every
// field explicitly. isFallbackAdapter may be undefined (Brave proof);
// only === true counts as fallback.
export function adapterInfoOf(adapter) {
  const info = adapter?.info ?? {};
  return {
    vendor: info.vendor ?? '',
    architecture: info.architecture ?? '',
    device: info.device ?? '',
    description: info.description ?? '',
    isFallbackAdapter: adapter?.isFallbackAdapter,
    limits: {
      maxBufferSize: adapter?.limits?.maxBufferSize ?? 0,
      maxTextureDimension2D: adapter?.limits?.maxTextureDimension2D ?? 0,
      maxComputeWorkgroupSizeX: adapter?.limits?.maxComputeWorkgroupSizeX ?? 0,
    },
  };
}

export async function detectGpuTier(nav = globalThis.navigator) {
  if (!nav?.gpu) {
    return {
      ...classifyAdapter({ description: 'no navigator.gpu' }),
      adapter: null,
      note: 'navigator.gpu missing -> WebGL2 cascade, Tier 0 config',
    };
  }
  const attempts = [
    ['high-performance', { powerPreference: 'high-performance' }],
    ['default', {}],
    ['low-power', { powerPreference: 'low-power' }],
    ['fallback', { forceFallbackAdapter: true }],
  ];
  const tried = [];
  for (const [label, opts] of attempts) {
    try {
      const adapter = await nav.gpu.requestAdapter(opts);
      tried.push(`${label}=${adapter ? 'adapter' : 'null'}`);
      if (adapter) {
        const info = adapterInfoOf(adapter);
        return {
          ...classifyAdapter(info),
          adapter: {
            vendor: info.vendor,
            architecture: info.architecture,
            device: info.device,
            description: info.description,
            isFallbackAdapter: info.isFallbackAdapter,
            features: adapter.features ? [...adapter.features] : [],
            limits: info.limits,
            via: label,
          },
          tried,
        };
      }
    } catch (e) {
      tried.push(`${label}=ERROR ${e.name}: ${e.message}`);
    }
  }
  return {
    ...classifyAdapter({ description: 'requestAdapter null' }),
    adapter: null,
    tried,
    note: 'all requestAdapter attempts null -> WebGL2 cascade',
  };
}
