//! Converts a typed local reference to Excel reference syntax only.
//! No formula text, sheet names, untrusted strings or workbook I/O.

use crate::grid_cell_reference::{CellAddress, format_cell_reference};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalReference {
    pub cell: CellAddress,
    pub absolute_row: bool,
    pub absolute_column: bool,
}

/// header_rows is the count of physical rows before the first local data row.
pub fn excel_reference(
    reference: LocalReference,
    header_rows: u32,
) -> Result<String, &'static str> {
    let local = format_cell_reference(reference.cell).map_err(|_| "invalid local reference")?;
    let letter = char::from(local.as_bytes()[0]);
    let row = header_rows
        .checked_add(reference.cell.row as u32 + 1)
        .filter(|&r| r <= 1_048_576)
        .ok_or("Excel row unavailable")?;
    Ok(format!(
        "{}{letter}{}{row}",
        if reference.absolute_column { "$" } else { "" },
        if reference.absolute_row { "$" } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    const REF: LocalReference = LocalReference {
        cell: CellAddress { row: 0, column: 0 },
        absolute_row: true,
        absolute_column: true,
    };
    #[test]
    fn offsets_rows_without_dropping_absolute_markers() {
        assert_eq!(excel_reference(REF, 1), Ok("$A$2".into()));
        assert_eq!(
            excel_reference(
                LocalReference {
                    absolute_row: false,
                    ..REF
                },
                0
            ),
            Ok("$A1".into())
        );
        assert_eq!(
            excel_reference(
                LocalReference {
                    absolute_column: false,
                    ..REF
                },
                2
            ),
            Ok("A$3".into())
        );
    }
    #[test]
    fn rejects_outside_coordinates_and_excel_row_overflow() {
        assert_eq!(excel_reference(REF, 1_048_575), Ok("$A$1048576".into()));
        assert!(excel_reference(REF, 1_048_576).is_err());
        assert!(excel_reference(REF, u32::MAX).is_err());
        assert!(
            excel_reference(
                LocalReference {
                    cell: CellAddress { row: 0, column: 16 },
                    ..REF
                },
                1
            )
            .is_err()
        );
    }
}
