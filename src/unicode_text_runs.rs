//! Splits exact UTF-8 text by caller-supplied per-scalar font coverage.
//! No font discovery, shaping, grapheme clustering, bidi processing or render guarantee.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontCoverage<'a> {
    pub font_id: i64,
    pub ranges: &'a [(char, char)],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontRun<'a> {
    pub byte_start: usize,
    pub text: &'a str,
    pub font_id: Option<i64>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct FontRuns<'a> {
    pub runs: Vec<FontRun<'a>>,
    pub unsupported_scalars: usize,
}

/// First supplied font covering a scalar wins. None means no supplied coverage,
/// not a missing font file or a determination about a grapheme's rendering.
pub fn split_runs<'a>(
    text: &'a str,
    fonts: &[FontCoverage<'_>],
) -> Result<FontRuns<'a>, &'static str> {
    if text.len() > 16 * 1024 || fonts.len() > 16 {
        return Err("font input exceeds bounds");
    }
    let mut ids = BTreeSet::new();
    for font in fonts {
        if font.font_id <= 0
            || !ids.insert(font.font_id)
            || font.ranges.len() > 128
            || font.ranges.iter().any(|&(lo, hi)| lo > hi)
            || font.ranges.windows(2).any(|r| r[0].1 >= r[1].0)
        {
            return Err("invalid coverage ranges or font identity");
        }
    }
    let mut runs = Vec::new();
    let mut prior = None;
    let mut start = 0;
    let mut unsupported_scalars = 0;
    for (offset, c) in text.char_indices() {
        let font = fonts
            .iter()
            .find(|f| {
                let at = f.ranges.partition_point(|&(lo, _)| lo <= c);
                at != 0 && c <= f.ranges[at - 1].1
            })
            .map(|f| f.font_id);
        if font.is_none() {
            unsupported_scalars += 1;
        }
        if offset != 0 && prior != font {
            runs.push(FontRun {
                byte_start: start,
                text: &text[start..offset],
                font_id: prior,
            });
            start = offset;
        }
        prior = font;
    }
    if !text.is_empty() {
        runs.push(FontRun {
            byte_start: start,
            text: &text[start..],
            font_id: prior,
        });
    }
    Ok(FontRuns {
        runs,
        unsupported_scalars,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const LATIN: FontCoverage<'_> = FontCoverage {
        font_id: 1,
        ranges: &[('a', 'z'), ('é', 'é')],
    };
    #[test]
    fn preserves_every_byte_and_reports_uncovered_scalars() {
        let emoji = FontCoverage {
            font_id: 2,
            ranges: &[('é', 'é'), ('🌍', '🌍')],
        };
        let result = split_runs("aé🌍éक", &[LATIN, emoji]).unwrap();
        assert_eq!(
            result
                .runs
                .iter()
                .map(|r| (r.byte_start, r.text, r.font_id))
                .collect::<Vec<_>>(),
            [
                (0, "aé", Some(1)),
                (3, "🌍", Some(2)),
                (7, "e", Some(1)),
                (8, "́क", None)
            ]
        );
        assert_eq!(result.unsupported_scalars, 2);
        assert_eq!(split_runs("", &[]).unwrap().runs, []);
    }
    #[test]
    fn rejects_malformed_coverage_instead_of_guessing() {
        assert!(split_runs("b", &[LATIN, LATIN]).is_err());
        for ranges in [
            &[('z', 'a')][..],
            &[('a', 'f'), ('f', 'z')],
            &[('z', 'z'), ('a', 'a')],
        ] {
            assert!(split_runs("b", &[FontCoverage { ranges, ..LATIN }]).is_err());
        }
        assert!(split_runs(&"x".repeat(16385), &[]).is_err());
    }
}
