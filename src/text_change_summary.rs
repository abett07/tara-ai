//! Describes one changed middle span in two bounded UTF-8 strings.

const MAX_TEXT_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextChangeSummary {
    pub common_leading_lines: usize,
    pub common_trailing_lines: usize,
    pub removed_middle_lines: usize,
    pub added_middle_lines: usize,
    pub unchanged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextTooLong;

/// Lines include their LF terminator, if present. An empty string has zero lines.
/// Thus a changed final newline or a changed CRLF is visible, not normalized away.
/// Equal text counts all lines in the prefix and none in the suffix.
pub fn summarize_text_change(before: &str, after: &str) -> Result<TextChangeSummary, TextTooLong> {
    if before.len() > MAX_TEXT_BYTES || after.len() > MAX_TEXT_BYTES {
        return Err(TextTooLong);
    }

    let before_lines: Vec<_> = before.split_inclusive('\n').collect();
    let after_lines: Vec<_> = after.split_inclusive('\n').collect();
    let leading = before_lines
        .iter()
        .zip(&after_lines)
        .take_while(|(a, b)| a == b)
        .count();
    let trailing = before_lines[leading..]
        .iter()
        .rev()
        .zip(after_lines[leading..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();

    Ok(TextChangeSummary {
        common_leading_lines: leading,
        common_trailing_lines: trailing,
        removed_middle_lines: before_lines.len() - leading - trailing,
        added_middle_lines: after_lines.len() - leading - trailing,
        unchanged: before == after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(before: &str, after: &str) -> (usize, usize, usize, usize, bool) {
        let s = summarize_text_change(before, after).unwrap();
        (
            s.common_leading_lines,
            s.common_trailing_lines,
            s.removed_middle_lines,
            s.added_middle_lines,
            s.unchanged,
        )
    }

    #[test]
    fn counts_a_unicode_edit_and_never_overlaps() {
        assert_eq!(
            summary("頭\ncafé\n尾\n", "頭\ncafé\n🗂\n尾\n"),
            (1, 1, 1, 2, false)
        );
        assert_eq!(summary("x\nx\n", "x\n"), (1, 0, 1, 0, false));
        assert_eq!(summary("x\n", "x\nx\n"), (1, 0, 0, 1, false));
    }

    #[test]
    fn recognizes_identical_and_empty_inputs_and_line_terminators() {
        assert_eq!(summary("", ""), (0, 0, 0, 0, true));
        assert_eq!(summary("a\nb\n", "a\nb\n"), (2, 0, 0, 0, true));
        assert_eq!(summary("", "🗂\n"), (0, 0, 0, 1, false));
        assert_eq!(summary("a", "a\n"), (0, 0, 1, 1, false));
        assert_eq!(summary("a\r\n", "a\n"), (0, 0, 1, 1, false));
    }

    #[test]
    fn bounds_both_inputs_in_bytes() {
        let maximum = "🗂".repeat(16_384);
        assert_eq!(summary(&maximum, &maximum), (1, 0, 0, 0, true));
        let oversized = format!("{maximum}a");
        assert_eq!(summarize_text_change("", &oversized), Err(TextTooLong));
        assert_eq!(summarize_text_change(&oversized, ""), Err(TextTooLong));
    }
}
