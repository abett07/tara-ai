//! Returns an ordered prefix of supplied widget rows. No aggregation, fabricated
//! status, number formatting or rendering. The byte budget covers supplied labels.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberRow<'a> {
    pub label: &'a str,
    pub value: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerState {
    Todo,
    InProgress,
    Done,
    Blocked,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackerRow<'a> {
    pub label: &'a str,
    pub state: Option<TrackerState>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreviewRow<'a> {
    Metric(NumberRow<'a>),
    Table(&'a [&'a str]),
    Bar(NumberRow<'a>),
    Tracker(TrackerRow<'a>),
}

#[derive(Debug, PartialEq)]
pub struct CompactPreview<'a> {
    pub rows: Vec<PreviewRow<'a>>,
    pub omitted: usize,
}

pub fn compact_preview<'a>(
    input: &[PreviewRow<'a>],
    row_limit: usize,
) -> Result<CompactPreview<'a>, &'static str> {
    if input.len() > 200 || !(1..=12).contains(&row_limit) {
        return Err("invalid preview row bounds");
    }
    let mut rows = Vec::new();
    let mut bytes = 0;
    let mut full = false;
    for &row in input {
        let size = match row {
            PreviewRow::Metric(n) | PreviewRow::Bar(n) => {
                if n.value.is_some_and(|v| !v.is_finite()) {
                    return Err("nonfinite widget value");
                }
                label_bytes(n.label, false)?
            }
            PreviewRow::Tracker(t) => label_bytes(t.label, false)?,
            PreviewRow::Table(cells) => {
                if !(1..=16).contains(&cells.len()) {
                    return Err("invalid table preview width");
                }
                let mut n = 0;
                for s in cells {
                    n += label_bytes(s, true)?;
                }
                n
            }
        };
        if rows.len() == row_limit || bytes + size > 2048 {
            full = true;
        }
        if !full {
            rows.push(row);
            bytes += size;
        }
    }
    Ok(CompactPreview {
        omitted: input.len() - rows.len(),
        rows,
    })
}

fn label_bytes(text: &str, blank_allowed: bool) -> Result<usize, &'static str> {
    if text.len() > 256
        || (!blank_allowed && text.trim().is_empty())
        || text.chars().any(char::is_control)
    {
        return Err("invalid preview text");
    }
    Ok(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_values_types_blanks_and_exact_omission_count() {
        let metric = PreviewRow::Metric(NumberRow {
            label: "Missing",
            value: None,
        });
        let table = PreviewRow::Table(&["", "Été"]);
        let bar = PreviewRow::Bar(NumberRow {
            label: "Observed",
            value: Some(0.0),
        });
        let tracker = PreviewRow::Tracker(TrackerRow {
            label: "Pending record",
            state: None,
        });
        let rows = [metric, table, bar, tracker];
        let p = compact_preview(&rows, 3).unwrap();
        assert_eq!(p.rows, [metric, table, bar]);
        assert_eq!(p.omitted, 1);
        assert_eq!(compact_preview(&rows, 4).unwrap().rows, rows);
    }
    #[test]
    fn bounds_whole_rows_and_validates_even_omitted_input() {
        let text = "é".repeat(128);
        let cells = [text.as_str(); 8];
        let big = PreviewRow::Table(&cells);
        assert_eq!(compact_preview(&[big, big], 4).unwrap().omitted, 1);
        let invalid = PreviewRow::Bar(NumberRow {
            label: "bad",
            value: Some(f64::NAN),
        });
        assert!(compact_preview(&[big, invalid], 1).is_err());
        assert!(compact_preview(&[PreviewRow::Table(&["\0"])], 1).is_err());
        assert!(compact_preview(&[], 13).is_err());
    }
}
