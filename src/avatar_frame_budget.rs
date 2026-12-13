//! Bounded frame budget for the native CPU-rasterized avatar (Avatar V1).
//!
//! The renderer is a bounded CPU path, not a GPU engine: the honest cap is
//! one frame per [`MIN_FRAME_INTERVAL_MS`] (~12 fps maximum), never 60 fps.
//! This policy decides, from supplied window facts only, whether the avatar
//! may animate, must hold a single static frame, or must pause entirely.
//! It performs no IO and reads no clock; callers supply elapsed time.
//!
//! Wiring status: `poll_avatar` in `app.rs` feeds [`decide`] live
//! window focus (root `El::on_window_focus`; unknown focus maps to
//! visible-unfocused) and drives its ticker interval and frame gate
//! from the decision. Reduced motion reaches the policy through
//! `State::set_reduced_motion`, but Rune exposes no reduced-motion
//! getter to the app yet, and hidden/minimized visibility is likewise
//! not exposed, so those two facts cannot be fed live until the shell
//! surfaces them. No throughput, battery, or physical-device claim is
//! made here.

/// Minimum interval between animated avatar frames while visible and
/// focused. 1000 / 83 = 12, so the cap is ~12 fps, not a measured rate.
pub(crate) const MIN_FRAME_INTERVAL_MS: u64 = 83;
/// Interval while visible but unfocused: animation continues at a reduced
/// rate instead of competing with the focused window.
pub(crate) const UNFOCUSED_FRAME_INTERVAL_MS: u64 = 250;
/// Hard ceiling for any computed interval; a frame is never scheduled
/// further out than this while animating.
pub(crate) const MAX_FRAME_INTERVAL_MS: u64 = 1_000;
/// Surfaces larger than this (studio preview is 224px, live is 128px) cost
/// roughly quadratically more CPU raster time, so their interval doubles.
pub(crate) const LARGE_SURFACE_PX: u32 = 256;

/// Window facts supplied by the shell. Unknown visibility must be mapped
/// by the caller to the most restrictive state it cannot rule out; this
/// policy never assumes a hidden window is visible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Visibility {
    VisibleFocused,
    VisibleUnfocused,
    Hidden,
    Minimized,
}

/// Everything the policy needs for one decision. `surface_px` is the
/// square render size in pixels; 0 means no surface exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameRequest {
    pub(crate) visibility: Visibility,
    pub(crate) animating: bool,
    pub(crate) reduced_motion: bool,
    pub(crate) surface_px: u32,
}

/// What the caller may do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameDecision {
    /// Render animated frames no more often than `interval_ms`.
    Animate { interval_ms: u64 },
    /// Render one static frame and hold it (paused animation or
    /// reduced-motion preference). No ticker wakeups.
    Static,
    /// Render nothing and do not wake for the avatar.
    Paused,
}

pub(crate) fn decide(request: FrameRequest) -> FrameDecision {
    if request.surface_px == 0
        || matches!(
            request.visibility,
            Visibility::Hidden | Visibility::Minimized
        )
    {
        return FrameDecision::Paused;
    }
    if !request.animating || request.reduced_motion {
        return FrameDecision::Static;
    }
    let base = match request.visibility {
        Visibility::VisibleFocused => MIN_FRAME_INTERVAL_MS,
        Visibility::VisibleUnfocused => UNFOCUSED_FRAME_INTERVAL_MS,
        Visibility::Hidden | Visibility::Minimized => unreachable!("paused above"),
    };
    let scaled = if request.surface_px > LARGE_SURFACE_PX {
        base.saturating_mul(2)
    } else {
        base
    };
    FrameDecision::Animate {
        interval_ms: scaled.min(MAX_FRAME_INTERVAL_MS),
    }
}

/// Whether a frame may render now. `elapsed_ms` is time since the last
/// rendered frame, or `None` if none has rendered for this selection/pose.
pub(crate) fn frame_due(decision: FrameDecision, elapsed_ms: Option<u64>) -> bool {
    match decision {
        FrameDecision::Animate { interval_ms } => {
            elapsed_ms.is_none_or(|elapsed| elapsed >= interval_ms)
        }
        // Exactly one static frame per selection/pose change.
        FrameDecision::Static => elapsed_ms.is_none(),
        FrameDecision::Paused => false,
    }
}

