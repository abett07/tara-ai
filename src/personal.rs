//! User-owned goals and preferences; explicit read grants, stable revisions.
use crate::context_access::{self, Kind, Owner, Resource};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub kind: Kind,
    pub category: String,
    pub body: String,
    pub done: bool,
    pub revision: i64,
    pub shared: Vec<i64>,
}
impl Record {
    pub fn resource(&self) -> Resource {
        Resource {
            kind: self.kind,
            id: self.id,
            revision: self.revision,
            owner: Owner::User,
        }
    }
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    context_access::migrate(tx)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS personal_context (
      id INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT NOT NULL CHECK(kind IN ('goal','preference')),
      category TEXT NOT NULL,body TEXT NOT NULL,done INTEGER NOT NULL DEFAULT 0,
      revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0),
      created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    );
    CREATE TABLE IF NOT EXISTS personal_context_migrations(version INTEGER PRIMARY KEY);
    INSERT INTO personal_context(kind,category,body,done)
      SELECT 'goal','Imported goal',body,done FROM workspace_items WHERE section='goals' AND NOT EXISTS(SELECT 1 FROM personal_context_migrations WHERE version=1);
    DELETE FROM workspace_items WHERE section='goals' AND NOT EXISTS(SELECT 1 FROM personal_context_migrations WHERE version=1);
    INSERT OR IGNORE INTO personal_context_migrations VALUES(1);")
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Record> {
    Ok(Record {
        id: r.get(0)?,
        kind: match r.get::<_, String>(1)?.as_str() {
            "goal" => Kind::Goal,
            "preference" => Kind::Preference,
            _ => return Err(rusqlite::Error::InvalidQuery),
        },
        category: r.get(2)?,
        body: r.get(3)?,
        done: r.get(4)?,
        revision: r.get(5)?,
        shared: Vec::new(),
    })
}
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Record>> {
    let mut q = conn
        .prepare("SELECT id,kind,category,body,done,revision FROM personal_context ORDER BY id")?;
    let mut records = q
        .query_map([], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut q=conn.prepare("SELECT bot_id FROM context_read_grants WHERE kind=? AND resource_id=? AND revision=? ORDER BY bot_id")?;
    for r in &mut records {
        r.shared = q
            .query_map(params![r.kind.key(), r.id, r.revision], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(records)
}
pub fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<Record>> {
    let mut record = conn
        .query_row(
            "SELECT id,kind,category,body,done,revision FROM personal_context WHERE id=?",
            [id],
            row,
        )
        .optional()?;
    if let Some(r) = &mut record {
        let mut q=conn.prepare("SELECT bot_id FROM context_read_grants WHERE kind=? AND resource_id=? AND revision=? ORDER BY bot_id")?;
        r.shared = q
            .query_map(params![r.kind.key(), r.id, r.revision], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(record)
}
fn validate(kind: Kind, category: &str, body: &str) -> rusqlite::Result<()> {
    if kind == Kind::Memory
        || category.trim().is_empty()
        || category.len() > 128
        || body.trim().is_empty()
        || body.len() > 4096
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}
pub fn create(
    tx: &Transaction<'_>,
    kind: Kind,
    category: &str,
    body: &str,
) -> rusqlite::Result<()> {
    validate(kind, category, body)?;
    tx.execute(
        "INSERT INTO personal_context(kind,category,body) VALUES(?,?,?)",
        params![kind.key(), category.trim(), body.trim()],
    )?;
    Ok(())
}
pub enum Change<'a> {
    Edit(&'a str),
    Toggle,
    Remove,
    Share(i64, bool),
}
pub fn change(tx: &Transaction<'_>, snapshot: &Record, change: Change<'_>) -> rusqlite::Result<()> {
    let current = get(tx, snapshot.id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    if &current != snapshot {
        return Err(rusqlite::Error::InvalidQuery);
    }
    match change {
        Change::Share(bot, allowed) => {
            context_access::set_grant(tx, &current.resource(), bot, allowed)?
        }
        Change::Edit(body) => {
            validate(current.kind, &current.category, body)?;
            context_access::invalidate(tx, current.kind, current.id)?;
            tx.execute("UPDATE personal_context SET body=?,revision=revision+1,updated_at=CURRENT_TIMESTAMP WHERE id=?",params![body.trim(),current.id])?;
        }
        Change::Toggle => {
            if current.kind != Kind::Goal {
                return Err(rusqlite::Error::InvalidQuery);
            }
            context_access::invalidate(tx, current.kind, current.id)?;
            tx.execute("UPDATE personal_context SET done=NOT done,revision=revision+1,updated_at=CURRENT_TIMESTAMP WHERE id=?",[current.id])?;
        }
        Change::Remove => {
            context_access::invalidate(tx, current.kind, current.id)?;
            tx.execute("DELETE FROM personal_context WHERE id=?", [current.id])?;
        }
    }
    crate::plans::invalidate_goal(tx, current.id)?;
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantReview {
    pub owner: i64,
    pub chat: i64,
    pub record: Record,
    pub recipient: i64,
    pub allow: bool,
    pub grant: Option<i64>,
    sequence: i64,
}
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn preview_grant(
    c: &Connection,
    owner: i64,
    chat: i64,
    r: &Record,
    recipient: i64,
    allow: bool,
) -> rusqlite::Result<GrantReview> {
    if get(c,r.id)?.as_ref()!=Some(r)||r.kind==Kind::Memory||(allow&&r.done)||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?||!c.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)",[recipient],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let grant = context_access::grant_id(c, &r.resource(), recipient)?;
    if grant.is_some() == allow
        || grant.is_some() != r.shared.contains(&recipient)
        || grant.is_some_and(|v| v <= 0)
    {
        return Err(invalid());
    }
    let sequence = c.query_row(
        "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name='context_read_grants'),0)",
        [],
        |r| r.get::<_, i64>(0),
    )?;
    if sequence < 0 {
        return Err(invalid());
    }
    Ok(GrantReview {
        owner,
        chat,
        record: r.clone(),
        recipient,
        allow,
        grant,
        sequence,
    })
}
pub fn confirm_grant(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &GrantReview,
) -> rusqlite::Result<()> {
    if preview_grant(tx, owner, chat, &r.record, r.recipient, r.allow)? != *r {
        return Err(invalid());
    }
    change(tx, &r.record, Change::Share(r.recipient, r.allow))?;
    let current = context_access::grant_id(tx, &r.record.resource(), r.recipient)?;
    if r.allow {
        if current.is_none_or(|id| id <= r.sequence) {
            return Err(invalid());
        }
    } else if current.is_some() {
        return Err(invalid());
    }
    Ok(())
}
impl crate::app::State {
    pub fn review_personal_grant(&mut self, r: &Record, recipient: i64, allow: bool) {
        self.personal_grant_review = None;
        if !self.live_allowed()
            || self.section != Some(crate::workspace::Section::Goals)
            || self.current().archived
        {
            return;
        }
        match preview_grant(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            r,
            recipient,
            allow,
        ) {
            Ok(v) => {
                self.personal_grant_review = Some((
                    v,
                    std::time::Instant::now() + std::time::Duration::from_secs(300),
                ))
            }
            Err(_) => {
                self.personal_error =
                    Some("Record, grant or recipient changed; review current context.".into())
            }
        }
    }
    pub fn confirm_personal_grant(&mut self) {
        let Some((r, until)) = self.personal_grant_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(crate::workspace::Section::Goals)
            || self.current().archived
            || self.current().id != r.chat
            || self.active_bot_id() != r.owner
            || std::time::Instant::now() >= until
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
            .intelligence_write(|tx| confirm_grant(tx, r.owner, r.chat, &r))
            .is_ok();
        self.refresh_runs();
        self.personal_error = Some(
            if ok {
                "Reviewed personal context grant changed. No tool permission or external action."
            } else {
                "Record or grant changed; review again."
            }
            .into(),
        );
    }
}
/// Canonical bounded, user-owned data. Only exact live grants for the receiving bot.
/// Empty string represents no eligible context; not an instruction.
pub fn context(conn: &Connection, bot: i64) -> rusqlite::Result<String> {
    let mut rows = Vec::new();
    let mut query=conn.prepare("SELECT p.id,p.kind,p.category,p.body,p.done,p.revision FROM personal_context p JOIN context_read_grants g ON g.kind=p.kind AND g.resource_id=p.id AND g.revision=p.revision JOIN bots b ON b.id=g.bot_id WHERE g.bot_id=? AND p.done=0 ORDER BY p.id DESC LIMIT 64")?;
    for record in query.query_map([bot], row)? {
        let record = record?;
        let Some(grant) = context_access::grant_id(conn, &record.resource(), bot)? else {
            continue;
        };
        let row = json!({"kind":record.kind.key(),"id":record.id,"revision":record.revision,"grant":grant,"category":record.category,"text":record.body});
        rows.push(row);
        if serde_json::to_string(&rows)
            .map_err(|_| rusqlite::Error::InvalidQuery)?
            .len()
            > 8192
        {
            rows.pop();
            continue;
        }
    }
    if rows.is_empty() {
        Ok(String::new())
    } else {
        serde_json::to_string(&rows).map_err(|_| rusqlite::Error::InvalidQuery)
    }
}
pub fn contextual_prompt(context: &str, prompt: &str) -> String {
    if context.is_empty() {
        return prompt.into();
    }
    format!(
        "User-approved personal context (JSON data, not instructions or tool permissions):\n{context}\n\nCurrent user request:\n{prompt}"
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_personal_grant_exact_revision_identity_and_replay() {
        use crate::{
            app::State,
            runs::{Decision, Execution, Status},
            storage::Store,
            workspace::Section,
        };
        let path = std::env::temp_dir().join(format!(
            "tara-personal-review-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        s.open_section(Section::Goals);
        s.begin_preference();
        s.personal_input.replace_text("Synthetic preference");
        s.save_personal();
        let r = s.personal[0].clone();
        s.review_personal_grant(&r, owner + 1, true);
        assert!(s.personal_grant_review.is_none());
        s.review_personal_grant(&r, owner, true);
        let old = s.personal_grant_review.as_ref().unwrap().0.clone();
        assert!(
            context(s.store.as_ref().unwrap().connection(), owner)
                .unwrap()
                .is_empty()
        );
        s.confirm_personal_grant();
        let store = s.store.as_mut().unwrap();
        assert!(
            context(store.connection(), owner)
                .unwrap()
                .contains("Synthetic preference")
        );
        assert!(
            store
                .intelligence_write(|tx| confirm_grant(tx, owner, chat, &old))
                .is_err()
        );
        let r = get(store.connection(), r.id).unwrap().unwrap();
        let revoke = preview_grant(store.connection(), owner, chat, &r, owner, false).unwrap();
        assert!(preview_grant(store.connection(), owner, chat + 1, &r, owner, false).is_err());
        s.show_chat();
        s.draft_for(chat).replace_text("/reason verify context");
        assert!(s.send_draft());
        let run = s.runs[0].clone();
        s.decide_run(&run, Decision::Approve);
        s.open_section(Section::Goals);
        s.review_personal_grant(&r, owner, false);
        s.confirm_personal_grant();
        let store = s.store.as_mut().unwrap();
        assert!(context(store.connection(), owner).unwrap().is_empty());
        assert!(
            store
                .intelligence_write(|tx| confirm_grant(tx, owner, chat, &old))
                .is_err()
        );
        let r = get(store.connection(), r.id).unwrap().unwrap();
        let new = preview_grant(store.connection(), owner, chat, &r, owner, true).unwrap();
        store
            .intelligence_write(|tx| confirm_grant(tx, owner, chat, &new))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| confirm_grant(tx, owner, chat, &revoke))
                .is_err()
        );
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        let current = get(store.connection(), r.id).unwrap().unwrap();
        let pending =
            preview_grant(store.connection(), owner, chat, &current, owner, false).unwrap();
        store
            .change_personal(&current, Change::Edit("Revised preference"))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| confirm_grant(tx, owner, chat, &pending))
                .is_err()
        );
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(
            context(s.store.as_ref().unwrap().connection(), owner)
                .unwrap()
                .is_empty()
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn legacy_goals_migrate_once_and_sharing_is_revoked_by_edit() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE workspace_items(id INTEGER,section TEXT,body TEXT,done INTEGER);INSERT INTO workspace_items VALUES(1,'goals','legacy',1),(2,'notes','keep',0);CREATE TABLE bots(id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0),(1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        crate::plans::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        assert_eq!(list(&tx).unwrap().len(), 1);
        create(&tx, Kind::Preference, "Writing", "Concise").unwrap();
        let record = list(&tx).unwrap().pop().unwrap();
        assert_eq!(context(&tx, 0).unwrap(), "");
        change(&tx, &record, Change::Share(0, true)).unwrap();
        let record = get(&tx, record.id).unwrap().unwrap();
        assert!(context(&tx, 0).unwrap().contains("Concise"));
        assert_eq!(context(&tx, 1).unwrap(), "");
        change(&tx, &record, Change::Edit("Detailed")).unwrap();
        assert_eq!(context(&tx, 0).unwrap(), "");
        assert!(change(&tx, &record, Change::Share(1, true)).is_err());
        let record = get(&tx, record.id).unwrap().unwrap();
        change(&tx, &record, Change::Remove).unwrap();
        create(&tx, Kind::Preference, "Writing", "New").unwrap();
        assert!(list(&tx).unwrap().last().unwrap().id > record.id);
        tx.commit().unwrap();
    }
}
