//! Validates an explicit UTF-8 byte range. Returns text; does not share it.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExcerptError {
    ResultTooLong,
    InvalidRange,
    ExcerptTooLong,
    BlankExcerpt,
}

/// The exact selection must fit 2000 bytes and contain non-whitespace text.
pub fn select_excerpt(result: &str, range: Range<usize>) -> Result<&str, ExcerptError> {
    if result.len() > 2 * 1024 * 1024 {
        return Err(ExcerptError::ResultTooLong);
    }
    let excerpt = result.get(range).ok_or(ExcerptError::InvalidRange)?;
    if excerpt.len() > 2000 {
        return Err(ExcerptError::ExcerptTooLong);
    }
    if excerpt.trim().is_empty() {
        return Err(ExcerptError::BlankExcerpt);
    }
    Ok(excerpt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_exact_utf8_fragment_without_trimming_or_rewriting() {
        let input = "A  é🗂  B";
        assert_eq!(select_excerpt(input, 1..11), Ok("  é🗂  "));
        assert_eq!(select_excerpt(input, 4..7), Err(ExcerptError::InvalidRange));
        assert_eq!(select_excerpt(input, 1..3), Err(ExcerptError::BlankExcerpt));
    }

    #[test]
    fn validates_byte_limits_and_bounds() {
        let input = "🗂".repeat(501);
        assert_eq!(
            select_excerpt(&input, 0..2000).unwrap().chars().count(),
            500
        );
        assert_eq!(
            select_excerpt(&input, 0..input.len()),
            Err(ExcerptError::ExcerptTooLong)
        );
        assert_eq!(
            select_excerpt(&input, 0..usize::MAX),
            Err(ExcerptError::InvalidRange)
        );
        assert_eq!(
            select_excerpt(&"a".repeat(2 * 1024 * 1024 + 1), 0..1),
            Err(ExcerptError::ResultTooLong)
        );
    }
}
