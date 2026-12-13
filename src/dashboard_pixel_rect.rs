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

#[derive(Clone, Debug, PartialEq)]
pub struct ResponsiveLayout {
    pub rects: Vec<PixelRect>,
    pub width: f64,
    /// Scrollable content height, not the viewport height.
    pub height: f64,
    pub stacked: bool,
}

/// Viewport-only adaptation; never save reflowed geometry. Keep visual reading
/// order and identities at every width. A card needs 160px width and 64px height;
/// when the saved grid cannot supply that, use a full-width vertical stack.
/// Widths below 160px fail explicitly rather than clip interactive controls.
pub fn responsive_rects(
    row_count: usize,
    grid: PixelGrid,
    widgets: &[WidgetRect],
) -> Result<ResponsiveLayout, &'static str> {
    if !(160.0..=100_000.0).contains(&grid.width)
        || !(64.0..=100_000.0).contains(&grid.row_height)
        || !(0.0..=64.0).contains(&grid.gap)
    {
        return Err("invalid responsive metrics");
    }
    let layout = validate_layout(row_count, widgets)?;
    let wide = pixel_rects(row_count, grid, &layout);
    if let Ok(rects) = wide {
        if rects.iter().all(|r| r.width >= 160.0 && r.height >= 64.0) {
            let height = rects.iter().map(|r| r.y + r.height).fold(0.0, f64::max);
            return Ok(ResponsiveLayout {
                rects,
                width: grid.width,
                height,
                stacked: false,
            });
        }
    }
    let mut y = 0.0;
    let mut rects = Vec::new();
    for r in layout {
        let height = r.height as f64 * grid.row_height + (r.height - 1) as f64 * grid.gap;
        rects.push(PixelRect {
            id: r.id,
            x: 0.0,
            y,
            width: grid.width,
            height,
        });
        y += height + grid.gap;
    }
    let height = rects.last().map_or(0.0, |r| r.y + r.height);
    Ok(ResponsiveLayout {
        rects,
        width: grid.width,
        height,
        stacked: true,
    })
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
    fn responsive_reflows_without_overlap_clipping_or_mutating_saved_geometry() {
        let saved = [
            WidgetRect {
                id: 2,
                row: 3,
                column: 0,
                width: 12,
                height: 2,
            },
            WidgetRect {
                id: 1,
                row: 0,
                column: 0,
                width: 6,
                height: 3,
            },
            WidgetRect {
                id: 3,
                row: 0,
                column: 6,
                width: 6,
                height: 3,
            },
        ];
        for width in [160.0, 240.0, 320.0, 480.0, 800.0, 1440.0] {
            let grid = PixelGrid {
                width,
                row_height: 64.0,
                gap: 8.0,
            };
            let out = responsive_rects(60, grid, &saved).unwrap();
            assert_eq!(
                out.rects.iter().map(|r| r.id).collect::<Vec<_>>(),
                vec![1, 3, 2]
            );
            assert_eq!(out.width, width);
            assert_eq!(out.stacked, width < 328.0);
            for r in &out.rects {
                assert!(r.x >= 0.0 && r.y >= 0.0 && r.width >= 160.0 && r.height >= 64.0);
                assert!(r.x + r.width <= width + 1e-9);
                assert!(r.y + r.height <= out.height);
                assert!([r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite()));
            }
            for (i, a) in out.rects.iter().enumerate() {
                for b in &out.rects[i + 1..] {
                    assert!(
                        a.x + a.width <= b.x
                            || b.x + b.width <= a.x
                            || a.y + a.height <= b.y
                            || b.y + b.height <= a.y
                    );
                }
            }
        }
        assert_eq!(saved[0].id, 2);
        assert_eq!(saved[1].width, 6);
    }

    #[test]
    fn responsive_rejects_bad_metrics_inventory_and_geometry_even_when_stacking() {
        let grid = PixelGrid {
            width: 240.0,
            row_height: 64.0,
            gap: 8.0,
        };
        for bad in [
            PixelGrid {
                width: f64::NAN,
                ..grid
            },
            PixelGrid {
                width: 159.0,
                ..grid
            },
            PixelGrid {
                row_height: 63.0,
                ..grid
            },
            PixelGrid {
                gap: f64::INFINITY,
                ..grid
            },
        ] {
            assert!(responsive_rects(60, bad, &[W]).is_err());
        }
        for bad in [
            vec![W, W],
            vec![WidgetRect { row: 60, ..W }],
            vec![WidgetRect {
                column: usize::MAX,
                ..W
            }],
        ] {
            assert!(responsive_rects(60, grid, &bad).is_err());
        }
        assert_eq!(responsive_rects(60, grid, &[]).unwrap().height, 0.0);
    }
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
