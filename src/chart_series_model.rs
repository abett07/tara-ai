//! Typed chart input only. Validation preserves input order and missing data.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Line,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartPoint<'a> {
    pub id: i64,
    pub label: &'a str,
    pub value: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartSeries<'a> {
    pub kind: ChartKind,
    pub title: &'a str,
    pub units: &'a str,
    pub points: &'a [ChartPoint<'a>],
}

pub fn validate_series(series: ChartSeries<'_>) -> Result<(), &'static str> {
    let valid =
        |s: &str, cap| s.len() <= cap && !s.trim().is_empty() && !s.chars().any(char::is_control);
    if series.points.len() > 100 || !valid(series.title, 160) || !valid(series.units, 32) {
        return Err("invalid chart metadata or size");
    }
    let mut ids = BTreeSet::new();
    for p in series.points {
        if p.id <= 0
            || !ids.insert(p.id)
            || !valid(p.label, 80)
            || p.value.is_some_and(|n| !n.is_finite())
        {
            return Err("invalid point ID, label or value");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const POINT: ChartPoint<'_> = ChartPoint {
        id: 4,
        label: "Été",
        value: None,
    };
    const SERIES: ChartSeries<'_> = ChartSeries {
        kind: ChartKind::Line,
        title: "Observed values",
        units: "count",
        points: &[POINT],
    };
    #[test]
    fn accepts_missing_zero_and_unordered_ids_without_mutating_input() {
        let points = [
            POINT,
            ChartPoint {
                id: 2,
                value: Some(0.0),
                ..POINT
            },
        ];
        let chart = ChartSeries {
            kind: ChartKind::Bar,
            points: &points,
            ..SERIES
        };
        assert_eq!(validate_series(chart), Ok(()));
        assert_eq!(chart.points[0].value, None);
        assert_eq!(chart.points[1].value, Some(0.0));
    }
    #[test]
    fn rejects_malformed_and_duplicate_points_and_metadata() {
        for points in [
            &[POINT; 101][..],
            &[POINT, POINT],
            &[ChartPoint { id: 0, ..POINT }],
            &[ChartPoint {
                label: "\tu",
                ..POINT
            }],
            &[ChartPoint {
                value: Some(f64::NAN),
                ..POINT
            }],
            &[ChartPoint {
                value: Some(f64::INFINITY),
                ..POINT
            }],
        ] {
            assert!(validate_series(ChartSeries { points, ..SERIES }).is_err());
        }
        assert!(
            validate_series(ChartSeries {
                units: " ",
                ..SERIES
            })
            .is_err()
        );
    }
}
