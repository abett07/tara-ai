//! Agent-owned local tables and reviewed formula definitions.
use crate::artifact_table::ArtifactTable;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

const MAX_JSON: usize = 512 * 1024;
const MAX_TABLES: i64 = 32;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
}
pub fn parse(raw: &str) -> Result<ArtifactTable, String> {
    if raw.len() > MAX_JSON {
        return Err("Table JSON exceeds the input limit.".into());
    }
    let data: Data = serde_json::from_str(raw).map_err(|_| {
        "Enter a JSON object containing columns and rows (strings only).".to_owned()
    })?;
    ArtifactTable::new(data.columns, data.rows)
}
pub fn encode(table: &ArtifactTable) -> String {
    serde_json::json!({"columns":table.columns,"rows":table.rows}).to_string()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub title: String,
    pub data: ArtifactTable,
    pub formulas: Option<String>,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS local_table_artifacts(
        id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,
        revision INTEGER NOT NULL CHECK(revision>0),title TEXT NOT NULL,
        data TEXT NOT NULL CHECK(length(data)<=524288)
    ); CREATE TABLE IF NOT EXISTS local_table_formulas(table_id INTEGER PRIMARY KEY REFERENCES local_table_artifacts(id) ON DELETE CASCADE,revision INTEGER NOT NULL CHECK(revision>0),definitions TEXT NOT NULL CHECK(length(definitions)<=65536));",
    )
}
fn valid_title(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= 160 && !s.chars().any(char::is_control)
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Table> {
    let raw: String = r.get(4)?;
    let t = Table {
        id: r.get(0)?,
        bot: r.get(1)?,
        revision: r.get(2)?,
        title: r.get(3)?,
        data: parse(&raw).map_err(|_| invalid())?,
        formulas: r.get(5)?,
    };
    if t.id <= 0 || t.revision <= 0 || !valid_title(&t.title) {
        return Err(invalid());
    }
    let formula_revision: Option<i64> = r.get(6)?;
    if let Some(raw) = &t.formulas {
        if formula_revision != Some(t.revision) || !consistent(&t.data, raw) {
            return Err(invalid());
        }
    } else if formula_revision.is_some() {
        return Err(invalid());
    }
    Ok(t)
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Table>> {
    let mut q=c.prepare("SELECT t.id,t.bot_id,t.revision,t.title,t.data,f.definitions,f.revision FROM local_table_artifacts t LEFT JOIN local_table_formulas f ON f.table_id=t.id WHERE t.bot_id=? ORDER BY t.id DESC LIMIT 33")?;
    let rows = q
        .query_map([bot], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > MAX_TABLES as usize {
        return Err(invalid());
    }
    Ok(rows)
}
fn consistent(data: &ArtifactTable, raw: &str) -> bool {
    crate::table_formula::Preview::prepare(data, raw)
        .and_then(|p| p.apply(data, raw))
        .is_ok_and(|calculated| calculated == *data)
}
#[cfg(test)]
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Table>,
    title: &str,
    data: &ArtifactTable,
) -> rusqlite::Result<()> {
    save_with_formulas(
        tx,
        bot,
        chat,
        expected,
        title,
        data,
        expected.and_then(|t| t.formulas.as_deref()),
    )
}
pub fn save_with_formulas(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Table>,
    title: &str,
    data: &ArtifactTable,
    formulas: Option<&str>,
) -> rusqlite::Result<()> {
    if formulas.is_some_and(|raw| !consistent(data, raw)) {
        return Err(invalid());
    }
    if !crate::runs::owner_exists(tx, bot, chat)? || !valid_title(title) || data.validate().is_err()
    {
        return Err(invalid());
    }
    let raw = encode(data);
    if raw.len() > MAX_JSON {
        return Err(invalid());
    }
    let (id, revision) = if let Some(e) = expected {
        let current=tx.query_row("SELECT t.id,t.bot_id,t.revision,t.title,t.data,f.definitions,f.revision FROM local_table_artifacts t LEFT JOIN local_table_formulas f ON f.table_id=t.id WHERE t.id=? AND t.bot_id=?",params![e.id,bot],row).optional()?;
        if current.as_ref() != Some(e) || e.bot != bot {
            return Err(invalid());
        }
        let next = e.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute("UPDATE local_table_artifacts SET revision=?,title=?,data=? WHERE id=? AND bot_id=? AND revision=?",params![next,title,raw,e.id,bot,e.revision])?!=1{return Err(invalid());}
        (e.id, next)
    } else {
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM local_table_artifacts WHERE bot_id=?",
            [bot],
            |r| r.get(0),
        )?;
        if count >= MAX_TABLES {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_table_artifacts(bot_id,revision,title,data) VALUES(?,1,?,?)",
            params![bot, title, raw],
        )?;
        (tx.last_insert_rowid(), 1)
    };
    if let Some(raw) = formulas {
        tx.execute("INSERT INTO local_table_formulas(table_id,revision,definitions) VALUES(?,?,?) ON CONFLICT(table_id) DO UPDATE SET revision=excluded.revision,definitions=excluded.definitions",params![id,revision,raw])?;
    } else {
        tx.execute("DELETE FROM local_table_formulas WHERE table_id=?", [id])?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persisted_formulas_require_consistent_values_and_exact_revision() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let t = parse(r#"{"columns":["Input","Output"],"rows":[["2","6"]]}"#).unwrap();
        let formulas = r#"[{"cell":"B1","expression":"A1*3"}]"#;
        save_with_formulas(&tx, 0, 10, None, "Formula", &t, Some(formulas)).unwrap();
        let old = list(&tx, 0).unwrap().remove(0);
        assert_eq!(old.formulas.as_deref(), Some(formulas));
        let mut draft = t.clone();
        draft.rows[0][0] = "4".into();
        assert!(save(&tx, 0, 10, Some(&old), "Formula", &draft).is_err());
        assert!(save_with_formulas(&tx, 1, 11, Some(&old), "Wrong", &t, Some(formulas)).is_err());
        let p = crate::table_formula::Preview::prepare(&draft, formulas).unwrap();
        let result = p.apply(&draft, formulas).unwrap();
        assert_eq!(result.rows[0][1], "12");
        save(&tx, 0, 10, Some(&old), "Recalculated", &result).unwrap();
        assert!(save_with_formulas(&tx, 0, 10, Some(&old), "Stale", &t, None).is_err());
        let current = list(&tx, 0).unwrap().remove(0);
        assert_eq!(current.formulas.as_deref(), Some(formulas));
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0], current);
        let tx = c.transaction().unwrap();
        save_with_formulas(&tx, 0, 10, Some(&current), "Static", &result, None).unwrap();
        assert!(list(&tx, 0).unwrap()[0].formulas.is_none());
    }
    #[test]
    fn table_json_is_strict_and_roundtrips() {
        let t = parse(r#"{"columns":["Task","Status"],"rows":[["Draft","Open"]]}"#).unwrap();
        assert_eq!(parse(&encode(&t)).unwrap(), t);
        assert!(parse(r#"{"columns":["x"],"rows":[[2]]}"#).is_err());
        assert!(parse(r#"{"columns":["x"],"rows":[],"extra":1}"#).is_err());
    }

    #[test]
    fn save_is_owner_and_snapshot_scoped() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let t = parse(r#"{"columns":["Task"],"rows":[["Draft"]]}"#).unwrap();
        assert!(save(&tx, 0, 11, None, "Private", &t).is_err());
        save(&tx, 0, 10, None, "Private", &t).unwrap();
        let old = list(&tx, 0).unwrap().remove(0);
        assert!(list(&tx, 1).unwrap().is_empty());
        assert!(save(&tx, 1, 11, Some(&old), "Wrong", &t).is_err());
        save(&tx, 0, 10, Some(&old), "Updated", &t).unwrap();
        assert!(save(&tx, 0, 10, Some(&old), "Stale", &t).is_err());
        tx.commit().unwrap();
        let latest = list(&c, 0).unwrap().remove(0);
        assert_eq!(
            (latest.id, latest.revision, latest.title),
            (old.id, 2, "Updated".into())
        );
    }
}
