//! Validates an inert browser-input descriptor; never dispatches or grants input.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationKey {
    Tab,
    Enter,
    Escape,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Backspace,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEvent {
    Click { x: f64, y: f64, button: MouseButton },
    Scroll { x: f64, y: f64, delta_y: i32 },
    Key(NavigationKey),
}

/// Points are viewport-relative and half-open. Scroll is vertical, ±600 units
/// per descriptor, excluding zero. Arbitrary keys and text are not representable.
/// This legacy geometry check is NOT an agent action approval. Automated input
/// must use the semantic fixture contract in `browser_reviewed_actions`.
pub fn validate_input(viewport: Viewport, event: InputEvent) -> Result<(), &'static str> {
    if !(1..=1920).contains(&viewport.width) || !(1..=1080).contains(&viewport.height) {
        return Err("viewport dimensions outside bounds");
    }
    let (x, y) = match event {
        InputEvent::Click {
            x,
            y,
            button: MouseButton::Left,
        } => (x, y),
        InputEvent::Click { .. } => return Err("only left click is allowed"),
        InputEvent::Scroll { x, y, delta_y } if (-600..=600).contains(&delta_y) && delta_y != 0 => {
            (x, y)
        }
        InputEvent::Scroll { .. } => return Err("scroll delta outside bounds"),
        InputEvent::Key(_) => return Ok(()),
    };
    if !(0.0..f64::from(viewport.width)).contains(&x)
        || !(0.0..f64::from(viewport.height)).contains(&y)
    {
        return Err("pointer is nonfinite or outside viewport");
    }
    Ok(())
}

/// Stable IDs in an independently verified synthetic document manifest. These
/// are not CSS selectors, arbitrary DOM IDs, URLs or model-supplied coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixtureTarget {
    Name,
    Experience,
    Reviewed,
    ValidateButton,
    InertButton,
    ScrollArea,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetBounds {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixtureElement {
    pub target: FixtureTarget,
    pub bounds: TargetBounds,
    pub visible: bool,
    pub enabled: bool,
}

/// Deliberately closed synthetic values. Raw user text, passwords, payment
/// details, submit/navigation keys and external destinations cannot be encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixtureValue {
    SyntheticName,
    ThreeYears,
    Checked(bool),
}

impl FixtureValue {
    pub fn text(self) -> Option<&'static str> {
        match self {
            Self::SyntheticName => Some("Synthetic Candidate"),
            Self::ThreeYears => Some("three"),
            Self::Checked(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureField {
    pub target: FixtureTarget,
    pub value: FixtureValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FixtureAction {
    Click {
        target: FixtureTarget,
    },
    Type {
        target: FixtureTarget,
        value: FixtureValue,
    },
    Scroll {
        target: FixtureTarget,
        delta_y: i32,
    },
    /// Sets fields only: no submit, implicit click, script or navigation.
    FillForm {
        fields: Vec<FixtureField>,
    },
}

/// Validate the complete authoritative target manifest, then resolve every
/// reviewed semantic target exactly once. Caller must verify the fixture schema
/// (including field kinds, no links/submits, CSP and form-action denial) against
/// the actual document; a declared enum is not evidence of its DOM semantics.
pub fn validate_fixture_action(
    viewport: Viewport,
    elements: &[FixtureElement],
    action: &FixtureAction,
) -> Result<(), &'static str> {
    validate_input(viewport, InputEvent::Key(NavigationKey::Escape))?;
    if elements.is_empty() || elements.len() > 6 {
        return Err("invalid fixture manifest size");
    }
    for (i, element) in elements.iter().enumerate() {
        let b = element.bounds;
        if elements[..i].iter().any(|e| e.target == element.target)
            || b.width == 0
            || b.height == 0
            || b.x.checked_add(b.width).is_none_or(|v| v > viewport.width)
            || b.y
                .checked_add(b.height)
                .is_none_or(|v| v > viewport.height)
        {
            return Err("ambiguous or unbounded fixture target");
        }
    }
    let resolve = |target| {
        if elements
            .iter()
            .any(|e| e.target == target && e.visible && e.enabled)
        {
            Ok(())
        } else {
            Err("target absent, hidden or disabled")
        }
    };
    let field = |target, value| {
        if !matches!(
            (target, value),
            (FixtureTarget::Name, FixtureValue::SyntheticName)
                | (FixtureTarget::Experience, FixtureValue::ThreeYears)
                | (FixtureTarget::Reviewed, FixtureValue::Checked(_))
        ) {
            return Err("unsupported fixture field/value");
        }
        resolve(target)
    };
    match action {
        FixtureAction::Click { target } => {
            if !matches!(
                target,
                FixtureTarget::ValidateButton | FixtureTarget::InertButton
            ) {
                return Err("only inert fixture buttons may be clicked");
            }
            resolve(*target)
        }
        FixtureAction::Type { target, value } => {
            if *target != FixtureTarget::Name {
                return Err("typing requires synthetic name textbox");
            }
            field(*target, *value)
        }
        FixtureAction::Scroll { target, delta_y } => {
            if *target != FixtureTarget::ScrollArea
                || *delta_y == 0
                || !(-600..=600).contains(delta_y)
            {
                return Err("invalid bounded fixture scroll");
            }
            resolve(*target)
        }
        FixtureAction::FillForm { fields } => {
            if fields.is_empty() || fields.len() > 3 {
                return Err("invalid fixture field count");
            }
            for (i, f) in fields.iter().enumerate() {
                if fields[..i].iter().any(|prior| prior.target == f.target) {
                    return Err("duplicate fixture field");
                }
                field(f.target, f.value)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const VIEW: Viewport = Viewport {
        width: 640,
        height: 360,
    };

    #[test]
    fn accepts_only_allowed_actions_in_explicit_bounds() {
        assert_eq!(
            validate_input(
                VIEW,
                InputEvent::Click {
                    x: 0.0,
                    y: 359.9,
                    button: MouseButton::Left
                }
            ),
            Ok(())
        );
        for delta_y in [-600, -1, 1, 600] {
            assert_eq!(
                validate_input(
                    VIEW,
                    InputEvent::Scroll {
                        x: 20.0,
                        y: 10.0,
                        delta_y
                    }
                ),
                Ok(())
            );
        }
        use NavigationKey::*;
        for key in [
            Tab, Enter, Escape, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Backspace,
        ] {
            assert_eq!(validate_input(VIEW, InputEvent::Key(key)), Ok(()));
        }
    }

    #[test]
    fn rejects_bad_geometry_buttons_and_scroll() {
        for (x, y) in [
            (640.0, 0.0),
            (0.0, 360.0),
            (-1.0, 0.0),
            (f64::NAN, 0.0),
            (0.0, f64::INFINITY),
        ] {
            assert!(
                validate_input(
                    VIEW,
                    InputEvent::Click {
                        x,
                        y,
                        button: MouseButton::Left
                    }
                )
                .is_err()
            );
        }
        for button in [MouseButton::Middle, MouseButton::Right] {
            assert!(
                validate_input(
                    VIEW,
                    InputEvent::Click {
                        x: 0.0,
                        y: 0.0,
                        button
                    }
                )
                .is_err()
            );
        }
        for delta_y in [i32::MIN, -601, 0, 601] {
            assert!(
                validate_input(
                    VIEW,
                    InputEvent::Scroll {
                        x: 0.0,
                        y: 0.0,
                        delta_y
                    }
                )
                .is_err()
            );
        }
        assert!(
            validate_input(
                Viewport { width: 0, ..VIEW },
                InputEvent::Key(NavigationKey::Tab)
            )
            .is_err()
        );
    }
}
