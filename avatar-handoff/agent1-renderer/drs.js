// Dynamic Resolution Scaling governor (Agent 1 prototype, 2026-12-14).
// UI stays at native res (crisp); only the 3D viewport render target scales.
// EMA frame time vs target (16.6ms @60fps): step down 0.05 when over,
// recover 0.02 when comfortably under, scale clamped [0.65, 1.0].
// Integration point: renderer.setPixelRatio(scale * devicePixelRatio) or
// offscreen target resize; apply() below shows the pixel-ratio route.

export class DynamicResolutionGovernor {
  constructor({ targetMs = 16.6, min = 0.65, max = 1.0, initial = 1.0,
                emaAlpha = 0.1, cooldownFrames = 30 } = {}) {
    this.targetMs = targetMs;
    this.min = min;
    this.max = max;
    this.scale = Math.min(max, Math.max(min, initial));
    this.emaAlpha = emaAlpha;
    this.cooldownFrames = cooldownFrames;
    this.emaMs = null;
    this.framesSinceChange = cooldownFrames;
    this.history = [];
  }

  // Feed one rendered frame's GPU+CPU frame time; returns current scale.
  update(frameMs) {
    this.emaMs = this.emaMs === null
      ? frameMs
      : this.emaMs + this.emaAlpha * (frameMs - this.emaMs);
    this.framesSinceChange += 1;
    let changed = null;
    if (this.framesSinceChange >= this.cooldownFrames) {
      if (this.emaMs > this.targetMs * 1.05 && this.scale > this.min) {
        this.scale = Math.max(this.min, +(this.scale - 0.05).toFixed(2));
        changed = 'down';
      } else if (this.emaMs < this.targetMs * 0.85 && this.scale < this.max) {
        this.scale = Math.min(this.max, +(this.scale + 0.02).toFixed(2));
        changed = 'up';
      }
      if (changed) {
        this.framesSinceChange = 0;
        this.history.push({ emaMs: +this.emaMs.toFixed(2), scale: this.scale, changed });
      }
    }
    return { scale: this.scale, emaMs: this.emaMs, changed };
  }

  apply(renderer) {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    renderer.setPixelRatio(dpr * this.scale);
    return dpr * this.scale;
  }
}
