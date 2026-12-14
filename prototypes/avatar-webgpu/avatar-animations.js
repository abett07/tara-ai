// Shared avatar animation contract (Agent4, 2026-12-14).
//
// Single source for the web prototype; mirrored by the GLB generator
// (scripts/build-avatar-pack.py, which also stamps these values into each
// clip's glTF `extras`) and the native sampler (src/avatar3d.rs).
// Clip names and morph order are the cross-runtime contract:
//   clips:  idle / talking / happy / thinking
//   morphs: blink / mouthOpen / smile
// Clips are eased analytic curves sampled densely into LINEAR glTF keys
// (idle bob/sway/blink, talking syllable mouth pulses, happy hop/squash,
// thinking tilt/gaze), so no runtime needs CUBICSPLINE support.

export const POSES = ['idle', 'talking', 'happy', 'thinking'];
export const MORPHS = ['blink', 'mouthOpen', 'smile'];

// Loop durations in seconds, as authored in the GLB pack.
export const CLIP_DURATIONS = {
  idle: 3.6,
  talking: 0.9,
  happy: 1.2,
  thinking: 2.8,
};

// Pose-to-pose crossfade. Three.js fadeIn/fadeOut and the native
// render_transition blend both use exactly this window.
export const CROSSFADE_MS = 280;
export const CROSSFADE_SECONDS = CROSSFADE_MS / 1000;

// Reduced-motion freeze frame per pose (seconds into the clip): a
// representative still — idle mid-breath eyes open, talking first syllable
// peak, happy hop apex with smile, thinking full tilt/gaze before its blink.
export const FROZEN_TIMES = {
  idle: 0.9,
  talking: 0.09,
  happy: 0.3,
  thinking: 1.26,
};

export function isPose(name) {
  return POSES.includes(name);
}

// Eased crossfade weight for `elapsedMs` since the pose switch:
// smoothstep 0 -> 1 across CROSSFADE_MS, clamped outside the window.
export function crossfadeWeight(elapsedMs) {
  const t = Math.min(1, Math.max(0, elapsedMs / CROSSFADE_MS));
  return t * t * (3 - 2 * t);
}
