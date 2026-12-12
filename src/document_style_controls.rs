//! Fixed style presets. They do not load fonts or interpret markup.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Normal,
    Semibold,
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub points: u8,
    pub weight: Weight,
    pub space_before_pt: u8,
    pub space_after_pt: u8,
    pub line_height_percent: u8,
}

pub fn style_controls(name: &str) -> Option<Style> {
    use Weight::*;
    let (points, weight, space_before_pt, space_after_pt, line_height_percent) = match name {
        "title" => (24, Bold, 0, 12, 120),
        "heading" => (16, Semibold, 12, 6, 125),
        "body" => (11, Normal, 0, 6, 140),
        "caption" => (9, Normal, 4, 4, 130),
        "table_header" => (10, Semibold, 3, 3, 125),
        _ => return None,
    };
    Some(Style {
        points,
        weight,
        space_before_pt,
        space_after_pt,
        line_height_percent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_have_bounded_size_spacing_and_weight() {
        for name in ["title", "heading", "body", "caption", "table_header"] {
            let s = style_controls(name).unwrap();
            assert!((9..=24).contains(&s.points));
            assert!(s.space_before_pt <= 12 && s.space_after_pt <= 12);
            assert!((100..=150).contains(&s.line_height_percent));
        }
        assert_eq!(style_controls("title").unwrap().weight, Weight::Bold);
    }
    #[test]
    fn matches_only_the_exact_named_presets() {
        for value in ["Title", " body ", "<style>", "font-size:99pt", ""] {
            assert_eq!(style_controls(value), None);
        }
    }
}
