//! Reviewed local planning table, with inert exact document revision links.
//! No calendar event, scheduler, agent assignment or publication authority.
use crate::{
    app::State,
    artifact_table::ArtifactTable,
    content_calendar::DraftStatus,
    content_calendar_template::{ContentSlot, build_content_table},
    structured_store::{self, Content},
    table_store::{self, Table},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn label(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.len() <= max
        && !s.chars().any(char::is_control)
        && crate::intelligence::safe_identity(s)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Draft,
    Reviewed,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    title: String,
    channel: String,
    date: String,
    role: String,
    status: Status,
    draft_id: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub row: usize,
    pub artifact: i64,
    pub revision: i64,
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub title: String,
    pub raw: String,
    pub table: ArtifactTable,
    pub links: Vec<Link>,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_content_plan_receipts(table_id INTEGER PRIMARY KEY REFERENCES local_table_artifacts(id) ON DELETE CASCADE,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,table_digest TEXT NOT NULL CHECK(length(table_digest)=64),link_count INTEGER NOT NULL CHECK(link_count BETWEEN 0 AND 50),links TEXT NOT NULL CHECK(length(links)<=16384));")
}
fn scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    title: &str,
    raw: &str,
) -> rusqlite::Result<Review> {
    if !scope(c, bot, chat)? || !label(title, 160) || raw.len() > 32768 {
        return Err(invalid());
    }
    let mut input: Vec<Input> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if input.is_empty() || input.len() > 50 {
        return Err(invalid());
    }
    let mut unique = BTreeSet::new();
    for v in &input {
        let date = v.date.parse::<jiff::civil::Date>().map_err(|_| invalid())?;
        if date.to_string() != v.date
            || !(1970..=2100).contains(&date.year())
            || !label(&v.title, 128)
            || !label(&v.channel, 64)
            || !label(&v.role, 128)
            || (v.status == Status::Reviewed && v.draft_id.is_none())
            || v.draft_id.is_some_and(|id| id <= 0)
            || !unique.insert((
                v.date.clone(),
                v.channel.clone(),
                v.title.clone(),
                v.role.clone(),
            ))
        {
            return Err(invalid());
        }
    }
    input.sort_by(|a, b| {
        (&a.date, &a.channel, &a.title, &a.role).cmp(&(&b.date, &b.channel, &b.title, &b.role))
    });
    let docs = structured_store::list(c, bot)?;
    let mut refs = Vec::new();
    let mut hashes = Vec::new();
    let mut links = Vec::new();
    for (i, v) in input.iter().enumerate() {
        if let Some(id) = v.draft_id {
            let doc = docs
                .iter()
                .find(|d| d.id == id && matches!(d.content, Content::Document(_)))
                .ok_or_else(invalid)?;
            let digest = crate::library::digest(doc.content.encode().as_bytes());
            refs.push(Some(format!("Document #{} r{}", id, doc.revision)));
            hashes.push(digest.clone());
            links.push(Link {
                row: i + 1,
                artifact: id,
                revision: doc.revision,
                digest,
            });
        } else {
            refs.push(None);
            hashes.push(String::new());
        }
    }
    let slots = input
        .iter()
        .zip(&refs)
        .map(|(v, r)| ContentSlot {
            title: &v.title,
            channel: &v.channel,
            date: &v.date,
            status: match v.status {
                Status::Draft => DraftStatus::Draft,
                Status::Reviewed => DraftStatus::Reviewed,
            },
            draft_reference: r.as_deref(),
        })
        .collect::<Vec<_>>();
    let mut table = build_content_table(&slots).map_err(|_| invalid())?;
    table.columns.insert(3, "Responsible role".into());
    table.columns[4] = "Planning status".into();
    table.columns.push("Draft SHA-256".into());
    for (i, row) in table.rows.iter_mut().enumerate() {
        row.insert(3, input[i].role.clone());
        row.push(hashes[i].clone());
    }
    table.validate().map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        title: title.into(),
        raw: raw.into(),
        table,
        links,
    })
}
fn table_digest(title: &str, data: &ArtifactTable) -> String {
    crate::library::digest(
        serde_json::to_vec(&(title, &data.columns, &data.rows))
            .expect("bounded strings")
            .as_slice(),
    )
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, &r.title, &r.raw)? != *r {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT content_plan_save")?;
    let result = (|| {
        table_store::save_with_formulas(tx, bot, chat, None, &r.title, &r.table, None)?;
        let id = tx.last_insert_rowid();
        let links = serde_json::to_string(&r.links).map_err(|_| invalid())?;
        tx.execute(
            "INSERT INTO local_content_plan_receipts VALUES(?,?,?,?,?,?)",
            params![
                id,
                bot,
                chat,
                table_digest(&r.title, &r.table),
                r.links.len(),
                links
            ],
        )?;
        Ok(id)
    })();
    match result {
        Ok(id) => {
            tx.execute_batch("RELEASE content_plan_save")?;
            Ok(id)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO content_plan_save; RELEASE content_plan_save")?;
            Err(e)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub table: i64,
    pub original: bool,
    pub links: usize,
    pub current: usize,
}
pub fn receipts(c: &Connection, bot: i64, tables: &[Table]) -> rusqlite::Result<Vec<Receipt>> {
    let mut q=c.prepare("SELECT table_id,table_digest,link_count,links FROM local_content_plan_receipts WHERE bot_id=? ORDER BY table_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, usize>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    let docs = structured_store::list(c, bot)?;
    let mut out = Vec::new();
    for (id, digest, count, raw) in rows {
        let t = tables
            .iter()
            .find(|t| t.id == id && t.bot == bot)
            .ok_or_else(invalid)?;
        if raw.len() > 16384 || count > 50 {
            return Err(invalid());
        }
        let links: Vec<Link> = serde_json::from_str(&raw).map_err(|_| invalid())?;
        let mut seen = BTreeSet::new();
        if links.len() != count
            || links.iter().any(|l| {
                !(1..=50).contains(&l.row)
                    || !seen.insert(l.row)
                    || l.artifact <= 0
                    || l.revision <= 0
                    || l.digest.len() != 64
                    || !l
                        .digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(invalid());
        }
        let original =
            t.revision == 1 && t.formulas.is_none() && table_digest(&t.title, &t.data) == digest;
        if original
            && links.iter().any(|l| {
                t.data.rows.get(l.row - 1).is_none_or(|row| {
                    row.get(5) != Some(&format!("Document #{} r{}", l.artifact, l.revision))
                        || row.get(6) != Some(&l.digest)
                })
            })
        {
            return Err(invalid());
        }
        if original
            && t.data
                .rows
                .iter()
                .filter(|row| {
                    row.get(5).is_some_and(|v| !v.is_empty())
                        || row.get(6).is_some_and(|v| !v.is_empty())
                })
                .count()
                != count
        {
            return Err(invalid());
        }
        let current = links
            .iter()
            .filter(|l| {
                docs.iter().any(|d| {
                    d.id == l.artifact
                        && d.revision == l.revision
                        && matches!(d.content, Content::Document(_))
                        && crate::library::digest(d.content.encode().as_bytes()) == l.digest
                })
            })
            .count();
        out.push(Receipt {
            table: id,
            original,
            links: count,
            current,
        });
    }
    Ok(out)
}
#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub title: TextEdit,
    pub input: TextEdit,
    pub review: Option<(Review, Instant)>,
    pub nonce: Option<String>,
    pub receipts: Vec<Receipt>,
}
impl Panel {
    pub fn clear_draft(&mut self) {
        self.open = false;
        self.title.replace_text("");
        self.input.replace_text("");
        self.review = None;
        self.nonce = None;
    }
}
impl State {
    pub fn begin_content_plan(&mut self) {
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        self.content_plan.clear_draft();
        self.content_plan.open = true;
        self.content_plan.title.replace_text("Content plan");
        self.content_plan.input.replace_text("[]");
    }
    pub fn review_content_plan(&mut self) {
        self.content_plan.review = None;
        self.content_plan.nonce = None;
        if !self.content_plan.open
            || !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
        {
            return;
        }
        let result = preview(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            self.content_plan.title.text.trim(),
            &self.content_plan.input.text,
        );
        match result{
            Ok(r)=>{
            let Ok(nonce)=crate::native_session_auth::nonce() else{self.table_notice=Some("Review token unavailable.".into());return;};
            self.content_plan.nonce=Some(nonce);
            self.content_plan.review=Some((r,Instant::now()+Duration::from_secs(300)));
            },
            Err(_)=>self.table_notice=Some("Content plan review rejected: check exact dates, labels, status, duplicate entries and owned document references.".into()),
        }
    }
    #[cfg(test)]
    pub fn save_content_plan(&mut self) {
        if let Some(nonce) = self.content_plan.nonce.clone() {
            self.confirm_content_plan(&nonce);
        }
    }
    pub fn confirm_content_plan(&mut self, nonce: &str) {
        if self.content_plan.nonce.as_deref() != Some(nonce) {
            return;
        }
        self.content_plan.nonce = None;
        let Some((r, until)) = self.content_plan.review.take() else {
            return;
        };
        if !self.content_plan.open
            || !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
            || Instant::now() >= until
            || r.title != self.content_plan.title.text.trim()
            || r.raw != self.content_plan.input.text
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, r.bot, r.chat, &r))
            .is_ok();
        if ok {
            self.content_plan.clear_draft();
        }
        self.refresh_tables();
        self.table_notice = Some(
            if ok {
                "Reviewed local content plan saved. No scheduling, assignment or publication."
            } else {
                "Plan or linked document changed; review again."
            }
            .into(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document_block_model::{BlockKind, Document, DocumentBlock},
        storage::Store,
    };
    #[test]
    fn reviewed_content_plan_exact_links_stale_review_and_reopen() {
        let path = std::env::temp_dir().join(format!(
            "tara-content-plan-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let content = Content::Document(Document {
            title: "Synthetic campaign draft".into(),
            blocks: vec![DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: "Synthetic draft copy not published.".into(),
            }],
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &content)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!([
            {"title":"Campaign follow-up","channel":"Newsletter","date":"2027-02-08","role":"Editor","status":"reviewed","draft_id":doc.id},
            {"title":"Campaign outline","channel":"Blog","date":"2027-02-01","role":"Writer","status":"draft"}
        ]).to_string();
        let c = s.store.as_ref().unwrap().connection();
        assert!(preview(c, bot + 1, chat, "Plan", &raw).is_err());
        assert!(preview(c, bot, chat + 1, "Plan", &raw).is_err());
        assert!(
            preview(
                c,
                bot,
                chat,
                "Plan",
                &raw.replace("2027-02-08", "2027-02-30")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                "Plan",
                &raw.replace("\"reviewed\"", "\"published\"")
            )
            .is_err()
        );
        let mut missing: serde_json::Value = serde_json::from_str(&raw).unwrap();
        missing[0]["draft_id"] = serde_json::json!(999999);
        assert!(preview(c, bot, chat, "Plan", &missing.to_string()).is_err());
        missing[0]["draft_id"] = serde_json::Value::Null;
        assert!(preview(c, bot, chat, "Plan", &missing.to_string()).is_err());
        let review = preview(c, bot, chat, "Plan", &raw).unwrap();
        assert_eq!(review.table.rows[0][2], "2027-02-01");
        assert_eq!(review.table.rows[1][3], "Editor");
        assert_eq!(review.links[0].row, 2);
        assert_eq!(review.links[0].revision, 1);
        let mut duplicate: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();
        duplicate.push(duplicate[0].clone());
        assert!(
            preview(
                c,
                bot,
                chat,
                "Plan",
                &serde_json::to_string(&duplicate).unwrap()
            )
            .is_err()
        );
        s.open_section(Section::Spaces);
        s.begin_content_plan();
        s.content_plan.input.replace_text(&raw);
        s.review_content_plan();
        let stale_nonce = s.content_plan.nonce.clone().unwrap();
        s.review_content_plan();
        let fresh_nonce = s.content_plan.nonce.clone().unwrap();
        assert_ne!(stale_nonce, fresh_nonce);
        s.confirm_content_plan(&stale_nonce);
        assert_eq!(s.content_plan.nonce.as_deref(), Some(fresh_nonce.as_str()));
        assert!(s.content_plan.review.is_some());
        assert!(s.tables.is_empty());
        assert!(s.content_plan.review.is_some());
        s.content_plan.title.replace_text("Changed plan");
        s.save_content_plan();
        assert!(s.tables.is_empty());
        s.review_content_plan();
        let mut revised = content.clone();
        if let Content::Document(v) = &mut revised {
            v.title = "Revised campaign copy".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &revised)
            .unwrap();
        s.save_content_plan();
        assert!(s.tables.is_empty());
        s.review_content_plan();
        assert_eq!(
            s.content_plan.review.as_ref().unwrap().0.links[0].revision,
            2
        );
        let review = s.content_plan.review.as_ref().unwrap().0.clone();
        let st = s.store.as_mut().unwrap();
        st.connection().execute_batch("CREATE TRIGGER fixture_plan_receipt_failure BEFORE INSERT ON local_content_plan_receipts BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        st.intelligence_write(|tx| {
            assert!(save(tx, bot, chat, &review).is_err());
            assert!(table_store::list(tx, bot)?.is_empty());
            Ok(())
        })
        .unwrap();
        st.connection()
            .execute_batch("DROP TRIGGER fixture_plan_receipt_failure")
            .unwrap();
        assert!(table_store::list(st.connection(), bot).unwrap().is_empty());
        let accepted_nonce = s.content_plan.nonce.clone().unwrap();
        s.save_content_plan();
        s.confirm_content_plan(&accepted_nonce);
        assert_eq!(s.tables.len(), 1);
        let table = s.tables[0].clone();
        assert!(
            table
                .data
                .to_csv()
                .unwrap()
                .contains(&format!("Document #{} r2", doc.id))
        );
        assert!(
            table
                .data
                .rows
                .iter()
                .flatten()
                .all(|v| !v.contains("Synthetic draft copy"))
        );
        assert_eq!(
            s.content_plan.receipts[0],
            Receipt {
                table: table.id,
                original: true,
                links: 1,
                current: 1
            }
        );
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .schedules()
                .unwrap()
                .valid
                .is_empty()
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.tables[0], table);
        assert!(s.content_plan.receipts[0].original);
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &content)
            .unwrap();
        s.refresh_tables();
        assert_eq!(s.content_plan.receipts[0].current, 0);
        let mut changed = table.data.clone();
        changed.rows[0][3] = "Different role".into();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&table), &table.title, &changed, None)
            .unwrap();
        s.refresh_tables();
        assert!(!s.content_plan.receipts[0].original);
        assert_eq!(s.content_plan.receipts[0].current, 0);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
