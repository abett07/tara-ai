//! Inert styling ranges over one exact UTF-8 text snapshot. No markup parser.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSpan {
    pub start: usize,
    /// Exclusive UTF-8 byte offset.
    pub end: usize,
    pub style: TextStyle,
}

pub fn validate_spans(text: &str, spans: &[TextSpan]) -> Result<(), &'static str> {
    if text.len() > 64 * 1024 || spans.len() > 256 {
        return Err("rich text exceeds bounds");
    }
    let mut previous = 0;
    for span in spans {
        if span.start < previous
            || span.start >= span.end
            || text.get(span.start..span.end).is_none()
        {
            return Err("invalid, unordered, or overlapping UTF-8 range");
        }
        previous = span.end;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn span(start: usize, end: usize) -> TextSpan {
        TextSpan {
            start,
            end,
            style: TextStyle {
                bold: true,
                italic: true,
                underline: false,
            },
        }
    }
    #[test]
    fn accepts_adjacent_or_disjoint_exact_unicode_ranges() {
        assert_eq!(
            validate_spans("é🌍<p>", &[span(0, 2), span(2, 6), span(7, 8)]),
            Ok(())
        );
        assert_eq!(validate_spans("", &[]), Ok(()));
    }
    #[test]
    fn rejects_split_scalar_overlap_and_invalid_lengths() {
        let input = "é🌍<p>";
        for spans in [
            &[span(1, 2)][..],
            &[span(2, 4)],
            &[span(0, 6), span(2, 6)],
            &[span(2, 6), span(0, 2)],
            &[span(2, 2)],
            &[span(6, usize::MAX)],
            &[span(0, 2); 257],
        ] {
            assert!(validate_spans(input, spans).is_err());
        }
        assert!(validate_spans(&"a".repeat(65537), &[]).is_err());
    }
}
