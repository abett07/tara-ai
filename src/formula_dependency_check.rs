//! Validate supplied local dependencies and return deterministic formula order.
//! Non-formula cells are inputs; this does not fetch or evaluate them.

use crate::grid_cell_reference::CellAddress;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormulaCell<'a> {
    pub address: CellAddress,
    pub references: &'a [CellAddress],
}

fn key(cell: CellAddress) -> Result<usize, &'static str> {
    if cell.row >= 200 || cell.column >= 16 {
        return Err("cell outside A1–P200");
    }
    Ok(cell.row * 16 + cell.column)
}

/// Among ready formulas, lower row/column comes first. References must
/// already be deduplicated by the caller; an input with repeated references is invalid.
pub fn evaluation_order(cells: &[FormulaCell<'_>]) -> Result<Vec<CellAddress>, &'static str> {
    if cells.len() > 200 {
        return Err("more than 200 formula cells");
    }
    let mut pending = BTreeMap::new();
    for cell in cells {
        if cell.references.len() > 128 {
            return Err("more than 128 dependencies");
        }
        let own = key(cell.address)?;
        let mut dependencies = BTreeSet::new();
        for &dep in cell.references {
            let index = key(dep)?;
            if own == index || !dependencies.insert(index) {
                return Err("self or duplicate dependency");
            }
        }
        if pending.insert(own, (cell.address, dependencies)).is_some() {
            return Err("duplicate formula cell");
        }
    }
    let mut ordered = Vec::with_capacity(cells.len());
    while !pending.is_empty() {
        let (&ready, (address, _)) = pending
            .iter()
            .find(|(_, (_, deps))| deps.iter().all(|dep| !pending.contains_key(dep)))
            .ok_or("formula dependency cycle")?;
        ordered.push(*address);
        pending.remove(&ready);
    }
    Ok(ordered)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: CellAddress = CellAddress { row: 0, column: 0 };
    const B: CellAddress = CellAddress { row: 0, column: 1 };
    const C: CellAddress = CellAddress { row: 1, column: 0 };
    const INPUT: CellAddress = CellAddress {
        row: 199,
        column: 15,
    };
    fn f(address: CellAddress, references: &[CellAddress]) -> FormulaCell<'_> {
        FormulaCell {
            address,
            references,
        }
    }
    #[test]
    fn picks_stable_ready_order_and_ignores_non_formula_input_for_ordering() {
        let data = [f(A, &[B, C]), f(C, &[INPUT]), f(B, &[])];
        assert_eq!(evaluation_order(&data), Ok(vec![B, C, A]));
        assert_eq!(
            evaluation_order(&data.iter().copied().rev().collect::<Vec<_>>()),
            Ok(vec![B, C, A])
        );
    }
    #[test]
    fn rejects_cycles_duplicates_and_out_of_range_nodes_and_references() {
        assert!(evaluation_order(&[f(A, &[B]), f(B, &[A])]).is_err());
        assert!(evaluation_order(&[f(A, &[A])]).is_err());
        assert!(evaluation_order(&[f(A, &[B, B])]).is_err());
        assert!(evaluation_order(&[f(A, &[]), f(A, &[])]).is_err());
        let bad = CellAddress {
            row: usize::MAX,
            ..A
        };
        assert!(evaluation_order(&[f(A, &[bad])]).is_err());
        assert!(evaluation_order(&[f(bad, &[])]).is_err());
        assert!(evaluation_order(&[f(A, &[]); 201]).is_err());
    }
}
