//! Maps validated logical rectangles to finite pixel rectangles; no UI effects.

use crate::dashboard_grid_layout::{WidgetRect, validate_layout};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelGrid {
    pub width: f64,
    pub row_height: f64,
    pub gap: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Each logical column and row must provide at least 8 pixels of content area.
pub fn pixel_rects(
    row_count: usize,
    grid: PixelGrid,
    widgets: &[WidgetRect],
) -> Result<Vec<PixelRect>, &'static str> {
    if ![grid.width, grid.row_height, grid.gap]
        .into_iter()
        .all(|x| (0.0..=100_000.0).contains(&x))
    {
        return Err("invalid pixel metrics");
    }
    let column = (grid.width - 11.0 * grid.gap) / 12.0;
    if column < 8.0 || grid.row_height < 8.0 {
        return Err("grid below minimum display size");
    }
    let layout = validate_layout(row_count, widgets)?;
    let (x_step, y_step) = (column + grid.gap, grid.row_height + grid.gap);
    Ok(layout
        .into_iter()
        .map(|r| {
            let x = r.column as f64 * x_step;
            let y = r.row as f64 * y_step;
            let right = (r.column + r.width) as f64 * x_step - grid.gap;
            let bottom = (r.row + r.height) as f64 * y_step - grid.gap;
            PixelRect {
                id: r.id,
                x,
                y,
                width: right - x,
                height: bottom - y,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const GRID: PixelGrid = PixelGrid {
        width: 262.0,
        row_height: 10.0,
        gap: 2.0,
    };
    const W: WidgetRect = WidgetRect {
        id: 1,
        row: 1,
        column: 1,
        width: 2,
        height: 2,
    };
    #[test]
    fn accounts_for_internal_and_external_gaps_and_preserves_order() {
        let b = WidgetRect {
            id: 2,
            column: 3,
            ..W
        };
        let out = pixel_rects(4, GRID, &[b, W]).unwrap();
        assert_eq!(
            out[0],
            PixelRect {
                id: 1,
                x: 22.0,
                y: 12.0,
                width: 42.0,
                height: 22.0
            }
        );
        assert_eq!(out[1].x - (out[0].x + out[0].width), 2.0);
    }
    #[test]
    fn rejects_nonfinite_negative_small_and_overlapping_inputs() {
        for grid in [
            PixelGrid {
                width: f64::NAN,
                ..GRID
            },
            PixelGrid { gap: -1.0, ..GRID },
            PixelGrid {
                row_height: 7.0,
                ..GRID
            },
            PixelGrid {
                width: 50.0,
                ..GRID
            },
        ] {
            assert!(pixel_rects(4, grid, &[W]).is_err());
        }
        assert!(
            pixel_rects(
                4,
                GRID,
                &[
                    W,
                    WidgetRect {
                        id: 2,
                        column: 2,
                        ..W
                    }
                ]
            )
            .is_err()
        );
        assert!(pixel_rects(2, GRID, &[W]).is_err());
    }
}
