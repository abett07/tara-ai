// SR-140 — Data visualization, charts and reports (standalone slice)
// Pure std, no dependencies. Compile/test: rustc --edition=2021 --test sr140_charts.rs

#[derive(Debug, Clone, PartialEq)]
pub struct DataPoint { pub label: String, pub value: f64 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind { Bar, Line, Pie }

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub title: String,
    pub kind: ChartKind,
    pub points: Vec<DataPoint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReportSummary {
    pub title: String,
    pub count: usize,
    pub total: f64,
    pub min_label: String, pub min_value: f64,
    pub max_label: String, pub max_value: f64,
    pub mean: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartError {
    EmptyTitle,
    EmptyData,
    EmptyLabel,
    NonFiniteValue,
    NegativePieValue,
    ZeroPieTotal,
}

impl Chart {
    pub fn new(title: impl Into<String>, kind: ChartKind, points: Vec<DataPoint>) -> Result<Self, ChartError> {
        let title = title.into();
        if title.trim().is_empty() { return Err(ChartError::EmptyTitle); }
        if points.is_empty() { return Err(ChartError::EmptyData); }
        for p in &points {
            if p.label.trim().is_empty() { return Err(ChartError::EmptyLabel); }
            if !p.value.is_finite() { return Err(ChartError::NonFiniteValue); }
            if kind == ChartKind::Pie && p.value < 0.0 { return Err(ChartError::NegativePieValue); }
        }
        if kind == ChartKind::Pie && points.iter().map(|p| p.value).sum::<f64>() <= 0.0 {
            return Err(ChartError::ZeroPieTotal);
        }
        Ok(Self { title, kind, points })
    }

    /// Aggregate duplicate labels by summing, preserving first-seen order.
    pub fn aggregated(&self) -> Vec<DataPoint> {
        let mut out: Vec<DataPoint> = Vec::new();
        for p in &self.points {
            if let Some(e) = out.iter_mut().find(|e| e.label == p.label) {
                e.value += p.value;
            } else {
                out.push(p.clone());
            }
        }
        out
    }

    /// Sorted copy (descending value, label tie-break) for report tables.
    pub fn ranked(&self) -> Vec<DataPoint> {
        let mut v = self.aggregated();
        v.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap().then(a.label.cmp(&b.label)));
        v
    }

    /// Share of total per aggregated point, in percent (0..=100). Empty if total == 0.
    pub fn shares_percent(&self) -> Vec<(String, f64)> {
        let agg = self.aggregated();
        let total: f64 = agg.iter().map(|p| p.value).sum();
        if total == 0.0 { return Vec::new(); }
        agg.into_iter().map(|p| (p.label, p.value / total * 100.0)).collect()
    }

    pub fn summary(&self) -> ReportSummary {
        let agg = self.aggregated();
        let total: f64 = agg.iter().map(|p| p.value).sum();
        let min = agg.iter().min_by(|a, b| a.value.partial_cmp(&b.value).unwrap()).unwrap();
        let max = agg.iter().max_by(|a, b| a.value.partial_cmp(&b.value).unwrap()).unwrap();
        ReportSummary {
            title: self.title.clone(),
            count: agg.len(),
            total,
            min_label: min.label.clone(), min_value: min.value,
            max_label: max.label.clone(), max_value: max.value,
            mean: total / agg.len() as f64,
        }
    }

    /// Deterministic SVG rendering (bar/line/pie), XML-escaped labels.
    pub fn to_svg(&self, width: u32, height: u32) -> String {
        let agg = self.aggregated();
        let mut s = String::new();
        s.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
            width, height, width, height));
        s.push_str(&format!("<title>{}</title>", esc(&self.title)));
        let palette = ["#4e79a7", "#f28e2b", "#e15759", "#76b7b2", "#59a14f", "#edc948"];
        match self.kind {
            ChartKind::Bar => {
                let max = agg.iter().map(|p| p.value).fold(f64::MIN, f64::max).max(0.0);
                let min = agg.iter().map(|p| p.value).fold(f64::MAX, f64::min).min(0.0);
                let range = (max - min).max(f64::EPSILON);
                let plot_h = (height as f64 - 40.0).max(1.0);
                let zero_y = 20.0 + (max / range) * plot_h;
                let slot = width as f64 / agg.len() as f64;
                for (i, p) in agg.iter().enumerate() {
                    let h = (p.value.abs() / range) * plot_h;
                    let y = if p.value >= 0.0 { zero_y - h } else { zero_y };
                    s.push_str(&format!(
                        "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{}\"><title>{}: {}</title></rect>",
                        i as f64 * slot + slot * 0.1, y, slot * 0.8, h,
                        palette[i % palette.len()], esc(&p.label), p.value));
                }
            }
            ChartKind::Line => {
                let max = agg.iter().map(|p| p.value).fold(f64::MIN, f64::max);
                let min = agg.iter().map(|p| p.value).fold(f64::MAX, f64::min);
                let range = (max - min).max(f64::EPSILON);
                let plot_h = (height as f64 - 40.0).max(1.0);
                let step = if agg.len() > 1 { width as f64 / (agg.len() - 1) as f64 } else { 0.0 };
                let pts: Vec<String> = agg.iter().enumerate().map(|(i, p)| {
                    let x = i as f64 * step;
                    let y = 20.0 + (1.0 - (p.value - min) / range) * plot_h;
                    format!("{:.2},{:.2}", x, y)
                }).collect();
                s.push_str(&format!(
                    "<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"2\" points=\"{}\"/>",
                    palette[0], pts.join(" ")));
                for (i, p) in agg.iter().enumerate() {
                    let x = i as f64 * step;
                    let y = 20.0 + (1.0 - (p.value - min) / range) * plot_h;
                    s.push_str(&format!(
                        "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"3\" fill=\"{}\"><title>{}: {}</title></circle>",
                        x, y, palette[0], esc(&p.label), p.value));
                }
            }
            ChartKind::Pie => {
                let total: f64 = agg.iter().map(|p| p.value).sum();
                let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
                let r = (width.min(height) as f64 / 2.0 - 10.0).max(1.0);
                if agg.len() == 1 {
                    s.push_str(&format!(
                        "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"{}\"><title>{}: {}</title></circle>",
                        cx, cy, r, palette[0], esc(&agg[0].label), agg[0].value));
                } else {
                    let mut angle = -std::f64::consts::FRAC_PI_2;
                    for (i, p) in agg.iter().enumerate() {
                        let sweep = p.value / total * std::f64::consts::TAU;
                        let (x1, y1) = (cx + r * angle.cos(), cy + r * angle.sin());
                        let end = angle + sweep;
                        let (x2, y2) = (cx + r * end.cos(), cy + r * end.sin());
                        let large = if sweep > std::f64::consts::PI { 1 } else { 0 };
                        s.push_str(&format!(
                            "<path d=\"M {:.2} {:.2} L {:.2} {:.2} A {:.2} {:.2} 0 {} 1 {:.2} {:.2} Z\" fill=\"{}\"><title>{}: {}</title></path>",
                            cx, cy, x1, y1, r, r, large, x2, y2,
                            palette[i % palette.len()], esc(&p.label), p.value));
                        angle = end;
                    }
                }
            }
        }
        s.push_str("</svg>");
        s
    }

    /// Plain-text report: summary line + ranked table with shares.
    pub fn to_text_report(&self) -> String {
        let sum = self.summary();
        let shares = self.shares_percent();
        let mut out = format!(
            "{}: {} categories, total {:.2}, mean {:.2}, max {} ({:.2}), min {} ({:.2})\n",
            sum.title, sum.count, sum.total, sum.mean,
            sum.max_label, sum.max_value, sum.min_label, sum.min_value);
        for p in self.ranked() {
            let share = shares.iter().find(|(l, _)| *l == p.label).map(|(_, v)| *v).unwrap_or(0.0);
            out.push_str(&format!("- {}: {:.2} ({:.1}%)\n", p.label, p.value, share));
        }
        out
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
     .replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pts(v: &[(&str, f64)]) -> Vec<DataPoint> {
        v.iter().map(|(l, x)| DataPoint { label: l.to_string(), value: *x }).collect()
    }
    #[test] fn rejects_empty_title_and_data() {
        assert_eq!(Chart::new(" ", ChartKind::Bar, pts(&[("a", 1.0)])), Err(ChartError::EmptyTitle));
        assert_eq!(Chart::new("t", ChartKind::Bar, vec![]), Err(ChartError::EmptyData));
    }
    #[test] fn rejects_bad_values() {
        assert_eq!(Chart::new("t", ChartKind::Bar, pts(&[("", 1.0)])), Err(ChartError::EmptyLabel));
        assert_eq!(Chart::new("t", ChartKind::Bar, pts(&[("a", f64::NAN)])), Err(ChartError::NonFiniteValue));
        assert_eq!(Chart::new("t", ChartKind::Pie, pts(&[("a", -1.0), ("b", 2.0)])), Err(ChartError::NegativePieValue));
        assert_eq!(Chart::new("t", ChartKind::Pie, pts(&[("a", 0.0)])), Err(ChartError::ZeroPieTotal));
    }
    #[test] fn aggregates_duplicates_in_order() {
        let c = Chart::new("t", ChartKind::Bar, pts(&[("a", 1.0), ("b", 2.0), ("a", 3.0)])).unwrap();
        assert_eq!(c.aggregated(), pts(&[("a", 4.0), ("b", 2.0)]));
    }
    #[test] fn ranked_desc_with_tiebreak() {
        let c = Chart::new("t", ChartKind::Bar, pts(&[("b", 2.0), ("a", 2.0), ("c", 5.0)])).unwrap();
        let labels: Vec<_> = c.ranked().iter().map(|p| p.label.clone()).collect();
        assert_eq!(labels, vec!["c", "a", "b"]);
    }
    #[test] fn shares_sum_to_100() {
        let c = Chart::new("t", ChartKind::Pie, pts(&[("a", 1.0), ("b", 3.0)])).unwrap();
        let s = c.shares_percent();
        assert!((s.iter().map(|(_, v)| v).sum::<f64>() - 100.0).abs() < 1e-9);
        assert_eq!(s[0].1, 25.0);
    }
    #[test] fn summary_correct() {
        let c = Chart::new("Sales", ChartKind::Bar, pts(&[("a", 10.0), ("b", 30.0)])).unwrap();
        let s = c.summary();
        assert_eq!((s.count, s.total, s.mean), (2, 40.0, 20.0));
        assert_eq!((s.max_label.as_str(), s.min_label.as_str()), ("b", "a"));
    }
    #[test] fn bar_svg_has_rect_per_category_and_escapes() {
        let c = Chart::new("A<B", ChartKind::Bar, pts(&[("x&y", 1.0), ("z", -2.0)])).unwrap();
        let svg = c.to_svg(400, 300);
        assert_eq!(svg.matches("<rect").count(), 2);
        assert!(svg.contains("A&lt;B") && svg.contains("x&amp;y"));
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
    }
    #[test] fn line_svg_points_and_circles() {
        let c = Chart::new("t", ChartKind::Line, pts(&[("a", 1.0), ("b", 3.0), ("c", 2.0)])).unwrap();
        let svg = c.to_svg(400, 300);
        assert!(svg.contains("<polyline"));
        assert_eq!(svg.matches("<circle").count(), 3);
    }
    #[test] fn pie_svg_slices_and_single() {
        let c = Chart::new("t", ChartKind::Pie, pts(&[("a", 1.0), ("b", 1.0), ("c", 2.0)])).unwrap();
        assert_eq!(c.to_svg(300, 300).matches("<path").count(), 3);
        let one = Chart::new("t", ChartKind::Pie, pts(&[("a", 5.0)])).unwrap();
        assert!(one.to_svg(300, 300).contains("<circle"));
    }
    #[test] fn text_report_contains_ranked_rows() {
        let c = Chart::new("Sales", ChartKind::Bar, pts(&[("a", 10.0), ("b", 30.0)])).unwrap();
        let r = c.to_text_report();
        assert!(r.contains("Sales: 2 categories, total 40.00"));
        assert!(r.find("- b: 30.00 (75.0%)").unwrap() < r.find("- a: 10.00 (25.0%)").unwrap());
    }
}
