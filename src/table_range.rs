//! Explicit rectangular draft edits. No persistent write or formula evaluation.
use crate::{
    artifact_table::ArtifactTable,
    grid_cell_reference::{self, CellAddress},
    grid_selection::{self, GridSelection},
};
pub fn address(row: usize, column: usize) -> String {
    grid_cell_reference::format_cell_reference(CellAddress { row, column })
        .unwrap_or_else(|_| "Invalid cell".into())
}
pub fn selection(table: &ArtifactTable, first: &str, last: &str) -> Result<GridSelection, String> {
    table.validate()?;
    let a = grid_cell_reference::parse_cell_reference(first)
        .map_err(|_| "Invalid first cell reference.")?;
    let b = grid_cell_reference::parse_cell_reference(last)
        .map_err(|_| "Invalid last cell reference.")?;
    grid_selection::select_rectangle(
        table.rows.len(),
        table.columns.len(),
        (a.row, a.column),
        (b.row, b.column),
    )
    .map_err(str::to_owned)
}
pub fn summary(
    table: &ArtifactTable,
    first: &str,
    last: &str,
) -> Result<crate::grid_range_summary::RangeSummary, String> {
    let sel = selection(table, first, last)?;
    let rows = sel
        .rows
        .map(|r| {
            sel.columns
                .clone()
                .map(|c| table.rows[r][c].clone())
                .collect()
        })
        .collect::<Vec<Vec<String>>>();
    crate::grid_range_summary::summarize_range(&rows).map_err(str::to_owned)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paste {
    pub first: String,
    pub last: String,
    pub values: Vec<Vec<String>>,
    original: ArtifactTable,
    result: ArtifactTable,
}
impl Paste {
    pub fn prepare(
        table: &ArtifactTable,
        first: &str,
        last: &str,
        raw: &str,
    ) -> Result<Self, String> {
        let sel = selection(table, first, last)?;
        let values = crate::grid_paste_preview::preview_paste(
            raw,
            sel.rows.clone().count(),
            sel.columns.clone().count(),
        )
        .map_err(str::to_owned)?;
        let r0 = *sel.rows.start();
        let c0 = *sel.columns.start();
        let mut result = table.clone();
        for (r, row) in values.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                result.rows[r0 + r][c0 + c] = v.clone();
            }
        }
        result.validate()?;
        Ok(Self {
            first: address(r0, c0),
            last: address(r0 + values.len() - 1, c0 + values[0].len() - 1),
            values,
            original: table.clone(),
            result,
        })
    }
    pub fn apply(&self, table: &ArtifactTable) -> Result<ArtifactTable, String> {
        if table != &self.original {
            return Err("Draft changed since paste preview. Review again.".into());
        }
        Ok(self.result.clone())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_paste_preserves_snapshot_and_rejects_stale() {
        let t = ArtifactTable::new(
            vec!["X".into(), "Y".into()],
            vec![vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]],
        )
        .unwrap();
        assert_eq!(summary(&t, "B2", "A1").unwrap().sum, Some(10.0));
        let p = Paste::prepare(&t, "A1", "B2", "8\t9\n\t5").unwrap();
        assert_eq!(p.apply(&t).unwrap().rows[1], ["", "5"]);
        assert!(p.apply(&p.apply(&t).unwrap()).is_err());
        assert!(Paste::prepare(&t, "A1", "A1", "1\t2").is_err());
        assert!(Paste::prepare(&t, "A1", "B2", "=1+2").is_err());
    }
}
