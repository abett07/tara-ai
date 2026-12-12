//! Groups whole rows into pages, reserving space for a repeated header each time.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportPage {
    pub rows: Range<usize>,
    pub used_units: u32,
}

pub fn paginate_rows(
    page_height: u32,
    header_height: u32,
    rows: &[u32],
) -> Result<Vec<ReportPage>, &'static str> {
    if !(1..=1_000_000).contains(&page_height) || header_height >= page_height || rows.len() > 200 {
        return Err("invalid page or row count");
    }
    let room = page_height - header_height;
    let mut pages = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, &height) in rows.iter().enumerate() {
        if height == 0 || height > room {
            return Err("invalid or oversized row");
        }
        if height > room - used {
            pages.push(ReportPage {
                rows: start..i,
                used_units: used + header_height,
            });
            start = i;
            used = 0;
        }
        used += height;
    }
    if start < rows.len() {
        pages.push(ReportPage {
            rows: start..rows.len(),
            used_units: used + header_height,
        });
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moves_whole_rows_and_reserves_each_header() {
        assert_eq!(
            paginate_rows(10, 2, &[3, 5, 4, 4, 1]),
            Ok(vec![
                ReportPage {
                    rows: 0..2,
                    used_units: 10
                },
                ReportPage {
                    rows: 2..4,
                    used_units: 10
                },
                ReportPage {
                    rows: 4..5,
                    used_units: 3
                }
            ])
        );
        assert_eq!(paginate_rows(10, 2, &[]), Ok(vec![]));
    }
    #[test]
    fn rejects_oversized_empty_height_and_bad_dimensions() {
        assert!(paginate_rows(10, 2, &[9]).is_err());
        assert!(paginate_rows(10, 2, &[0]).is_err());
        assert!(paginate_rows(10, 10, &[1]).is_err());
        assert!(paginate_rows(10, 2, &[1; 201]).is_err());
        assert!(paginate_rows(u32::MAX, 2, &[1]).is_err());
    }
}
