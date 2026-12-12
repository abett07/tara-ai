//! Strict, canonical A1 references for the 200×16 native grid.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellAddress {
    pub row: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressError {
    InvalidSyntax,
    OutsideGrid,
}

pub fn parse_cell_reference(reference: &str) -> Result<CellAddress, AddressError> {
    let bytes = reference.as_bytes();
    if !(2..=4).contains(&bytes.len())
        || !bytes[0].is_ascii_uppercase()
        || !matches!(bytes[1], b'1'..=b'9')
        || !bytes[2..].iter().all(u8::is_ascii_digit)
    {
        return Err(AddressError::InvalidSyntax);
    }
    let row = bytes[1..]
        .iter()
        .fold(0usize, |n, b| n * 10 + usize::from(b - b'0'));
    let column = usize::from(bytes[0] - b'A');
    if row > 200 || column >= 16 {
        return Err(AddressError::OutsideGrid);
    }
    Ok(CellAddress {
        row: row - 1,
        column,
    })
}

pub fn format_cell_reference(address: CellAddress) -> Result<String, AddressError> {
    if address.row >= 200 || address.column >= 16 {
        return Err(AddressError::OutsideGrid);
    }
    let letter = char::from(b'A' + address.column as u8);
    Ok(format!("{letter}{}", address.row + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_edges_and_all_grid_coordinates_round_trip() {
        assert_eq!(
            parse_cell_reference("A1"),
            Ok(CellAddress { row: 0, column: 0 })
        );
        assert_eq!(
            parse_cell_reference("P200"),
            Ok(CellAddress {
                row: 199,
                column: 15
            })
        );
        for row in 0..200 {
            for column in 0..16 {
                let address = CellAddress { row, column };
                assert_eq!(
                    parse_cell_reference(&format_cell_reference(address).unwrap()),
                    Ok(address)
                );
            }
        }
    }

    #[test]
    fn malformed_and_outside_coordinates_are_rejected() {
        for input in [
            "", "a1", " A1", "A1 ", "A01", "A0", "$A1", "=A1", "A1:B2", "Ａ1", "A١", "AA1",
        ] {
            assert_eq!(
                parse_cell_reference(input),
                Err(AddressError::InvalidSyntax),
                "{input}"
            );
        }
        for input in ["Q1", "P201", "A999"] {
            assert_eq!(parse_cell_reference(input), Err(AddressError::OutsideGrid));
        }
        assert_eq!(
            format_cell_reference(CellAddress {
                row: usize::MAX,
                column: 0
            }),
            Err(AddressError::OutsideGrid)
        );
    }
}
