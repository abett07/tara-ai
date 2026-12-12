//! Explicit formula batch preview against an exact local table draft.
//! Storage separately persists reviewed definitions with consistent numeric values.
use crate::{
    artifact_table::ArtifactTable,
    formula_dependency_check::{FormulaCell, evaluation_order},
    formula_expression_model::{Expression, Operator, parse_expression},
    grid_cell_reference::{CellAddress, format_cell_reference, parse_cell_reference},
    numeric_operation::{self, Operation},
};
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    cell: String,
    expression: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub cell: String,
    pub expression: String,
    pub result: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub values: Vec<Value>,
    raw: String,
    original: ArtifactTable,
    result: ArtifactTable,
}
fn key(a: CellAddress) -> (usize, usize) {
    (a.row, a.column)
}
fn exists(t: &ArtifactTable, a: CellAddress) -> bool {
    t.rows.get(a.row).is_some_and(|r| a.column < r.len())
}
fn references(e: &Expression, refs: &mut Vec<CellAddress>) {
    match e {
        Expression::Number(_) => {}
        Expression::Cell(a) => {
            if !refs.contains(a) {
                refs.push(*a);
            }
        }
        Expression::Negate(e) => references(e, refs),
        Expression::Binary { left, right, .. } => {
            references(left, refs);
            references(right, refs);
        }
    }
}
fn eval(e: &Expression, t: &ArtifactTable) -> Result<f64, String> {
    match e {
        Expression::Number(n) if n.is_finite() => Ok(*n),
        Expression::Number(_) => Err("Nonfinite literal.".into()),
        Expression::Cell(a) => {
            let label = format_cell_reference(*a).map_err(|_| "Invalid cell reference.")?;
            let value = t
                .rows
                .get(a.row)
                .and_then(|r| r.get(a.column))
                .ok_or_else(|| format!("{label} outside table."))?;
            value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{label} is blank, nonnumeric or nonfinite."))
        }
        Expression::Negate(e) => {
            numeric_operation::calculate(Operation::Multiply, -1.0, eval(e, t)?)
                .map_err(|e| format!("Calculation rejected: {e:?}"))
        }
        Expression::Binary { op, left, right } => {
            let op = match op {
                Operator::Add => Operation::Add,
                Operator::Subtract => Operation::Subtract,
                Operator::Multiply => Operation::Multiply,
                Operator::Divide => Operation::Divide,
            };
            numeric_operation::calculate(op, eval(left, t)?, eval(right, t)?)
                .map_err(|e| format!("Calculation rejected: {e:?}"))
        }
    }
}
impl Preview {
    pub fn prepare(table: &ArtifactTable, raw: &str) -> Result<Self, String> {
        table.validate()?;
        if raw.len() > 65536 {
            return Err("Formula batch exceeds 64 KiB.".into());
        }
        let input: Vec<Input> = serde_json::from_str(raw)
            .map_err(|_| "Enter a JSON array of cell and expression objects.")?;
        if input.is_empty() || input.len() > 200 {
            return Err("Provide 1–200 formulas.".into());
        }
        let mut parsed = std::collections::BTreeMap::new();
        for i in input {
            let a =
                parse_cell_reference(&i.cell).map_err(|_| "Invalid destination cell reference.")?;
            if !exists(table, a) || parsed.contains_key(&key(a)) {
                return Err("Duplicate or out-of-table destination.".into());
            }
            let e = parse_expression(&i.expression).map_err(|e| format!("{}: {e}", i.cell))?;
            let mut refs = Vec::new();
            references(&e, &mut refs);
            if refs.iter().any(|a| !exists(table, *a)) {
                return Err(format!("{} references a cell outside this table.", i.cell));
            }
            parsed.insert(key(a), (a, i.expression, e, refs));
        }
        let graph = parsed
            .values()
            .map(|(a, _, _, refs)| FormulaCell {
                address: *a,
                references: refs,
            })
            .collect::<Vec<_>>();
        let order = evaluation_order(&graph).map_err(str::to_owned)?;
        let mut result = table.clone();
        let mut values = Vec::new();
        for a in order {
            let (_, source, e, _) = &parsed[&key(a)];
            let cell = format_cell_reference(a).map_err(|_| "Invalid formula target.")?;
            let n = eval(e, &result).map_err(|e| format!("{cell}: {e}"))?;
            let value = n.to_string();
            result.rows[a.row][a.column] = value.clone();
            values.push(Value {
                cell,
                expression: source.clone(),
                result: value,
            });
        }
        result.validate()?;
        Ok(Self {
            values,
            raw: raw.into(),
            original: table.clone(),
            result,
        })
    }
    pub fn apply(&self, table: &ArtifactTable, raw: &str) -> Result<ArtifactTable, String> {
        if table != &self.original || raw != self.raw {
            return Err("Table or formula input changed; preview again.".into());
        }
        Ok(self.result.clone())
    }
}
/// Re-evaluate only already reviewed definitions, with no implicit write.
pub fn recalculate(table: &ArtifactTable, raw: &str) -> Result<(ArtifactTable, usize), String> {
    let preview = Preview::prepare(table, raw)?;
    let next = preview.apply(table, raw)?;
    let changes = table
        .rows
        .iter()
        .zip(&next.rows)
        .flat_map(|(a, b)| a.iter().zip(b))
        .filter(|(a, b)| a != b)
        .count();
    Ok((next, changes))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn table() -> ArtifactTable {
        ArtifactTable::new(
            vec!["A".into(), "B".into(), "C".into()],
            vec![vec!["2".into(), "".into(), "".into()]],
        )
        .unwrap()
    }
    #[test]
    fn automatic_recalculation_is_atomic_and_counts_changed_results() {
        let original = table();
        let raw = r#"[{"cell":"B1","expression":"A1*3"},{"cell":"C1","expression":"B1+A1"}]"#;
        let (mut next, n) = recalculate(&original, raw).unwrap();
        assert_eq!(n, 2);
        assert_eq!(next.rows[0], ["2", "6", "8"]);
        next.rows[0][0] = "4".into();
        let (changed, n) = recalculate(&next, raw).unwrap();
        assert_eq!(n, 2);
        assert_eq!(changed.rows[0], ["4", "12", "16"]);
        next.rows[0][0] = "bad".into();
        assert!(recalculate(&next, raw).is_err());
        assert_eq!(next.rows[0][1], "6");
        assert_eq!(recalculate(&changed, raw).unwrap().1, 0);
    }
    #[test]
    fn dependency_order_and_explicit_review() {
        let t = table();
        let raw = r#"[{"cell":"C1","expression":"B1+A1"},{"cell":"B1","expression":"A1*3"}]"#;
        let p = Preview::prepare(&t, raw).unwrap();
        assert_eq!(
            p.values.iter().map(|v| v.cell.as_str()).collect::<Vec<_>>(),
            ["B1", "C1"]
        );
        let applied = p.apply(&t, raw).unwrap();
        assert_eq!(applied.rows[0], ["2", "6", "8"]);
        assert!(p.apply(&applied, raw).is_err());
        assert!(p.apply(&t, "[]").is_err());
        assert_eq!(t.rows[0], ["2", "", ""]);
    }
    #[test]
    fn rejects_cycles_missing_inputs_overflow_and_unsupported_tokens() {
        let t = table();
        for raw in [
            r#"[{"cell":"B1","expression":"C1"},{"cell":"C1","expression":"B1"}]"#,
            r#"[{"cell":"A1","expression":"A1+1"}]"#,
            r#"[{"cell":"C1","expression":"B1+1"}]"#,
            r#"[{"cell":"B1","expression":"1/0"}]"#,
            r#"[{"cell":"B1","expression":"1e308*1e308"}]"#,
            r#"[{"cell":"B1","expression":"SUM(A1)"}]"#,
            r#"[{"cell":"B1","expression":"A2"}]"#,
            r#"[{"cell":"B1","expression":"1"},{"cell":"B1","expression":"2"}]"#,
        ] {
            assert!(Preview::prepare(&t, raw).is_err(), "{raw}");
        }
        assert_eq!(
            Preview::prepare(&t, r#"[{"cell":"B1","expression":"-(A1+A1)/2"}]"#)
                .unwrap()
                .values[0]
                .result,
            "-2"
        );
    }
}
