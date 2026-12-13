//! Explicit synthetic fixture projection, not a Google API adapter.
use crate::{
    app::State,
    artifact_table::ArtifactTable,
    document_block_model::{BlockKind, Document, DocumentBlock},
    structured_store::{self, Content},
    table_store,
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use serde::Deserialize;
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    fixture_id: String,
    revision: u32,
    payload: Payload,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Payload {
    DriveDocument {
        title: String,
        paragraphs: Vec<String>,
    },
    SheetsTable {
        title: String,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Projection {
    Doc(Content),
    Table(String, ArtifactTable),
}
impl Projection {
    fn kind(&self) -> &'static str {
        match self {
            Self::Doc(_) => "drive_document",
            Self::Table(..) => "sheets_table",
        }
    }
    fn digest(&self) -> String {
        match self {
            Self::Doc(d) => crate::library::digest(d.encode().as_bytes()),
            Self::Table(title, t) => crate::library::digest(
                serde_json::to_vec(&(title, &t.columns, &t.rows))
                    .unwrap()
                    .as_slice(),
            ),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub raw: String,
    pub fixture: String,
    pub revision: u32,
    pub projected: Projection,
    pub digest: String,
}
fn valid_text(s: &str) -> bool {
    crate::intelligence::safe_identity(s)
}
fn scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
pub fn preview(c: &Connection, bot: i64, chat: i64, raw: &str) -> rusqlite::Result<Review> {
    if raw.len() > 128 * 1024 || !scope(c, bot, chat)? {
        return Err(invalid());
    }
    let e: Envelope = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !e.fixture_id.starts_with("synthetic-")
        || e.fixture_id.len() < 11
        || e.fixture_id.len() > 64
        || !e
            .fixture_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || e.revision == 0
    {
        return Err(invalid());
    }
    let title = |s: &str| -> rusqlite::Result<String> {
        if s.trim() != s
            || s.is_empty()
            || !valid_text(s)
            || s.chars().any(char::is_control)
            || s.len() > 115
        {
            return Err(invalid());
        }
        Ok(format!("Synthetic fixture · {s}"))
    };
    let projected = match e.payload {
        Payload::DriveDocument {
            title: t,
            paragraphs,
        } => {
            if paragraphs.is_empty()
                || paragraphs.len() > 98
                || paragraphs.iter().any(|p| !valid_text(p))
            {
                return Err(invalid());
            }
            let mut blocks = vec![DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: format!(
                    "Synthetic local fixture {} revision {}. Not retrieved from Google Drive. No provider connection.",
                    e.fixture_id, e.revision
                ),
            }];
            blocks.extend(
                paragraphs
                    .into_iter()
                    .enumerate()
                    .map(|(i, text)| DocumentBlock {
                        id: i as i64 + 2,
                        kind: BlockKind::Paragraph,
                        text,
                    }),
            );
            let d = Content::Document(Document {
                title: title(&t)?,
                blocks,
            });
            d.validate().map_err(|_| invalid())?;
            Projection::Doc(d)
        }
        Payload::SheetsTable {
            title: t,
            columns,
            rows,
        } => {
            if columns
                .iter()
                .chain(rows.iter().flatten())
                .any(|s| !valid_text(s) || s.trim_start().starts_with('='))
            {
                return Err(invalid());
            }
            Projection::Table(
                title(&t)?,
                ArtifactTable::new(columns, rows).map_err(|_| invalid())?,
            )
        }
    };
    Ok(Review {
        bot,
        chat,
        raw: raw.into(),
        fixture: e.fixture_id,
        revision: e.revision,
        projected,
        digest: crate::library::digest(raw.as_bytes()),
    })
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_drive_sheet_fixture_receipts(bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,fixture_id TEXT NOT NULL,fixture_revision INTEGER NOT NULL,kind TEXT NOT NULL CHECK(kind IN('drive_document','sheets_table')),artifact_id INTEGER NOT NULL,source_digest TEXT NOT NULL CHECK(length(source_digest)=64),projection_digest TEXT NOT NULL CHECK(length(projection_digest)=64),PRIMARY KEY(bot_id,fixture_id,fixture_revision),UNIQUE(kind,artifact_id));")
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, &r.raw)? != *r {
        return Err(invalid());
    }
    if tx.query_row(
        "SELECT count(*) FROM local_drive_sheet_fixture_receipts WHERE bot_id=?",
        [bot],
        |r| r.get::<_, i64>(0),
    )? >= 64
    {
        return Err(invalid());
    }
    match &r.projected {
        Projection::Doc(d) => structured_store::save(tx, bot, chat, None, d)?,
        Projection::Table(title, t) => {
            table_store::save_with_formulas(tx, bot, chat, None, title, t, None)?
        }
    }
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_drive_sheet_fixture_receipts VALUES(?,?,?,?,?,?,?,?)",
        params![
            bot,
            chat,
            r.fixture,
            r.revision,
            r.projected.kind(),
            id,
            r.digest,
            r.projected.digest()
        ],
    )?;
    Ok(id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub fixture: String,
    pub revision: u32,
    pub kind: String,
    pub id: i64,
    pub original: bool,
    pub digest: String,
}
pub fn receipts(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Receipt>> {
    let docs = structured_store::list(c, bot)?;
    let tables = table_store::list(c, bot)?;
    let mut q=c.prepare("SELECT fixture_id,fixture_revision,kind,artifact_id,source_digest,projection_digest FROM local_drive_sheet_fixture_receipts WHERE bot_id=? ORDER BY artifact_id LIMIT 65")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u32>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Err(invalid());
    }
    let mut out = vec![];
    for (fixture, revision, kind, id, digest, projected) in rows {
        let original = match kind.as_str() {
            "drive_document" => docs.iter().find(|d| d.id == id).is_some_and(|d| {
                d.revision == 1 && Projection::Doc(d.content.clone()).digest() == projected
            }),
            "sheets_table" => tables.iter().find(|t| t.id == id).is_some_and(|t| {
                t.revision == 1
                    && t.formulas.is_none()
                    && Projection::Table(t.title.clone(), t.data.clone()).digest() == projected
            }),
            _ => return Err(invalid()),
        };
        out.push(Receipt {
            fixture,
            revision,
            kind,
            id,
            original,
            digest,
        });
    }
    Ok(out)
}
#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub input: TextEdit,
    pub review: Option<(Review, Instant)>,
    pub receipts: Vec<Receipt>,
}
impl Panel {
    pub fn clear_draft(&mut self) {
        self.open = false;
        self.input.replace_text("");
        self.review = None;
    }
}
impl State {
    pub fn begin_drive_sheet_fixture(&mut self) {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
        {
            return;
        }
        self.drive_sheet_fixture.clear_draft();
        self.drive_sheet_fixture.open = true;
        self.drive_sheet_fixture.input.replace_text(r#"{"fixture_id":"synthetic-example","revision":1,"payload":{"kind":"drive_document","title":"Example","paragraphs":["Synthetic example text"]}}"#);
    }
    pub fn review_drive_sheet_fixture(&mut self) {
        self.drive_sheet_fixture.review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || !self.drive_sheet_fixture.open
            || self.current().archived
        {
            return;
        }
        match preview(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            &self.drive_sheet_fixture.input.text,
        ) {
            Ok(r) => {
                self.drive_sheet_fixture.review =
                    Some((r, Instant::now() + Duration::from_secs(300)))
            }
            Err(_) => {
                self.connector_policy_notice = Some(
                    "Invalid synthetic fixture. No import or provider request performed.".into(),
                )
            }
        }
    }
    pub fn save_drive_sheet_fixture(&mut self) {
        let Some((r, until)) = self.drive_sheet_fixture.review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.active_bot_id() != r.bot
            || self.current().id != r.chat
            || self.drive_sheet_fixture.input.text != r.raw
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
            self.drive_sheet_fixture.clear_draft();
        }
        self.refresh_tables();
        self.connector_policy_notice = Some(
            if result.is_ok() {
                "Synthetic local artifact imported into Spaces. No Google access."
            } else {
                "Fixture revision already imported or changed; no artifact created."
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
    fn synthetic_fixture_exact_review_import_replay_and_reopen() {
        let path = std::env::temp_dir().join(format!(
            "tara-drive-sheet-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let doc = r#"{"fixture_id":"synthetic-doc","revision":1,"payload":{"kind":"drive_document","title":"Fixture memo","paragraphs":["Synthetic paragraph"]}}"#;
        let sheet = r#"{"fixture_id":"synthetic-sheet","revision":1,"payload":{"kind":"sheets_table","title":"Fixture grid","columns":["Label","Count"],"rows":[["A","2"],["B","3"]]}}"#;
        let c = s.store.as_ref().unwrap().connection();
        assert!(preview(c, bot + 1, chat, doc).is_err());
        assert!(preview(c, bot, chat + 1, doc).is_err());
        for raw in [
            doc.replace("synthetic-doc", "remote-doc"),
            doc.replace("\"revision\":1", "\"revision\":0"),
            doc.replace("\"revision\":1", "\"revision\":1,\"token\":\"fake\""),
            sheet.replace("\"2\"", "\"=1+1\""),
            sheet.replace("\"2\"", "2"),
            sheet.replace("\"A\",\"2\"", "\"A\""),
        ] {
            assert!(preview(c, bot, chat, &raw).is_err(), "{raw}");
        }
        s.open_connectors();
        s.begin_drive_sheet_fixture();
        s.drive_sheet_fixture.input.replace_text(doc);
        s.review_drive_sheet_fixture();
        assert!(s.drive_sheet_fixture.review.is_some());
        assert!(s.structured_artifacts.is_empty());
        s.drive_sheet_fixture.input.replace_text(sheet);
        s.save_drive_sheet_fixture();
        assert!(s.tables.is_empty());
        s.drive_sheet_fixture.input.replace_text(doc);
        s.review_drive_sheet_fixture();
        s.save_drive_sheet_fixture();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert!(
            s.structured_artifacts[0]
                .content
                .encode()
                .contains("Not retrieved from Google Drive")
        );
        s.begin_drive_sheet_fixture();
        s.drive_sheet_fixture.input.replace_text(doc);
        s.review_drive_sheet_fixture();
        s.save_drive_sheet_fixture();
        assert_eq!(s.structured_artifacts.len(), 1);
        s.begin_drive_sheet_fixture();
        s.drive_sheet_fixture.input.replace_text(sheet);
        s.review_drive_sheet_fixture();
        s.save_drive_sheet_fixture();
        assert_eq!(s.tables.len(), 1);
        assert!(s.tables[0].formulas.is_none());
        assert_eq!(s.drive_sheet_fixture.receipts.len(), 2);
        assert!(s.drive_sheet_fixture.receipts.iter().all(|r| r.original));
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .connector_grants(bot)
                .unwrap()
                .is_empty()
        );
        let saved = s.tables[0].clone();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.tables[0], saved);
        assert_eq!(s.drive_sheet_fixture.receipts.len(), 2);
        let mut changed = saved.data.clone();
        changed.rows[0][1] = "4".into();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&saved), &saved.title, &changed, None)
            .unwrap();
        s.refresh_tables();
        assert!(
            !s.drive_sheet_fixture
                .receipts
                .iter()
                .find(|r| r.kind == "sheets_table")
                .unwrap()
                .original
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
