// Auto GPU tier detection (Agent 1 prototype, 2026-12-14).
// Pure classifier: adapter identity + limits -> Tier 0/1/2 + QualityConfig.
// Tier table from REFERENCE.md (Abett reference lock). Targets, not claims.

export const QUALITY_CONFIGS = {
  0: { // Low / iGPU: Intel UHD, Vega, mobile, software fallback
    tier: 0, name: 'Low', lod_level: 2, render_scale: 0.75,
    render_scale_min: 0.65, render_scale_max: 0.8,
    use_ssss: false, skin: 'preintegrated-lut-256', bloom: 'none',
    max_active_morphs: 8, texture_max_dim: 1024,
    target_fps: 30, vram_budget_mb: 400,
  },
  1: { // Mid: Iris Xe, GTX 1650, M1, 680M/780M
    tier: 1, name: 'Medium', lod_level: 1, render_scale: 0.92,
    render_scale_min: 0.85, render_scale_max: 1.0,
    use_ssss: false, skin: 'lut+micro-normal', bloom: 'quarter-res',
    max_active_morphs: 16, texture_max_dim: 2048,
    target_fps: 60, vram_budget_mb: 1200,
  },
  2: { // High: RTX 4050+
    tier: 2, name: 'High', lod_level: 0, render_scale: 1.0,
    render_scale_min: 0.85, render_scale_max: 1.0,
    use_ssss: true, skin: 'screen-space-sss+dual-specular', bloom: 'half-res-kawase',
    max_active_morphs: 32, texture_max_dim: 4096,
    target_fps: 120, vram_budget_mb: 3500,
  },
};

const HIGH = [
  /rtx\s?[2-9]\d{3}/i, /rtx\s?a\d{4}/i, /geforce\s?rtx/i,
  /radeon\s?rx\s?[6-9]\d{3}/i, /radeon\s?pro\s?w/i,
  /apple\s?m[2-9]\s?(pro|max|ultra)/i, /apple\s?m[3-9]\b/i,
  /arc\s?a[5-9]\d{2}/i, /quadro\s?rtx/i,
];
const MID = [
  /iris.*\bxe\b/i, /gtx\s?16\d{2}/i, /gtx\s?10[6-9]0/i,
  /apple\s?m1\b/i, /apple\s?m2\b/i,
  /radeon\s?(680m|780m|760m|660m)/i, /arc\s?a[3-4]\d{2}/i,
  /radeon\s?rx\s?5[5-9]\d{2}/i, /geforce\s?mx/i,
];
const LOW = [
  /intel.*(uhd|hd)\s?graphics/i, /vega\s?\d/i, /radeon\s?graphics/i,
  /mali/i, /adreno/i, /powervr/i, /swiftshader/i, /llvmpipe/i,
  /microsoft basic render/i, /software/i,
];

// info: {vendor, architecture, device, description, isFallbackAdapter,
//        limits: {maxBufferSize, maxTextureDimension2D, maxComputeWorkgroupSizeX}}
export function classifyAdapter(info = {}) {
  const hay = [info.vendor, info.architecture, info.device, info.description]
    .filter(Boolean).join(' ');
  const reasons = [];
  let tier = null;
  if (info.isFallbackAdapter) { tier = 0; reasons.push('isFallbackAdapter=true'); }
  else if (HIGH.some((r) => r.test(hay))) { tier = 2; reasons.push('high-end name match'); }
  else if (LOW.some((r) => r.test(hay))) { tier = 0; reasons.push('low/iGPU name match'); }
  else if (MID.some((r) => r.test(hay))) { tier = 1; reasons.push('mid name match'); }
  if (tier === null) {
    // Unknown adapter: decide from limits only, conservatively.
    const buf = info.limits?.maxBufferSize ?? 0;
    const tex = info.limits?.maxTextureDimension2D ?? 0;
    if (buf >= 2 ** 31 && tex >= 16384) { tier = 1; reasons.push('unknown name, strong limits -> Medium (never auto-High)'); }
    else { tier = 0; reasons.push('unknown name, weak/absent limits -> Low'); }
  }
  // Limits can demote, never promote past the name verdict.
  const tex = info.limits?.maxTextureDimension2D ?? 0;
  if (tier === 2 && tex > 0 && tex < 8192) { tier = 1; reasons.push(`maxTextureDimension2D=${tex} demotes High->Medium`); }
  if (tier === 1 && tex > 0 && tex < 4096) { tier = 0; reasons.push(`maxTextureDimension2D=${tex} demotes Medium->Low`); }
  return { tier, config: { ...QUALITY_CONFIGS[tier] }, reasons, identity: hay || '(empty)' };
}

export async function detectGpuTier() {
  if (!('gpu' in navigator)) {
    return { ...classifyAdapter({ description: 'no navigator.gpu' }),
             adapter: null, note: 'navigator.gpu missing -> WebGL2 cascade, Tier 0 config' };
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
      const adapter = await navigator.gpu.requestAdapter(opts);
      tried.push(`${label}=${adapter ? 'adapter' : 'null'}`);
      if (adapter) {
        let info = adapter.info ?? {};
        if (!info.vendor && adapter.requestAdapterInfo) {
          try { info = await adapter.requestAdapterInfo(); } catch {}
        }
        const limits = {
          maxBufferSize: adapter.limits.maxBufferSize,
          maxTextureDimension2D: adapter.limits.maxTextureDimension2D,
          maxComputeWorkgroupSizeX: adapter.limits.maxComputeWorkgroupSizeX,
        };
        return {
          ...classifyAdapter({ ...info, isFallbackAdapter: adapter.isFallbackAdapter, limits }),
          adapter: { info, isFallbackAdapter: adapter.isFallbackAdapter,
                     features: [...adapter.features], limits, via: label },
          tried,
        };
      }
    } catch (e) {
      tried.push(`${label}=ERROR ${e.name}: ${e.message}`);
    }
  }
  return { ...classifyAdapter({ description: 'requestAdapter null' }),
           adapter: null, tried, note: 'all requestAdapter attempts null -> WebGL2 cascade' };
}
