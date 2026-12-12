//! Estimates line counts using supplied scalar widths only. This is not shaping,
//! word wrapping, bidi layout, glyph lookup, or proof of rendered fit.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeasuredText<'a> {
    pub text: &'a str,
    pub scalar_widths: &'a [u32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlideFrame {
    pub width: u32,
    pub height: u32,
    pub title_line_height: u32,
    pub body_line_height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineEstimate {
    pub title_lines: u32,
    pub body_lines: u32,
    pub used_height: u32,
}

pub fn estimate_layout(
    frame: SlideFrame,
    title: MeasuredText<'_>,
    body: MeasuredText<'_>,
) -> Result<LineEstimate, &'static str> {
    if [
        frame.width,
        frame.height,
        frame.title_line_height,
        frame.body_line_height,
    ]
    .iter()
    .any(|v| !(1..=100_000).contains(v))
        || title.text.len() > 512
        || title.text.trim().is_empty()
        || body.text.len() > 16 * 1024
    {
        return Err("invalid frame or text bounds");
    }
    let title_lines = lines(title, frame.width)?;
    let body_lines = lines(body, frame.width)?;
    let used_height = title_lines
        .checked_mul(frame.title_line_height)
        .and_then(|h| h.checked_add(body_lines.checked_mul(frame.body_line_height)?))
        .filter(|&h| h <= frame.height)
        .ok_or("text exceeds frame height")?;
    Ok(LineEstimate {
        title_lines,
        body_lines,
        used_height,
    })
}

fn lines(input: MeasuredText<'_>, width: u32) -> Result<u32, &'static str> {
    if input.scalar_widths.len() > input.text.len() {
        return Err("excess scalar widths");
    }
    let mut widths = input.scalar_widths.iter().copied();
    let mut count = u32::from(!input.text.is_empty());
    let mut used = 0;
    for c in input.text.chars() {
        let w = widths.next().ok_or("missing scalar width")?;
        if c == '\n' && w == 0 {
            count += 1;
            used = 0;
        } else if c.is_control() || w > width {
            return Err("invalid scalar or scalar exceeds frame width");
        } else {
            if w > width - used {
                count += 1;
                used = 0;
            }
            used += w;
        }
    }
    if widths.next().is_some() {
        return Err("excess scalar widths");
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    const F: SlideFrame = SlideFrame {
        width: 6,
        height: 12,
        title_line_height: 3,
        body_line_height: 2,
    };
    fn text<'a>(text: &'a str, scalar_widths: &'a [u32]) -> MeasuredText<'a> {
        MeasuredText {
            text,
            scalar_widths,
        }
    }
    #[test]
    fn wraps_using_explicit_widths_and_honors_hard_breaks() {
        assert_eq!(
            estimate_layout(F, text("é", &[6]), text("AB\nC", &[4, 4, 0, 1])),
            Ok(LineEstimate {
                title_lines: 1,
                body_lines: 3,
                used_height: 9
            })
        );
        assert_eq!(
            estimate_layout(F, text("A", &[3]), text("", &[]))
                .unwrap()
                .body_lines,
            0
        );
    }
    #[test]
    fn rejects_width_count_control_and_frame_overflow() {
        for bad in [
            text("é", &[]),
            text("é", &[1, 2]),
            text("é", &[7]),
            text("\n", &[1]),
        ] {
            assert!(estimate_layout(F, text("A", &[3]), bad).is_err());
        }
        assert!(
            estimate_layout(
                SlideFrame { height: 3, ..F },
                text("A", &[1]),
                text("B", &[1])
            )
            .is_err()
        );
    }
}
