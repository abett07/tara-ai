//! Explicit formula batch preview against an exact local table draft.
//! Storage separately persists reviewed definitions with consistent numeric values.
//! Calculator hooks reuse finite IEEE-754 arithmetic and round-trip numeric text;
//! they do not add decimal precision, named variables, executable UI or a new storage format.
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
type ParsedFormula = (CellAddress, String, Expression, Vec<CellAddress>);
struct ParsedBatch {
    parsed: std::collections::BTreeMap<(usize, usize), ParsedFormula>,
    order: Vec<CellAddress>,
}
impl ParsedBatch {
    fn parse(table: &ArtifactTable, raw: &str) -> Result<Self, String> {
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
        Ok(Self { parsed, order })
    }
    fn contract(&self) -> Result<CalculatorContract, String> {
        let inputs = self
            .parsed
            .values()
            .flat_map(|(_, _, _, refs)| refs)
            .filter(|a| !self.parsed.contains_key(&key(**a)))
            .map(|a| key(*a))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|(row, column)| {
                format_cell_reference(CellAddress { row, column })
                    .map_err(|_| "Invalid calculator cell.".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let outputs = self
            .order
            .iter()
            .map(|a| format_cell_reference(*a).map_err(|_| "Invalid calculator cell.".to_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(CalculatorContract { inputs, outputs })
    }
}

/// Native calculator controls use local cell addresses; no executable UI or new syntax.
/// Inputs are exactly the referenced non-formula cells, in row/column order.
/// Outputs are read-only formula destinations, in deterministic dependency order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculatorContract {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

/// Inspect definitions without evaluating inputs, so invalid inputs remain editable.
/// Constant-only calculators have no inputs. Unreferenced cells are not calculator inputs.
pub fn calculator_contract(table: &ArtifactTable, raw: &str) -> Result<CalculatorContract, String> {
    ParsedBatch::parse(table, raw)?.contract()
}

/// Return an edited draft only. Results stay unchanged until explicit review/recalculation.
/// The caller replaces its draft only on success, then invalidates any pending review.
/// Preserve the exact formula JSON alongside this draft in the existing table editor.
pub fn edit_calculator_input(
    table: &ArtifactTable,
    raw: &str,
    cell: &str,
    value: &str,
) -> Result<ArtifactTable, String> {
    let contract = calculator_contract(table, raw)?;
    if !contract.inputs.iter().any(|input| input == cell) {
        return Err("Select a declared calculator input cell.".into());
    }
    if value.len() > crate::artifact_table::MAX_CELL_BYTES
        || value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .is_none()
    {
        return Err("Calculator input must be a bounded finite number.".into());
    }
    let address = parse_cell_reference(cell).map_err(|_| "Invalid calculator input cell.")?;
    let mut next = table.clone();
    next.rows[address.row][address.column] = value.into();
    next.validate()?;
    Ok(next)
}

impl Preview {
    pub fn prepare(table: &ArtifactTable, raw: &str) -> Result<Self, String> {
        let ParsedBatch { parsed, order } = ParsedBatch::parse(table, raw)?;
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
/// Review for the existing Spaces editor or a dashboard's selected source table.
///
/// Native hook sequence (SR-151):
/// - Describe with `calculator_contract`, render native numeric controls for input cells
///   and read-only result cells; `edit_calculator_input` changes a draft only.
/// - Explicit Recalculate calls `prepare`; display `preview().values` before Apply.
/// - Apply reloads the current owned `table_store::Table` and calls `apply` with the
///   active owner/chat, exact current draft and exact formula text.
/// - Save the returned data and the same formula text using the existing transactional
///   `table_store::save_with_formulas` and expected snapshot. Reload after saving.
/// - Reopen uses the saved `data` and `formulas`; export the saved table using the
///   existing reviewed CSV/XLSX path. Refresh dashboard cards via their existing review.
///
/// This pure draft review grants no storage/tool permission. The lead must check live
/// owner/chat membership at the save transaction and clear reviews on navigation.
/// A new draft uses `None`; an existing source binds its full snapshot including revision,
/// title and saved definitions. Save is a separate revision-checked transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculatorReview {
    owner: i64,
    chat: i64,
    source: Option<crate::table_store::Table>,
    preview: Preview,
}
impl CalculatorReview {
    pub fn prepare(
        owner: i64,
        chat: i64,
        source: Option<&crate::table_store::Table>,
        draft: &ArtifactTable,
        raw: &str,
    ) -> Result<Self, String> {
        if owner < 0
            || chat < 0
            || source.is_some_and(|t| t.bot != owner || t.id <= 0 || t.revision <= 0)
        {
            return Err("Select a current owned calculator table and chat.".into());
        }
        Ok(Self {
            owner,
            chat,
            source: source.cloned(),
            preview: Preview::prepare(draft, raw)?,
        })
    }
    pub fn preview(&self) -> &Preview {
        &self.preview
    }
    pub fn apply(
        &self,
        owner: i64,
        chat: i64,
        current: Option<&crate::table_store::Table>,
        draft: &ArtifactTable,
        raw: &str,
    ) -> Result<ArtifactTable, String> {
        if owner != self.owner || chat != self.chat || current != self.source.as_ref() {
            return Err("Calculator owner, chat or source revision changed; review again.".into());
        }
        self.preview.apply(draft, raw)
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
    const CALCULATOR: &str =
        r#"[{"cell":"C1","expression":"B1+A1"},{"cell":"B1","expression":"A1*3"}]"#;

    #[test]
    fn calculator_contract_exposes_only_dependencies_and_all_outputs() {
        let mut t = table();
        t.rows.push(vec!["unrelated".into(), "".into(), "".into()]);
        let contract = calculator_contract(&t, CALCULATOR).unwrap();
        assert_eq!(contract.inputs, ["A1"]);
        assert_eq!(contract.outputs, ["B1", "C1"]);
        let constants = calculator_contract(&t, r#"[{"cell":"C1","expression":"2+3"}]"#).unwrap();
        assert!(constants.inputs.is_empty());
        assert_eq!(constants.outputs, ["C1"]);
        // Repeated uses are a single input; unrelated cells never become controls.
        assert_eq!(
            calculator_contract(&t, r#"[{"cell":"C1","expression":"A2+A1+A2"}]"#)
                .unwrap()
                .inputs,
            ["A1", "A2"]
        );
        for raw in [
            r#"[{"cell":"B1","expression":"C1"},{"cell":"C1","expression":"B1"}]"#,
            r#"[{"cell":"B1","expression":"B1"}]"#,
            r#"[{"cell":"B1","expression":"A3"}]"#,
            r#"[{"cell":"B1","expression":"1","input":"A1"}]"#,
        ] {
            assert!(calculator_contract(&t, raw).is_err());
        }
    }

    #[test]
    fn calculator_input_edits_require_explicit_recalculation_and_can_repair_invalid_input() {
        let t = recalculate(&table(), CALCULATOR).unwrap().0;
        let edit = edit_calculator_input(&t, CALCULATOR, "A1", "4").unwrap();
        assert_eq!(t.rows[0], ["2", "6", "8"]);
        assert_eq!(edit.rows[0], ["4", "6", "8"]);
        let review = CalculatorReview::prepare(0, 10, None, &edit, CALCULATOR).unwrap();
        assert_eq!(
            review
                .preview()
                .values
                .iter()
                .map(|v| v.result.as_str())
                .collect::<Vec<_>>(),
            ["12", "16"]
        );
        assert_eq!(
            review.apply(0, 10, None, &edit, CALCULATOR).unwrap().rows[0],
            ["4", "12", "16"]
        );
        let mut broken = t.clone();
        broken.rows[0][0] = "invalid".into();
        assert!(CalculatorReview::prepare(0, 10, None, &broken, CALCULATOR).is_err());
        assert_eq!(
            edit_calculator_input(&broken, CALCULATOR, "A1", "4").unwrap(),
            edit
        );
        for value in ["", "text", "NaN", "inf", "1e309", "=2+2", "4\0"] {
            assert!(
                edit_calculator_input(&t, CALCULATOR, "A1", value).is_err(),
                "{value:?}"
            );
        }
        for cell in ["B1", "C1", "A2", "a1"] {
            assert!(edit_calculator_input(&t, CALCULATOR, cell, "4").is_err());
        }
        assert_eq!(t.rows[0], ["2", "6", "8"]);
    }

    #[test]
    fn calculator_review_rejects_foreign_stale_and_changed_drafts() {
        let t = table();
        let source = crate::table_store::Table {
            id: 1,
            bot: 0,
            revision: 1,
            title: "Calculator".into(),
            data: t.clone(),
            formulas: None,
        };
        let review = CalculatorReview::prepare(0, 10, Some(&source), &t, CALCULATOR).unwrap();
        assert!(review.apply(1, 10, Some(&source), &t, CALCULATOR).is_err());
        assert!(review.apply(0, 11, Some(&source), &t, CALCULATOR).is_err());
        assert!(review.apply(0, 10, None, &t, CALCULATOR).is_err());
        for field in 0..6 {
            let mut changed = source.clone();
            match field {
                0 => changed.revision += 1,
                1 => changed.id += 1,
                2 => changed.bot = 1,
                3 => changed.title.push('!'),
                4 => changed.formulas = Some(CALCULATOR.into()),
                _ => changed.data.rows[0][0] = "4".into(),
            }
            assert!(review.apply(0, 10, Some(&changed), &t, CALCULATOR).is_err());
        }
        let edited = edit_calculator_input(&t, CALCULATOR, "A1", "4").unwrap();
        assert!(
            review
                .apply(0, 10, Some(&source), &edited, CALCULATOR)
                .is_err()
        );
        assert!(
            review
                .apply(0, 10, Some(&source), &t, &format!("{CALCULATOR} "))
                .is_err()
        );
        assert!(CalculatorReview::prepare(1, 11, Some(&source), &t, CALCULATOR).is_err());
        let new = CalculatorReview::prepare(0, 10, None, &t, CALCULATOR).unwrap();
        assert!(new.apply(0, 10, Some(&source), &t, CALCULATOR).is_err());
        assert_eq!(
            review
                .apply(0, 10, Some(&source), &t, CALCULATOR)
                .unwrap()
                .rows[0],
            ["2", "6", "8"]
        );
    }

    #[test]
    fn calculator_late_arithmetic_errors_leave_every_original_cell_unchanged() {
        let t = table();
        for expression in ["B1/0", "B1/-0", "B1*1e308", "B1+A2"] {
            let raw = serde_json::json!([
                {"cell":"B1", "expression":"A1*3"},
                {"cell":"C1", "expression":expression}
            ])
            .to_string();
            assert!(
                CalculatorReview::prepare(0, 10, None, &t, &raw).is_err(),
                "{expression}"
            );
            assert!(recalculate(&t, &raw).is_err());
            assert_eq!(t, table());
        }
    }

    #[test]
    fn calculator_saved_formulas_reopen_edit_recalculate_and_export() {
        use crate::table_store;
        use rusqlite::Connection;
        // A disposable file permits a real close/reopen without touching a workspace.
        struct Temporary(std::path::PathBuf);
        impl Drop for Temporary {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("tara-sr151-{}-{stamp}.sqlite3", std::process::id()));
        drop(
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap(),
        );
        let temporary = Temporary(path);
        let mut c = Connection::open(&temporary.0).unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        table_store::migrate(&tx).unwrap();
        let draft = table();
        let review = CalculatorReview::prepare(0, 10, None, &draft, CALCULATOR).unwrap();
        let calculated = review.apply(0, 10, None, &draft, CALCULATOR).unwrap();
        table_store::save_with_formulas(
            &tx,
            0,
            10,
            None,
            "Calculator",
            &calculated,
            Some(CALCULATOR),
        )
        .unwrap();
        tx.commit().unwrap();
        drop(c);
        let mut c = Connection::open(&temporary.0).unwrap();
        let saved = table_store::list(&c, 0).unwrap().remove(0);
        assert_eq!(saved.formulas.as_deref(), Some(CALCULATOR));
        assert_eq!(saved.data.rows[0], ["2", "6", "8"]);
        let raw = saved.formulas.as_deref().unwrap();
        let draft = edit_calculator_input(&saved.data, raw, "A1", "4").unwrap();
        let tx = c.transaction().unwrap();
        assert!(
            table_store::save_with_formulas(
                &tx,
                0,
                10,
                Some(&saved),
                "Calculator",
                &draft,
                Some(raw)
            )
            .is_err()
        );
        let review = CalculatorReview::prepare(0, 10, Some(&saved), &draft, raw).unwrap();
        let result = review.apply(0, 10, Some(&saved), &draft, raw).unwrap();
        assert!(
            table_store::save_with_formulas(
                &tx,
                1,
                11,
                Some(&saved),
                "Calculator",
                &result,
                Some(raw)
            )
            .is_err()
        );
        table_store::save_with_formulas(&tx, 0, 10, Some(&saved), "Calculator", &result, Some(raw))
            .unwrap();
        assert!(
            table_store::save_with_formulas(
                &tx,
                0,
                10,
                Some(&saved),
                "Calculator",
                &result,
                Some(raw)
            )
            .is_err()
        );
        let current = table_store::list(&tx, 0).unwrap().remove(0);
        assert!(review.apply(0, 10, Some(&current), &draft, raw).is_err());
        tx.commit().unwrap();
        drop(c);
        let c = Connection::open(&temporary.0).unwrap();
        let reopened = table_store::list(&c, 0).unwrap().remove(0);
        assert_eq!(reopened.revision, saved.revision + 1);
        assert_eq!(reopened.formulas.as_deref(), Some(CALCULATOR));
        assert_eq!(reopened.data.rows[0], ["4", "12", "16"]);
        assert_eq!(reopened.data.to_csv().unwrap(), "A,B,C\r\n4,12,16\r\n");
        assert!(!crate::office_export::xlsx(&reopened).unwrap().is_empty());
    }
}