/// The animation interval for a decision, if it animates at all.
pub(crate) fn interval_ms(decision: FrameDecision) -> Option<u64> {
    match decision {
        FrameDecision::Animate { interval_ms } => Some(interval_ms),
        FrameDecision::Static | FrameDecision::Paused => None,
    }
}

/// Honest upper bound on animated frames per second for an interval.
/// This is a cap derived from the interval, not a measured throughput.
pub(crate) fn max_frames_per_second(interval_ms: u64) -> u64 {
    if interval_ms == 0 {
        return 0;
    }
    1_000 / interval_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(visibility: Visibility) -> FrameRequest {
        FrameRequest {
            visibility,
            animating: true,
            reduced_motion: false,
            surface_px: 128,
        }
    }

    #[test]
    fn visible_focused_uses_honest_cpu_cap() {
        let decision = decide(request(Visibility::VisibleFocused));
        assert_eq!(
            decision,
            FrameDecision::Animate {
                interval_ms: MIN_FRAME_INTERVAL_MS
            }
        );
        assert_eq!(max_frames_per_second(MIN_FRAME_INTERVAL_MS), 12);
    }

    #[test]
    fn visible_unfocused_slows_down() {
        assert_eq!(
            decide(request(Visibility::VisibleUnfocused)),
            FrameDecision::Animate {
                interval_ms: UNFOCUSED_FRAME_INTERVAL_MS
            }
        );
    }

    #[test]
    fn hidden_and_minimized_pause() {
        for visibility in [Visibility::Hidden, Visibility::Minimized] {
            let decision = decide(request(visibility));
            assert_eq!(decision, FrameDecision::Paused);
            assert!(!frame_due(decision, None));
            assert!(!frame_due(decision, Some(60_000)));
            assert_eq!(interval_ms(decision), None);
        }
    }

    #[test]
    fn reduced_motion_and_paused_animation_hold_static_frame() {
        let mut reduced = request(Visibility::VisibleFocused);
        reduced.reduced_motion = true;
        let mut still = request(Visibility::VisibleFocused);
        still.animating = false;
        for req in [reduced, still] {
            let decision = decide(req);
            assert_eq!(decision, FrameDecision::Static);
            assert!(frame_due(decision, None), "one static frame renders");
            assert!(!frame_due(decision, Some(0)), "then it is held");
            assert!(!frame_due(decision, Some(60_000)));
        }
    }

    #[test]
    fn no_surface_pauses_even_when_focused() {
        let mut req = request(Visibility::VisibleFocused);
        req.surface_px = 0;
        assert_eq!(decide(req), FrameDecision::Paused);
    }

    #[test]
    fn large_surface_doubles_interval_within_ceiling() {
        let mut studio = request(Visibility::VisibleFocused);
        studio.surface_px = LARGE_SURFACE_PX + 1;
        assert_eq!(
            decide(studio),
            FrameDecision::Animate {
                interval_ms: MIN_FRAME_INTERVAL_MS * 2
            }
        );
        let mut huge_unfocused = request(Visibility::VisibleUnfocused);
        huge_unfocused.surface_px = u32::MAX;
        let decision = decide(huge_unfocused);
        assert_eq!(
            decision,
            FrameDecision::Animate {
                interval_ms: UNFOCUSED_FRAME_INTERVAL_MS * 2
            }
        );
        assert!(interval_ms(decision).unwrap() <= MAX_FRAME_INTERVAL_MS);
    }

    #[test]
    fn frame_due_respects_interval_boundary() {
        let decision = decide(request(Visibility::VisibleFocused));
        assert!(frame_due(decision, None));
        assert!(!frame_due(decision, Some(MIN_FRAME_INTERVAL_MS - 1)));
        assert!(frame_due(decision, Some(MIN_FRAME_INTERVAL_MS)));
        assert!(frame_due(decision, Some(MIN_FRAME_INTERVAL_MS + 1)));
    }

    #[test]
    fn zero_interval_never_claims_a_rate() {
        assert_eq!(max_frames_per_second(0), 0);
    }
}
