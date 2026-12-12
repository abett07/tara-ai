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
