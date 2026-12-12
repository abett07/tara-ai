//! Bounded structured table data for native artifacts (SR-136, SR-139, SR-143).
//!
//! This module is a pure data primitive: no file I/O, model requests, UI,
//! storage, or dependencies. The lead registers it in `lib.rs` and wires it
//! into artifacts, spreadsheets, trackers, and dashboards.
//!
//! # Bounds
//!
//! - At most [`MAX_COLUMNS`] columns and [`MAX_ROWS`] rows.
//! - At most [`MAX_CELL_BYTES`] UTF-8 bytes per header or cell.
//! - At most [`MAX_TOTAL_BYTES`] combined UTF-8 bytes across all headers
//!   and cells.
//! - Headers must be non-empty after trimming and unique after trimming
//!   (compared case-insensitively). Headers may not contain control
//!   characters. Cells may contain tab, LF, and CR, but no other control
//!   characters (including DEL).
//! - Every row must have exactly as many cells as there are columns.
//!
//! # CSV export and formula-injection protection
//!
//! [`ArtifactTable::to_csv`] validates first, then emits RFC 4180-style CSV
//! with CRLF record separators. Fields containing a comma, quote, CR, or LF
//! (or leading/trailing whitespace, to preserve it) are quoted, and embedded
//! quotes are doubled.
//!
//! Spreadsheet formula injection is neutralized by transformation: a header
//! or cell whose first non-whitespace character is one of `=`, `+`, `-`, or
//! `@` — including when preceded by spaces, tabs, CR, or LF — or that begins
//! with a tab or CR, is exported with a leading apostrophe (`'`). Spreadsheet
//! applications display such a field as literal text instead of evaluating
//! it. This also affects negative numbers (for example `-5` exports as
//! `'-5`); the stored table value is unchanged, only the CSV text differs.

/// Maximum number of columns in an [`ArtifactTable`].
pub const MAX_COLUMNS: usize = 16;
/// Maximum number of data rows in an [`ArtifactTable`].
pub const MAX_ROWS: usize = 200;
/// Maximum UTF-8 bytes in one header or cell.
pub const MAX_CELL_BYTES: usize = 1024;
/// Maximum combined UTF-8 bytes across all headers and cells (64 KiB).
pub const MAX_TOTAL_BYTES: usize = 64 * 1024;

/// A bounded table: column headers plus structured rows of text cells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtifactTable {
    /// Column headers, in display order.
    pub columns: Vec<String>,
    /// Data rows; each row has exactly `columns.len()` cells.
    pub rows: Vec<Vec<String>>,
}

impl ArtifactTable {
    /// Creates a table and validates it against every bound.
    pub fn new(columns: Vec<String>, rows: Vec<Vec<String>>) -> Result<Self, String> {
        let table = Self { columns, rows };
        table.validate()?;
        Ok(table)
    }

    /// Validates headers, row shape, control characters, and size limits.
    pub fn validate(&self) -> Result<(), String> {
        if self.columns.is_empty() {
            return Err("table must have at least one column".to_string());
        }
        if self.columns.len() > MAX_COLUMNS {
            return Err(format!(
                "table has {} columns, maximum is {MAX_COLUMNS}",
                self.columns.len()
            ));
        }
        if self.rows.len() > MAX_ROWS {
            return Err(format!(
                "table has {} rows, maximum is {MAX_ROWS}",
                self.rows.len()
            ));
        }

        let mut total_bytes = 0usize;
        let mut seen_headers: Vec<String> = Vec::with_capacity(self.columns.len());
        for (index, header) in self.columns.iter().enumerate() {
            check_cell_size(header, &format!("header {}", index + 1))?;
            total_bytes += header.len();
            if header.chars().any(char::is_control) {
                return Err(format!("header {} contains a control character", index + 1));
            }
            let trimmed = header.trim();
            if trimmed.is_empty() {
                return Err(format!("header {} is empty", index + 1));
            }
            let folded = trimmed.to_lowercase();
            if seen_headers.contains(&folded) {
                return Err(format!("duplicate header {trimmed:?}"));
            }
            seen_headers.push(folded);
        }

        for (row_index, row) in self.rows.iter().enumerate() {
            if row.len() != self.columns.len() {
                return Err(format!(
                    "row {} has {} cells, expected {}",
                    row_index + 1,
                    row.len(),
                    self.columns.len()
                ));
            }
            for (column_index, cell) in row.iter().enumerate() {
                check_cell_size(
                    cell,
                    &format!("cell at row {}, column {}", row_index + 1, column_index + 1),
                )?;
                total_bytes += cell.len();
                if cell
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
                {
                    return Err(format!(
                        "cell at row {}, column {} contains a control character",
                        row_index + 1,
                        column_index + 1
                    ));
                }
            }
        }

        if total_bytes > MAX_TOTAL_BYTES {
            return Err(format!(
                "table text is {total_bytes} bytes, maximum is {MAX_TOTAL_BYTES}"
            ));
        }
        Ok(())
    }

