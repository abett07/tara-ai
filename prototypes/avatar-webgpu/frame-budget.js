// Exact port of src/avatar_frame_budget.rs (A1 frame budget) so a WebGPU
// avatar obeys the same honest caps as the native CPU renderer: ~12 fps
// focused, 4 fps unfocused, static on reduced motion, paused when hidden.
// Caps are policy, not measured throughput.

export const MIN_FRAME_INTERVAL_MS = 83;
export const UNFOCUSED_FRAME_INTERVAL_MS = 250;
export const MAX_FRAME_INTERVAL_MS = 1000;
export const LARGE_SURFACE_PX = 256;

// visibility: 'visible-focused' | 'visible-unfocused' | 'hidden' | 'minimized'
// returns { kind: 'animate', intervalMs } | { kind: 'static' } | { kind: 'paused' }
export function decide({ visibility, animating, reducedMotion, surfacePx }) {
  if (surfacePx === 0 || visibility === 'hidden' || visibility === 'minimized') {
    return { kind: 'paused' };
  }
  if (!animating || reducedMotion) {
    return { kind: 'static' };
  }
  const base =
    visibility === 'visible-focused'
      ? MIN_FRAME_INTERVAL_MS
      : UNFOCUSED_FRAME_INTERVAL_MS;
  const scaled = surfacePx > LARGE_SURFACE_PX ? base * 2 : base;
  return { kind: 'animate', intervalMs: Math.min(scaled, MAX_FRAME_INTERVAL_MS) };
}

// elapsedMs: ms since last rendered frame, or null if none rendered yet.
export function frameDue(decision, elapsedMs) {
  if (decision.kind === 'animate') {
    return elapsedMs === null || elapsedMs >= decision.intervalMs;
  }
  if (decision.kind === 'static') {
    return elapsedMs === null;
  }
  return false;
}

export function maxFramesPerSecond(intervalMs) {
  return intervalMs === 0 ? 0 : Math.floor(1000 / intervalMs);
}
