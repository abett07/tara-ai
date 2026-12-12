//! Maps a point to a centered contain-fit image. No input is sent anywhere.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImagePixel {
    pub x: u32,
    pub y: u32,
}

/// Right and bottom image edges are exclusive. Letterbox areas are not mapped.
pub fn image_pixel(
    viewport: Viewport,
    image_width: u32,
    image_height: u32,
    pointer_x: f64,
    pointer_y: f64,
) -> Option<ImagePixel> {
    let Viewport {
        left,
        top,
        width,
        height,
    } = viewport;
    if ![left, top, width, height, pointer_x, pointer_y]
        .into_iter()
        .all(f64::is_finite)
        || width <= 0.0
        || height <= 0.0
        || image_width == 0
        || image_height == 0
    {
        return None;
    }
    let w = f64::from(image_width);
    let h = f64::from(image_height);
    let scale = (width / w).min(height / h);
    let fitted_w = (scale * w).min(width);
    let fitted_h = (scale * h).min(height);
    if fitted_w <= 0.0 || fitted_h <= 0.0 {
        return None;
    }
    let x = (pointer_x - left) - (width - fitted_w) / 2.0;
    let y = (pointer_y - top) - (height - fitted_h) / 2.0;
    if !(0.0..fitted_w).contains(&x) || !(0.0..fitted_h).contains(&y) {
        return None;
    }
    // Clamp roundoff only after the point passed the half-open image bounds.
    Some(ImagePixel {
        x: (((x / fitted_w) * w).floor() as u32).min(image_width - 1),
        y: (((y / fitted_h) * h).floor() as u32).min(image_height - 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOX: Viewport = Viewport {
        left: 10.0,
        top: 20.0,
        width: 200.0,
        height: 200.0,
    };

    #[test]
    fn maps_centered_image_and_rejects_letterbox_and_edges() {
        assert_eq!(
            image_pixel(BOX, 100, 50, 10.0, 70.0),
            Some(ImagePixel { x: 0, y: 0 })
        );
        assert_eq!(
            image_pixel(BOX, 100, 50, 209.999, 169.999),
            Some(ImagePixel { x: 99, y: 49 })
        );
        for (x, y) in [(10.0, 69.9), (10.0, 170.0), (210.0, 80.0), (9.0, 80.0)] {
            assert_eq!(image_pixel(BOX, 100, 50, x, y), None);
        }
        assert_eq!(
            image_pixel(BOX, 50, 100, 60.0, 20.0),
            Some(ImagePixel { x: 0, y: 0 })
        );
    }

    #[test]
    fn rejects_invalid_geometry_and_nonfinite_input() {
        assert_eq!(image_pixel(BOX, 0, 100, 90.0, 90.0), None);
        assert_eq!(image_pixel(BOX, 100, 100, f64::NAN, 90.0), None);
        assert_eq!(
            image_pixel(Viewport { width: -1.0, ..BOX }, 100, 100, 9.0, 9.0),
            None
        );
        assert_eq!(
            image_pixel(
                Viewport {
                    top: f64::INFINITY,
                    ..BOX
                },
                100,
                100,
                90.0,
                90.0
            ),
            None
        );
    }
}