    /// Serializes the table as CSV after validation.
    ///
    /// See the module documentation for quoting rules and the
    /// formula-injection apostrophe transformation.
    pub fn to_csv(&self) -> Result<String, String> {
        self.validate()?;
        let mut out = String::new();
        write_csv_record(&mut out, &self.columns);
        for row in &self.rows {
            write_csv_record(&mut out, row);
        }
        Ok(out)
    }
}

fn check_cell_size(value: &str, what: &str) -> Result<(), String> {
    if value.len() > MAX_CELL_BYTES {
        return Err(format!(
            "{what} is {} bytes, maximum is {MAX_CELL_BYTES}",
            value.len()
        ));
    }
    Ok(())
}

/// True when a spreadsheet could interpret the field as a formula.
fn is_formula_like(value: &str) -> bool {
    if value.starts_with('\t') || value.starts_with('\r') {
        return true;
    }
    match value
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .chars()
        .next()
    {
        Some(first) => matches!(first, '=' | '+' | '-' | '@'),
        None => false,
    }
}

fn write_csv_record(out: &mut String, fields: &[String]) {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_csv_field(out, field);
    }
    out.push_str("\r\n");
}

fn write_csv_field(out: &mut String, field: &str) {
    // Neutralize formula-like text before quoting so the apostrophe is part
    // of the exported field value.
    let guarded;
    let value: &str = if is_formula_like(field) {
        guarded = format!("'{field}");
        &guarded
    } else {
        field
    };

    let needs_quotes = value.contains([',', '"', '\r', '\n'])
        || value.starts_with(char::is_whitespace)
        || value.ends_with(char::is_whitespace);
    if !needs_quotes {
        out.push_str(value);
        return;
    }
    out.push('"');
    for ch in value.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(columns: &[&str], rows: &[&[&str]]) -> ArtifactTable {
        ArtifactTable {
            columns: columns.iter().map(|s| s.to_string()).collect(),
            rows: rows
                .iter()
                .map(|row| row.iter().map(|s| s.to_string()).collect())
                .collect(),
        }
    }

    #[test]
    fn csv_quotes_multiline_unicode_and_quotes() {
        let t = table(
            &["పేరు", "note"],
            &[
                &["అనanya", "line one\nline \"two\", ok"],
                &["Zoë 🚀", "plain"],
            ],
        );
        assert_eq!(
            t.to_csv().unwrap(),
            "పేరు,note\r\nఅనanya,\"line one\nline \"\"two\"\", ok\"\r\nZoë 🚀,plain\r\n"
        );
    }

    #[test]
    fn csv_preserves_leading_and_trailing_whitespace() {
        let t = table(&["a"], &[&[" padded "]]);
        assert_eq!(t.to_csv().unwrap(), "a\r\n\" padded \"\r\n");
    }

    #[test]
    fn formula_like_cells_export_as_literal_text() {
        let t = table(
            &["=header", "value"],
            &[
                &["=SUM(A1:A2)", "+2+2"],
                &["-5", "@SUM(A1)"],
                &["  =cmd", "\t=cmd"],
                &["\r=cmd", "safe"],
                &["\n@cmd", "a=b"],
            ],
        );
        let csv = t.to_csv().unwrap();
        assert!(csv.starts_with("'=header,value\r\n"), "{csv}");
        assert!(csv.contains("'=SUM(A1:A2),'+2+2\r\n"), "{csv}");
        assert!(csv.contains("'-5,'@SUM(A1)\r\n"), "{csv}");
        assert!(csv.contains("'  =cmd,'\t=cmd\r\n"), "{csv}");
        assert!(csv.contains("\"'\r=cmd\",safe\r\n"), "{csv}");
        assert!(csv.contains("\"'\n@cmd\",a=b\r\n"), "{csv}");
        // Stored values are unchanged; only the export is transformed.
        assert_eq!(t.rows[0][0], "=SUM(A1:A2)");
    }

    #[test]
    fn rejects_invalid_headers() {
        assert!(table(&[], &[]).validate().is_err());
        assert!(table(&[""], &[]).validate().is_err());
        assert!(table(&["   "], &[]).validate().is_err());
        assert!(table(&["Name", " name "], &[]).validate().is_err());
        assert!(table(&["bad\theader"], &[]).validate().is_err());
        assert!(table(&["bad\nheader"], &[]).validate().is_err());
    }

    #[test]
    fn rejects_ragged_rows_and_controls() {
        assert!(table(&["a", "b"], &[&["only"]]).validate().is_err());
        assert!(table(&["a"], &[&["x", "extra"]]).validate().is_err());
        assert!(table(&["a"], &[&["bad\u{0}cell"]]).validate().is_err());
        assert!(table(&["a"], &[&["bad\u{7f}cell"]]).validate().is_err());
        // Tab and line breaks are allowed in cells.
        assert!(table(&["a"], &[&["ok\tcell\r\nnext"]]).validate().is_ok());
    }

    #[test]
    fn rejects_column_row_and_cell_limits() {
        let many_columns: Vec<String> = (0..=MAX_COLUMNS).map(|i| format!("c{i}")).collect();
        assert!(ArtifactTable::new(many_columns, Vec::new()).is_err());

        let rows: Vec<Vec<String>> = (0..=MAX_ROWS).map(|_| vec!["x".to_string()]).collect();
        assert!(ArtifactTable::new(vec!["a".to_string()], rows).is_err());

        // 1024 bytes exactly passes; one more byte fails. Multibyte
        // characters count by UTF-8 bytes, not characters.
        let at_limit = "é".repeat(MAX_CELL_BYTES / 2);
        assert_eq!(at_limit.len(), MAX_CELL_BYTES);
        assert!(table(&["a"], &[&[&at_limit]]).validate().is_ok());
        let over_limit = format!("{at_limit}x");
        assert!(table(&["a"], &[&[&over_limit]]).validate().is_err());
        let over_header = "h".repeat(MAX_CELL_BYTES + 1);
        assert!(table(&[&over_header], &[]).validate().is_err());
    }

    #[test]
    fn rejects_combined_text_over_64_kib() {
        // 16 columns x 5 rows x 1024 bytes = 80 KiB of cells alone.
        let columns: Vec<String> = (0..MAX_COLUMNS).map(|i| format!("c{i}")).collect();
        let cell = "x".repeat(MAX_CELL_BYTES);
        let rows: Vec<Vec<String>> = (0..5)
            .map(|_| (0..MAX_COLUMNS).map(|_| cell.clone()).collect())
            .collect();
        let err = ArtifactTable::new(columns, rows).unwrap_err();
        assert!(err.contains("maximum is 65536"), "{err}");
    }

    #[test]
    fn boundary_table_is_valid_and_exports() {
        let columns: Vec<String> = (0..MAX_COLUMNS).map(|i| format!("c{i}")).collect();
        let rows: Vec<Vec<String>> = (0..MAX_ROWS)
            .map(|_| (0..MAX_COLUMNS).map(|_| "x".to_string()).collect())
            .collect();
        let t = ArtifactTable::new(columns, rows).unwrap();
        let csv = t.to_csv().unwrap();
        assert_eq!(csv.matches("\r\n").count(), MAX_ROWS + 1);
    }

    #[test]
    fn to_csv_validates_before_exporting() {
        let t = table(&["a", "b"], &[&["ragged"]]);
        assert!(t.to_csv().is_err());
    }
}
