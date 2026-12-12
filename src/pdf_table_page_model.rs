//! Validate supplied PDF table page coverage; does not paginate or render.

use crate::report_page_rows::ReportPage;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePage {
    pub layout: ReportPage,
    pub repeats_header: bool,
}

pub fn validate_table_pages(
    row_count: usize,
    page_units: u32,
    header_units: u32,
    pages: &[TablePage],
) -> Result<(), &'static str> {
    if row_count > 200
        || pages.len() > row_count
        || !(1..=1_000_000).contains(&page_units)
        || header_units == 0
        || header_units >= page_units
    {
        return Err("invalid table/page limits");
    }
    let mut next = 0;
    for page in pages {
        let p = &page.layout;
        if !page.repeats_header
            || p.rows.start != next
            || p.rows.end <= next
            || p.rows.end > row_count
            || p.used_units <= header_units
            || p.used_units > page_units
        {
            return Err("missing header, invalid page usage, or row gap/overlap");
        }
        next = p.rows.end;
    }
    if next != row_count {
        return Err("table ends with missing rows");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(start: usize, end: usize) -> TablePage {
        TablePage {
            layout: ReportPage {
                rows: start..end,
                used_units: 20,
            },
            repeats_header: true,
        }
    }
    #[test]
    fn accepts_exact_ordered_cover_and_explicit_empty_table() {
        assert_eq!(
            validate_table_pages(3, 30, 5, &[page(0, 1), page(1, 3)]),
            Ok(())
        );
        assert_eq!(validate_table_pages(0, 30, 5, &[]), Ok(()));
    }
    #[test]
    fn rejects_header_loss_gap_overlap_or_missing_tail() {
        let no_header = TablePage {
            repeats_header: false,
            ..page(1, 3)
        };
        for second in [no_header, page(2, 3), page(0, 3), page(1, 2)] {
            assert!(validate_table_pages(3, 30, 5, &[page(0, 1), second]).is_err());
        }
        assert!(validate_table_pages(1, 19, 5, &[page(0, 1)]).is_err());
    }
}
