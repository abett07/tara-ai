//! Exact reviewed derivative of a local table draft. No source overwrite.
use crate::{
    app::State,
    artifact_table::ArtifactTable,
    table_store::{self, Table},
    workspace::Section,
};
use rusqlite::{Connection, Transaction, params};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub source: Option<Table>,
    pub title: String,
    pub raw: String,
    pub output: ArtifactTable,
    pub changed: usize,
    pub removed: usize,
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    source: Option<&Table>,
    title: &str,
    raw: &str,
) -> rusqlite::Result<Review> {
    if !c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?||title.is_empty()||title.trim()!=title||title.len()>140||title.chars().any(char::is_control){return Err(invalid());}
    if let Some(t) = source {
        if t.bot != bot || t.formulas.is_some() || !table_store::list(c, bot)?.contains(t) {
            return Err(invalid());
        }
    }
    let t = table_store::parse(raw).map_err(|_| invalid())?;
    let cleaned = crate::table_clean::clean_table(t.rows).map_err(|_| invalid())?;
    let columns = t
        .columns
        .iter()
        .map(|v| v.trim().to_owned())
        .collect::<Vec<_>>();
    let changed = cleaned.changed_cells
        + columns
            .iter()
            .zip(&t.columns)
            .filter(|(a, b)| a != b)
            .count();
    if changed == 0 && cleaned.removed_rows == 0 {
        return Err(invalid());
    }
    let output = ArtifactTable::new(columns, cleaned.rows).map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        source: source.cloned(),
        title: title.into(),
        raw: raw.into(),
        output,
        changed,
        removed: cleaned.removed_rows,
    })
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_cleaning_receipts(table_id INTEGER PRIMARY KEY REFERENCES local_table_artifacts(id) ON DELETE CASCADE,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,source_id INTEGER,source_revision INTEGER,input_digest TEXT NOT NULL CHECK(length(input_digest)=64),output_digest TEXT NOT NULL CHECK(length(output_digest)=64),changed_cells INTEGER NOT NULL,removed_rows INTEGER NOT NULL);")
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, r.source.as_ref(), &r.title, &r.raw)? != *r {
        return Err(invalid());
    }
    table_store::save_with_formulas(
        tx,
        bot,
        chat,
        None,
        &format!("Cleaned · {}", r.title),
        &r.output,
        None,
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_cleaning_receipts VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            id,
            bot,
            chat,
            r.source.as_ref().map(|s| s.id),
            r.source.as_ref().map(|s| s.revision),
            crate::library::digest(r.raw.as_bytes()),
            crate::library::digest(table_store::encode(&r.output).as_bytes()),
            r.changed,
            r.removed
        ],
    )?;
    Ok(id)
}
impl State {
    fn cleaning_ready(&self) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Artifact)
            && !self.current().archived
            && self.table_edit.as_ref().is_some_and(|(b, t)| {
                *b == self.active_bot_id() && t.as_ref().is_none_or(|t| t.formulas.is_none())
            })
            && self.formula_applied.is_none()
            && self.formula_input.text == "[]"
            && self.formula_preview.is_none()
            && self.table_cell.is_none()
            && self.table_header.is_none()
            && self.range_preview.is_none()
    }
    pub fn review_table_cleaning(&mut self) {
        self.cleaning_review = None;
        if !self.cleaning_ready() {
            self.table_notice =
                Some("Cleaning requires an owned formula-free draft with no pending edits.".into());
            return;
        }
        let (bot, source) = self.table_edit.as_ref().unwrap();
        match preview(
            self.store.as_ref().unwrap().connection(),
            *bot,
            self.current().id,
            source.as_ref(),
            self.table_title.text.trim(),
            &self.table_data.text,
        ) {
            Ok(r) => self.cleaning_review = Some((r, Instant::now() + Duration::from_secs(300))),
            Err(_) => {
                self.table_notice = Some(
                    "No cleaning changes, invalid input, or stale source. Original unchanged."
                        .into(),
                )
            }
        }
    }
    pub fn save_cleaned_copy(&mut self) {
        let Some((r, until)) = self.cleaning_review.take() else {
            return;
        };
        if !self.cleaning_ready()
            || self.active_bot_id() != r.bot
            || self.current().id != r.chat
            || self.table_edit.as_ref().unwrap().1 != r.source
            || self.table_title.text.trim() != r.title
            || self.table_data.text != r.raw
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, r.bot, r.chat, &r));
        if result.is_ok() {
            self.refresh_tables();
        }
        self.table_notice = Some(
            if result.is_ok() {
                "Reviewed cleaned copy saved to Spaces. Original and current draft unchanged."
            } else {
                "Source changed or capacity reached; no cleaned copy saved."
            }
            .into(),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Store;
    #[test]
    fn reviewed_cleaning_preserves_source_and_rejects_stale_formula_and_scope() {
        let path = std::env::temp_dir().join(format!(
            "tara-clean-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let raw = r#"{"columns":[" A ","B"],"rows":[[" x ","2"],[" ",""],["y","3"]]}"#;
        let t = table_store::parse(raw).unwrap();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, None, "Source", &t, None)
            .unwrap();
        s.open_section(Section::Spaces);
        let source = s.tables[0].clone();
        s.begin_table(Some(&source));
        s.review_table_cleaning();
        let r = &s.cleaning_review.as_ref().unwrap().0;
        assert_eq!((r.changed, r.removed), (3, 1));
        assert_eq!(r.output.columns, vec!["A", "B"]);
        assert_eq!(r.output.rows.len(), 2);
        s.table_data
            .replace_text(r#"{"columns":["A"],"rows":[["other"]]}"#);
        s.save_cleaned_copy();
        assert_eq!(s.tables.len(), 1);
        s.begin_table(Some(&source));
        s.review_table_cleaning();
        s.save_cleaned_copy();
        assert_eq!(s.tables.len(), 2);
        assert!(s.tables.contains(&source));
        let saved = s.tables.iter().find(|t| t.id != source.id).unwrap().clone();
        assert_eq!(saved.data.rows[0][0], "x");
        assert_eq!(s.table_edit.as_ref().unwrap().1.as_ref(), Some(&source));
        s.formula_input
            .replace_text(r#"[{"cell":"B1","expression":"1+1"}]"#);
        s.review_table_cleaning();
        assert!(s.cleaning_review.is_none());
        let mut changed = source.data.clone();
        changed.rows[0][0] = "new".into();
        s.begin_table(Some(&source));
        s.review_table_cleaning();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&source), "Source", &changed, None)
            .unwrap();
        s.save_cleaned_copy();
        assert_eq!(s.store.as_ref().unwrap().tables(bot).unwrap().len(), 2);
        let c = s.store.as_ref().unwrap().connection();
        assert!(preview(c, bot + 1, chat, None, "Foreign", raw).is_err());
        assert!(
            preview(
                c,
                bot,
                chat,
                None,
                "No change",
                &table_store::encode(&saved.data)
            )
            .is_err()
        );
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let c = s.store.as_ref().unwrap().connection();
        assert_eq!(c.query_row("SELECT source_id,source_revision,changed_cells,removed_rows FROM local_cleaning_receipts WHERE table_id=?",[saved.id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?))).unwrap(),(source.id,source.revision,3,1));
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
