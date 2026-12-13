//! Local organization-level planning from explicitly supplied owned documents.
//! No contact discovery, send, assignment, scheduling, or CRM transport.
use crate::{
    app::State,
    artifact_table::ArtifactTable,
    structured_store::{self, Content, Record},
    table_store::{self, Table},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Research,
    Qualified,
    DraftReviewed,
    FollowUpPlanned,
}
impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Research => "Research",
            Self::Qualified => "Qualified (user assessment)",
            Self::DraftReviewed => "Draft reviewed (not sent)",
            Self::FollowUpPlanned => "Follow-up planned (not scheduled)",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    organization: String,
    status: Status,
    source_id: i64,
    source_excerpt: String,
    draft_id: Option<i64>,
    outreach_excerpt: Option<String>,
    next_step: String,
    follow_up: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: i64,
    pub revision: i64,
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub raw: String,
    pub title: String,
    pub table: ArtifactTable,
    pub links: Vec<Link>,
}
fn valid(s: &str, max: usize, multiline: bool) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.len() <= max
        && s.chars()
            .all(|c| !c.is_control() || (multiline && matches!(c, '\n' | '\t')))
        && crate::intelligence::safe_identity(s)
}
fn link(d: &Record) -> Link {
    Link {
        id: d.id,
        revision: d.revision,
        digest: crate::library::digest(d.content.encode().as_bytes()),
    }
}
fn select(docs: &[Record], id: i64, excerpt: &str) -> rusqlite::Result<Link> {
    if !valid(excerpt, 1000, true) {
        return Err(invalid());
    }
    let d = docs.iter().find(|d| d.id == id).ok_or_else(invalid)?;
    let Content::Document(doc) = &d.content else {
        return Err(invalid());
    };
    if !doc.blocks.iter().any(|b| b.text.contains(excerpt)) {
        return Err(invalid());
    }
    Ok(link(d))
}
fn reference(l: &Link) -> String {
    format!("Document #{} r{} · SHA-256 {}", l.id, l.revision, l.digest)
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    title: &str,
    raw: &str,
) -> rusqlite::Result<Review> {
    if !valid(title,140,false)||raw.len()>32768||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let input: Vec<Input> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if input.is_empty() || input.len() > 20 {
        return Err(invalid());
    }
    let docs = structured_store::list(c, bot)?;
    let mut seen = BTreeSet::new();
    let mut links = vec![];
    let mut rows = vec![];
    for i in input {
        if !valid(&i.organization, 160, false)
            || !valid(&i.next_step, 500, true)
            || !seen.insert(i.organization.to_lowercase())
        {
            return Err(invalid());
        }
        if let Some(d) = &i.follow_up {
            let date = d.parse::<jiff::civil::Date>().map_err(|_| invalid())?;
            if date.to_string() != *d || !(1970..=2100).contains(&date.year()) {
                return Err(invalid());
            }
        }
        if i.status == Status::FollowUpPlanned && i.follow_up.is_none() {
            return Err(invalid());
        }
        let source = select(&docs, i.source_id, &i.source_excerpt)?;
        let draft = match (i.draft_id, i.outreach_excerpt.as_deref()) {
            (None, None) if i.status != Status::DraftReviewed => None,
            (Some(id), Some(excerpt)) if id != i.source_id => Some(select(&docs, id, excerpt)?),
            _ => return Err(invalid()),
        };
        let source_ref = reference(&source);
        let draft_ref = draft.as_ref().map(reference).unwrap_or_default();
        for l in std::iter::once(source).chain(draft) {
            if !links.contains(&l) {
                links.push(l);
            }
        }
        rows.push(vec![
            i.organization,
            i.status.label().into(),
            source_ref,
            i.source_excerpt,
            draft_ref,
            i.outreach_excerpt.unwrap_or_default(),
            i.next_step,
            i.follow_up.unwrap_or_default(),
        ]);
    }
    let table = ArtifactTable::new(
        [
            "Organization",
            "Local planning status",
            "Research reference",
            "Selected research (unverified)",
            "Outreach reference",
            "Exact outreach draft (not sent)",
            "User next step",
            "Civil follow-up date",
        ]
        .map(String::from)
        .to_vec(),
        rows,
    )
    .map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        raw: raw.into(),
        title: title.into(),
        table,
        links,
    })
}
fn digest(title: &str, t: &ArtifactTable) -> String {
    crate::library::digest(
        serde_json::to_vec(&(title, &t.columns, &t.rows))
            .unwrap()
            .as_slice(),
    )
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_prospect_plan_receipts(table_id INTEGER PRIMARY KEY REFERENCES local_table_artifacts(id) ON DELETE CASCADE,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,table_digest TEXT NOT NULL CHECK(length(table_digest)=64),links TEXT NOT NULL CHECK(length(links)<=16384),link_count INTEGER NOT NULL CHECK(link_count BETWEEN 1 AND 40));")
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, &r.title, &r.raw)? != *r {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT prospect_plan_save")?;
    let result = (|| {
        let title = format!("Prospect plan · {}", r.title);
        table_store::save_with_formulas(tx, bot, chat, None, &title, &r.table, None)?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO local_prospect_plan_receipts VALUES(?,?,?,?,?,?)",
            params![
                id,
                bot,
                chat,
                digest(&title, &r.table),
                serde_json::to_string(&r.links).map_err(|_| invalid())?,
                r.links.len()
            ],
        )?;
        Ok(id)
    })();
    match result {
        Ok(id) => {
            tx.execute_batch("RELEASE prospect_plan_save")?;
            Ok(id)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO prospect_plan_save; RELEASE prospect_plan_save")?;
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
    pub retained_original: bool,
    pub retained_links: usize,
}
pub fn receipts(c: &Connection, bot: i64, tables: &[Table]) -> rusqlite::Result<Vec<Receipt>> {
    use crate::reviewed_local_report::{digest_valid, retained_document};
    if table_store::list(c, bot)? != tables {
        return Err(invalid());
    }
    let docs = structured_store::list(c, bot)?;
    let mut q=c.prepare("SELECT r.table_id,r.bot_id,r.chat_id,r.table_digest,r.links,r.link_count FROM local_prospect_plan_receipts r LEFT JOIN local_table_artifacts t ON t.id=r.table_id WHERE r.bot_id=?1 OR t.bot_id=?1 ORDER BY r.table_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, usize>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    let mut out = vec![];
    for (id, owner, chat, hash, raw, n) in rows {
        let t = tables
            .iter()
            .find(|t| t.id == id && t.bot == bot)
            .ok_or_else(invalid)?;
        let chat_owner: Option<i64> = c
            .query_row("SELECT bot_id FROM chats WHERE id=?", [chat], |r| r.get(0))
            .optional()?;
        if id <= 0
            || owner != bot
            || chat <= 0
            || chat_owner.is_some_and(|o| o != bot)
            || !digest_valid(&hash)
            || raw.len() > 16384
            || !(1..=40).contains(&n)
        {
            return Err(invalid());
        }
        let links: Vec<Link> = serde_json::from_str(&raw).map_err(|_| invalid())?;
        let mut seen = BTreeSet::new();
        if links.len() != n
            || links.iter().any(|l| {
                l.id <= 0 || !seen.insert(l.id) || l.revision <= 0 || !digest_valid(&l.digest)
            })
        {
            return Err(invalid());
        }
        let history = table_store::owned_history(c, bot, t)?;
        let retained_original = if let Some(v) = history.iter().find(|v| v.revision == 1) {
            let original_table = &v.table;
            if original_table.formulas.is_some()
                || digest(&original_table.title, &original_table.data) != hash
            {
                return Err(invalid());
            }
            let referenced = original_table
                .data
                .rows
                .iter()
                .flat_map(|r| [r.get(2), r.get(4)])
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<BTreeSet<_>>();
            let expected = links.iter().map(reference).collect::<BTreeSet<_>>();
            if referenced.len() != expected.len()
                || !referenced.iter().all(|r| expected.contains(*r))
            {
                return Err(invalid());
            }
            true
        } else {
            false
        };
        let original = retained_original && t.revision == 1;
        let mut current = 0;
        let mut retained_links = 0;
        for l in &links {
            if retained_document(c, bot, &docs, l.id, l.revision, &l.digest)? {
                retained_links += 1;
                if docs
                    .iter()
                    .any(|d| d.id == l.id && d.revision == l.revision)
                {
                    current += 1;
                }
            }
        }
        out.push(Receipt {
            table: id,
            original,
            links: n,
            current,
            retained_original,
            retained_links,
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
    pub fn begin_prospect_plan(&mut self) {
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        self.prospect_plan.clear_draft();
        self.prospect_plan.open = true;
        self.prospect_plan
            .title
            .replace_text("Local outreach preparation");
        self.prospect_plan.input.replace_text("[]");
    }
    pub fn review_prospect_plan(&mut self) {
        self.prospect_plan.review = None;
        self.prospect_plan.nonce = None;
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || !self.prospect_plan.open
        {
            return;
        }
        match preview(self.store.as_ref().unwrap().connection(),self.active_bot_id(),self.current().id,self.prospect_plan.title.text.trim(),&self.prospect_plan.input.text){
            Ok(r)=>{
            let Ok(nonce)=crate::native_session_auth::nonce() else{self.table_notice=Some("Review token unavailable.".into());return;};
            self.prospect_plan.nonce=Some(nonce);
            self.prospect_plan.review=Some((r,Instant::now()+Duration::from_secs(300)));
            },
            Err(_)=>self.table_notice=Some("Invalid prospect plan: verify exact owned document excerpts, local status and date.".into()),
        }
    }
    #[cfg(test)]
    pub fn save_prospect_plan(&mut self) {
        if let Some(nonce) = self.prospect_plan.nonce.clone() {
            self.confirm_prospect_plan(&nonce);
        }
    }
    pub fn confirm_prospect_plan(&mut self, nonce: &str) {
        if self.prospect_plan.nonce.as_deref() != Some(nonce) {
            return;
        }
        self.prospect_plan.nonce = None;
        let Some((r, until)) = self.prospect_plan.review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || !self.prospect_plan.open
            || self.active_bot_id() != r.bot
            || self.current().id != r.chat
            || self.prospect_plan.title.text.trim() != r.title
            || self.prospect_plan.input.text != r.raw
            || Instant::now() >= until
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
            self.prospect_plan.clear_draft();
        }
        self.refresh_tables();
        self.table_notice = Some(
            if ok {
                "Reviewed local prospect plan saved. No contact, send or schedule."
            } else {
                "Source or draft changed, or capacity reached; review again."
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
    fn doc(title: &str, text: &str) -> Content {
        Content::Document(Document {
            title: title.into(),
            blocks: vec![DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: text.into(),
            }],
        })
    }
    #[test]
    fn prospect_plan_exact_excerpts_revision_and_inert_status() {
        let path = std::env::temp_dir().join(format!(
            "tara-prospect-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let research = doc(
            "Synthetic research",
            "Synthetic business observation. Unselected material.",
        );
        let outreach = doc(
            "Synthetic outreach",
            "Example introductory draft. Unselected draft remainder.",
        );
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &research)
            .unwrap();
        let source = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &outreach)
            .unwrap();
        let draft = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!([{"organization":"Synthetic Company","status":"draft_reviewed","source_id":source.id,"source_excerpt":"Synthetic business observation.","draft_id":draft.id,"outreach_excerpt":"Example introductory draft.","next_step":"Review manually","follow_up":"2027-01-08"}]).to_string();
        let c = s.store.as_ref().unwrap().connection();
        assert!(preview(c, bot + 1, chat, "Plan", &raw).is_err());
        assert!(preview(c, bot, chat + 1, "Plan", &raw).is_err());
        for invalid in [
            raw.replace("draft_reviewed", "sent"),
            raw.replace("2027-01-08", "2027-02-30"),
            raw.replace("Synthetic business observation.", "Invented claim"),
            raw.replace("Example introductory draft.", "Invented draft"),
        ] {
            assert!(preview(c, bot, chat, "Plan", &invalid).is_err());
        }
        s.open_section(Section::Spaces);
        s.begin_prospect_plan();
        s.prospect_plan.input.replace_text(&raw);
        s.review_prospect_plan();
        let stale_nonce = s.prospect_plan.nonce.clone().unwrap();
        s.review_prospect_plan();
        let fresh_nonce = s.prospect_plan.nonce.clone().unwrap();
        assert_ne!(stale_nonce, fresh_nonce);
        s.confirm_prospect_plan(&stale_nonce);
        assert_eq!(s.prospect_plan.nonce.as_deref(), Some(fresh_nonce.as_str()));
        assert!(s.prospect_plan.review.is_some());
        assert!(s.tables.is_empty());
        assert!(s.prospect_plan.review.is_some());
        s.prospect_plan.title.replace_text("Changed");
        s.save_prospect_plan();
        assert!(s.tables.is_empty());
        s.review_prospect_plan();
        s.store
            .as_mut()
            .unwrap()
            .save_structured(
                bot,
                chat,
                Some(&draft),
                &doc(
                    "Changed draft",
                    "Example introductory draft. Revised remainder.",
                ),
            )
            .unwrap();
        s.save_prospect_plan();
        assert!(s.tables.is_empty());
        s.review_prospect_plan();
        let review = s.prospect_plan.review.as_ref().unwrap().0.clone();
        let st = s.store.as_mut().unwrap();
        st.connection().execute_batch("CREATE TRIGGER fixture_plan_receipt_failure BEFORE INSERT ON local_prospect_plan_receipts BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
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
        let accepted_nonce = s.prospect_plan.nonce.clone().unwrap();
        s.save_prospect_plan();
        s.confirm_prospect_plan(&accepted_nonce);
        assert_eq!(s.tables.len(), 1);
        let t = s.tables[0].clone();
        assert_eq!(t.data.rows[0][1], "Draft reviewed (not sent)");
        assert!(
            t.data
                .rows
                .iter()
                .flatten()
                .all(|v| !v.contains("Unselected") && !v.contains("Revised remainder"))
        );
        assert_eq!(
            s.prospect_plan.receipts[0],
            Receipt {
                table: t.id,
                original: true,
                links: 2,
                current: 2,
                retained_original: true,
                retained_links: 2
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
        assert_eq!(s.tables[0], t);
        assert!(s.prospect_plan.receipts[0].original);
        s.store
            .as_mut()
            .unwrap()
            .save_structured(
                bot,
                chat,
                Some(&source),
                &doc("Updated research", "New observation"),
            )
            .unwrap();
        s.refresh_tables();
        assert_eq!(s.prospect_plan.receipts[0].current, 1);
        let mut changed = t.data.clone();
        changed.rows[0][6] = "Changed step".into();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&t), &t.title, &changed, None)
            .unwrap();
        s.refresh_tables();
        assert!(!s.prospect_plan.receipts[0].original);
        assert!(s.prospect_plan.receipts[0].retained_original);
        assert_eq!(s.prospect_plan.receipts[0].retained_links, 2);
        let st = s.store.as_ref().unwrap();
        let con = st.connection();
        let tables = table_store::list(con, bot).unwrap();
        // Owner and digest corruption are rejected even after the plan was edited.
        let id = tables[0].id;
        let stored: String = con
            .query_row(
                "SELECT table_digest FROM local_prospect_plan_receipts WHERE table_id=?",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        con.execute(
            "UPDATE local_prospect_plan_receipts SET table_digest=? WHERE table_id=?",
            params!["a".repeat(64), id],
        )
        .unwrap();
        assert!(receipts(con, bot, &tables).is_err());
        con.execute(
            "UPDATE local_prospect_plan_receipts SET table_digest=?,bot_id=? WHERE table_id=?",
            params![stored, bot + 1, id],
        )
        .unwrap();
        assert!(receipts(con, bot, &tables).is_err());
        con.execute(
            "UPDATE local_prospect_plan_receipts SET bot_id=? WHERE table_id=?",
            params![bot, id],
        )
        .unwrap();
        // Legacy current-only baseline: original snapshot cannot be verified.
        con.execute_batch("DROP TRIGGER table_versions_no_delete")
            .unwrap();
        con.execute(
            "DELETE FROM local_table_versions WHERE table_id=? AND revision=1",
            [id],
        )
        .unwrap();
        let legacy = receipts(con, bot, &tables).unwrap().remove(0);
        assert!(!legacy.original && !legacy.retained_original);
        assert_eq!(legacy.retained_links, 2);

        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
