//! Pagination over an explicit row count; end is exclusive.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowWindow {
    pub start: usize,
    pub end: usize,
    pub previous: Option<usize>,
    pub next: Option<usize>,
}

/// Empty tables require offset zero. Nonempty offsets must name an existing row.
pub fn row_window(
    total: usize,
    offset: usize,
    page_size: usize,
) -> Result<RowWindow, &'static str> {
    if total > 200 || !(1..=25).contains(&page_size) || offset >= total.max(1) {
        return Err("invalid pagination bounds");
    }
    let end = offset
        .checked_add(page_size)
        .ok_or("page end overflow")?
        .min(total);
    Ok(RowWindow {
        start: offset,
        end,
        previous: (offset > 0).then(|| offset.saturating_sub(page_size)),
        next: (end < total).then_some(end),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_partial_and_last_pages_are_stable() {
        assert_eq!(
            row_window(53, 0, 25),
            Ok(RowWindow {
                start: 0,
                end: 25,
                previous: None,
                next: Some(25)
            })
        );
        assert_eq!(
            row_window(53, 50, 25),
            Ok(RowWindow {
                start: 50,
                end: 53,
                previous: Some(25),
                next: None
            })
        );
        assert_eq!(row_window(53, 10, 25).unwrap().previous, Some(0));
    }

    #[test]
    fn empty_is_valid_and_bad_ranges_are_not() {
        assert_eq!(
            row_window(0, 0, 1),
            Ok(RowWindow {
                start: 0,
                end: 0,
                previous: None,
                next: None
            })
        );
        for (total, offset, size) in [
            (0, 1, 1),
            (5, 5, 1),
            (201, 0, 1),
            (5, 0, 0),
            (5, 0, 26),
            (5, usize::MAX, 2),
        ] {
            assert!(row_window(total, offset, size).is_err());
        }
    }
}
