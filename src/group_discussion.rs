//! Explicit, local, bounded multi-agent discussion. No automatic context sharing.
use crate::{
    runs::{self, Operation, Run, Status},
    team_ai,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: i64,
    pub owner: i64,
    pub owner_chat: i64,
    pub members: Vec<(i64, i64)>,
    pub revision: i64,
    pub active: bool,
}
impl Group {
    pub fn contains(&self, bot: i64, chat: i64) -> bool {
        self.members.contains(&(bot, chat))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub id: i64,
    pub group: i64,
    pub bot: i64,
    pub chat: i64,
    pub source: Option<i64>,
    pub body: String,
    pub audience: Vec<(i64, i64)>,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_discussions(id INTEGER PRIMARY KEY AUTOINCREMENT,owner INTEGER NOT NULL,owner_chat INTEGER NOT NULL,member INTEGER NOT NULL,member_chat INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),active INTEGER NOT NULL CHECK(active IN(0,1)),CHECK(owner!=member)); CREATE TABLE IF NOT EXISTS local_discussion_messages(id INTEGER PRIMARY KEY AUTOINCREMENT,group_id INTEGER NOT NULL REFERENCES local_discussions(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,source_run INTEGER,body TEXT NOT NULL CHECK(length(body)<=2000)); CREATE TABLE IF NOT EXISTS local_discussion_replies(group_id INTEGER NOT NULL REFERENCES local_discussions(id),message_id INTEGER NOT NULL REFERENCES local_discussion_messages(id),bot_id INTEGER NOT NULL,run_id INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),PRIMARY KEY(group_id,message_id,bot_id));")?;

    let exists:i64=tx.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN('local_discussion_members','local_discussion_audience')",[],|r|r.get(0))?;
    if exists == 2 {
        return Ok(());
    }
    if exists != 0 {
        return Err(invalid());
    }
    tx.execute_batch("CREATE TABLE local_discussion_members(group_id INTEGER NOT NULL REFERENCES local_discussions(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,active INTEGER NOT NULL CHECK(active IN(0,1)),PRIMARY KEY(group_id,bot_id));
      CREATE TABLE local_discussion_audience(message_id INTEGER NOT NULL REFERENCES local_discussion_messages(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,PRIMARY KEY(message_id,bot_id));
      INSERT INTO local_discussion_members SELECT id,owner,owner_chat,1 FROM local_discussions;
      INSERT INTO local_discussion_members SELECT id,member,member_chat,1 FROM local_discussions;
      INSERT INTO local_discussion_audience SELECT m.id,g.owner,g.owner_chat FROM local_discussion_messages m JOIN local_discussions g ON g.id=m.group_id;
      INSERT INTO local_discussion_audience SELECT m.id,g.member,g.member_chat FROM local_discussion_messages m JOIN local_discussions g ON g.id=m.group_id;")
}
fn get(c: &Connection, id: i64) -> rusqlite::Result<Group> {
    let mut g = c.query_row(
        "SELECT id,owner,owner_chat,revision,active FROM local_discussions WHERE id=?",
        [id],
        |r| {
            Ok(Group {
                id: r.get(0)?,
                owner: r.get(1)?,
                owner_chat: r.get(2)?,
                revision: r.get(3)?,
                active: r.get(4)?,
                members: vec![],
            })
        },
    )?;
    let mut q=c.prepare("SELECT bot_id,chat_id FROM local_discussion_members WHERE group_id=? AND active=1 ORDER BY bot_id LIMIT 9")?;
    g.members = q
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if g.members.len() > 8 || !g.contains(g.owner, g.owner_chat) {
        return Err(invalid());
    }
    Ok(g)
}
fn valid_chat(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON chats.bot_id=bots.id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
fn available(c: &Connection, g: &Group) -> rusqlite::Result<bool> {
    if !g.active || g.members.len() < 2 {
        return Ok(false);
    }
    for &(bot, chat) in &g.members {
        if !valid_chat(c, bot, chat)? {
            return Ok(false);
        }
    }
    Ok(true)
}
pub fn list(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<Vec<Group>> {
    if !valid_chat(c, bot, chat)? {
        return Ok(vec![]);
    }
    let mut q=c.prepare("SELECT g.id FROM local_discussions g JOIN local_discussion_members m ON m.group_id=g.id WHERE m.bot_id=? AND m.chat_id=? AND m.active=1 AND (g.active=1 OR g.owner=m.bot_id) ORDER BY g.id DESC LIMIT 65")?;
    let ids = q
        .query_map(params![bot, chat], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > 64 {
        return Err(invalid());
    }
    ids.into_iter().map(|id| get(c, id)).collect()
}
pub fn create(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    member: i64,
    member_chat: i64,
) -> rusqlite::Result<Group> {
    if bot == member
        || !valid_chat(tx, bot, chat)?
        || !valid_chat(tx, member, member_chat)?
        || list(tx, bot, chat)?.len() >= 64
        || list(tx, member, member_chat)?.len() >= 64
    {
        return Err(invalid());
    }
    if list(tx, bot, chat)?
        .iter()
        .any(|g| g.active && g.contains(member, member_chat))
    {
        return Err(invalid());
    }
    tx.execute("INSERT INTO local_discussions(owner,owner_chat,member,member_chat,revision,active) VALUES(?,?,?,?,1,1)",params![bot,chat,member,member_chat])?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_discussion_members VALUES(?,?,?,1),(?,?,?,1)",
        params![id, bot, chat, id, member, member_chat],
    )?;
    get(tx, id)
}
pub fn messages(c: &Connection, bot: i64, chat: i64, g: &Group) -> rusqlite::Result<Vec<Shared>> {
    if get(c, g.id)? != *g
        || !g.contains(bot, chat)
        || !valid_chat(c, bot, chat)?
        || (!available(c, g)? && (bot, chat) != (g.owner, g.owner_chat))
    {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT id,group_id,bot_id,chat_id,source_run,body FROM local_discussion_messages WHERE group_id=? ORDER BY id LIMIT 65")?;
    let rows = q
        .query_map([g.id], |r| {
            Ok(Shared {
                id: r.get(0)?,
                group: r.get(1)?,
                bot: r.get(2)?,
                chat: r.get(3)?,
                source: r.get(4)?,
                body: r.get(5)?,
                audience: vec![],
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Err(invalid());
    }
    let mut visible = Vec::new();
    for mut m in rows {
        let mut q=c.prepare("SELECT bot_id,chat_id FROM local_discussion_audience WHERE message_id=? ORDER BY bot_id LIMIT 9")?;
        m.audience = q
            .query_map([m.id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if m.audience.len() > 8
            || !m.audience.contains(&(m.bot, m.chat))
            || !m.audience.contains(&(g.owner, g.owner_chat))
            || !valid_body(&m.body)
        {
            return Err(invalid());
        }
        if m.audience.contains(&(bot, chat)) {
            visible.push(m);
        }
    }
    Ok(visible)
}

fn valid_body(body: &str) -> bool {
    !body.is_empty()
        && body.trim() == body
        && body.len() <= 2000
        && !body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        && crate::intelligence::safe_identity(body)
}
pub fn share(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    g: &Group,
    body: &str,
    source: Option<&Run>,
) -> rusqlite::Result<()> {
    if !available(tx, g)?
        || !valid_body(body)
        || get(tx, g.id)? != *g
        || !g.contains(bot, chat)
        || tx.query_row(
            "SELECT count(*) FROM local_discussion_messages WHERE group_id=?",
            [g.id],
            |r| r.get::<_, i64>(0),
        )? >= 64
    {
        return Err(invalid());
    }
    if let Some(run) = source {
        if run.bot != bot
            || run.chat != chat
            || run.operation != Operation::Reason
            || run.status != Status::Completed
            || runs::find(tx, run.id)?.as_ref() != Some(run)
            || !runs::approval_matches(tx, run)?
            || !run.result.as_ref().is_some_and(|v| v.contains(body))
        {
            return Err(invalid());
        }
    }
    tx.execute("INSERT INTO local_discussion_messages(group_id,bot_id,chat_id,source_run,body) VALUES(?,?,?,?,?)",params![g.id,bot,chat,source.map(|r|r.id),body])?;
    let id = tx.last_insert_rowid();
    for &(b, c) in &g.members {
        tx.execute(
            "INSERT INTO local_discussion_audience VALUES(?,?,?)",
            params![id, b, c],
        )?;
    }

    Ok(())
}
pub(crate) fn reply_prompt(
    c: &Connection,
    bot: i64,
    chat: i64,
    group: i64,
    revision: i64,
    message: i64,
) -> rusqlite::Result<serde_json::Value> {
    let g = get(c, group)?;
    if g.revision != revision || !available(c, &g)? || !g.contains(bot, chat) {
        return Err(invalid());
    }
    let m = messages(c, bot, chat, &g)?
        .into_iter()
        .find(|m| m.id == message)
        .ok_or_else(invalid)?;
    if (m.bot, m.chat) == (bot, chat) || !g.contains(m.bot, m.chat) {
        return Err(invalid());
    }
    Ok(
        serde_json::json!({"discussion":group,"revision":revision,"message_id":message,"shared_excerpt":m.body,"source_agent":m.bot,"source_run":m.source}),
    )
}
pub(crate) fn reply_linked(
    c: &Connection,
    run: &Run,
    group: i64,
    message: i64,
) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM local_discussion_replies WHERE group_id=? AND message_id=? AND bot_id=? AND run_id=?)",params![group,message,run.bot,run.id],|r|r.get(0))
}
pub fn request_reply(
    tx: &Transaction<'_>,
    actor: i64,
    actor_chat: i64,
    g: &Group,
    m: &Shared,
    bot: i64,
    chat: i64,
) -> rusqlite::Result<Run> {
    if !available(tx, g)?
        || !messages(tx, actor, actor_chat, g)?.contains(m)
        || (actor, actor_chat) != (m.bot, m.chat)
        || actor == bot
        || !g.contains(bot, chat)
        || !m.audience.contains(&(bot, chat))
    {
        return Err(invalid());
    }
    let input = team_ai::Input::GroupReply {
        group: g.id,
        revision: g.revision,
        message: m.id,
    };
    let run = team_ai::request(tx, bot, chat, &input)?;
    tx.execute(
        "INSERT INTO local_discussion_replies VALUES(?,?,?,?)",
        params![g.id, m.id, bot, run.id],
    )?;
    Ok(run)
}
pub fn revoke(tx: &Transaction<'_>, bot: i64, chat: i64, g: &Group) -> rusqlite::Result<usize> {
    if !g.contains(bot, chat) || !valid_chat(tx, bot, chat)? || get(tx, g.id)? != *g || !g.active {
        return Err(invalid());
    }
    let revision = g.revision.checked_add(1).ok_or_else(invalid)?;
    if tx.execute(
        "UPDATE local_discussions SET active=0,revision=? WHERE id=? AND revision=? AND active=1",
        params![revision, g.id, g.revision],
    )? != 1
    {
        return Err(invalid());
    }
    cancel_replies(tx, g.id)
}
fn cancel_replies(tx: &Transaction<'_>, group: i64) -> rusqlite::Result<usize> {
    let mut q=tx.prepare("SELECT r.id,r.status FROM local_discussion_replies p JOIN agent_runs r ON p.run_id=r.id WHERE p.group_id=? AND r.status IN ('awaiting','approved')")?;
    let rows = q
        .query_map([group], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, status) in &rows {
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Discussion membership changed or revoked; no new reply authority.' WHERE id=? AND status=?",params![next.key(),id,status])?!=1{return Err(invalid());}
        runs::event(tx, *id, next.key())?;
        crate::plans::terminal(tx, *id, next)?;
    }
    Ok(rows.len())
}
pub fn change_member(
    tx: &Transaction<'_>,
    actor: i64,
    chat: i64,
    g: &Group,
    member: i64,
    member_chat: i64,
    add: bool,
) -> rusqlite::Result<Group> {
    if (actor, chat) != (g.owner, g.owner_chat)
        || !valid_chat(tx, actor, chat)?
        || get(tx, g.id)? != *g
        || !g.active
        || member == actor
    {
        return Err(invalid());
    }
    if add {
        // A removed participant cannot rejoin this group. New group = fresh audience.
        if g.members.len() >= 8
            || !valid_chat(tx, member, member_chat)?
            || list(tx, member, member_chat)?.len() >= 64
            || tx.query_row(
                "SELECT count(*) FROM local_discussion_members WHERE group_id=?",
                [g.id],
                |r| r.get::<_, i64>(0),
            )? >= 32
        {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_discussion_members VALUES(?,?,?,1)",
            params![g.id, member, member_chat],
        )?;
    } else {
        if !g.contains(member,member_chat)||tx.execute("UPDATE local_discussion_members SET active=0 WHERE group_id=? AND bot_id=? AND chat_id=? AND active=1",params![g.id,member,member_chat])?!=1{return Err(invalid());}
    }
    let revision = g.revision.checked_add(1).ok_or_else(invalid)?;
    if tx.execute(
        "UPDATE local_discussions SET revision=? WHERE id=? AND revision=? AND active=1",
        params![revision, g.id, g.revision],
    )? != 1
    {
        return Err(invalid());
    }
    cancel_replies(tx, g.id)?;
    get(tx, g.id)
}
#[derive(Default)]
pub struct Panel {
    pub groups: Vec<Group>,
    pub selected: Option<Group>,
    pub messages: Vec<Shared>,
    pub body: TextEdit,
    pub source: Option<Run>,
    pub notice: Option<&'static str>,
    pub review: Option<Review>,
}
#[derive(Clone)]
pub enum Change {
    Create(i64, i64),
    Share(Group, String, Option<Run>),
    Reply(Group, Shared, i64, i64),
    Member(Group, i64, i64, bool),
    Revoke(Group),
}
#[derive(Clone)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub change: Change,
    pub expiry: Instant,
}
impl crate::app::State {
    pub fn open_group_discussions(&mut self) {
        if self.dialog != crate::app::Dialog::Bots
            || !self.live_allowed()
            || self.current().archived
        {
            return;
        }
        self.discussions = Panel::default();
        self.dialog = crate::app::Dialog::GroupDiscussions;
        self.refresh_discussions();
    }
    pub fn refresh_discussions(&mut self) {
        let bot = self.active_bot_id();
        let chat = self.current().id;
        self.discussions.groups = self
            .store
            .as_ref()
            .and_then(|s| list(s.connection(), bot, chat).ok())
            .unwrap_or_default();
        self.discussions.selected = self.discussions.selected.as_ref().and_then(|g| {
            self.discussions
                .groups
                .iter()
                .find(|v| v.id == g.id)
                .cloned()
        });
        self.discussions.messages = self
            .discussions
            .selected
            .as_ref()
            .and_then(|g| {
                self.store
                    .as_ref()
                    .and_then(|s| messages(s.connection(), bot, chat, g).ok())
            })
            .unwrap_or_default();
    }
    pub fn select_discussion(&mut self, g: &Group) {
        if self.dialog != crate::app::Dialog::GroupDiscussions
            || !self.discussions.groups.contains(g)
        {
            return;
        }
        self.discussions.selected = Some(g.clone());
        self.discussions.review = None;
        self.discussions.body.replace_text("");
        self.discussions.source = None;
        self.refresh_discussions();
    }
    pub fn review_discussion(&mut self, change: Change) {
        if self.dialog != crate::app::Dialog::GroupDiscussions
            || !self.live_allowed()
            || self.current().archived
        {
            return;
        }
        self.discussions.review = Some(Review {
            bot: self.active_bot_id(),
            chat: self.current().id,
            change,
            expiry: Instant::now() + Duration::from_secs(300),
        });
    }
    pub fn review_discussion_share(&mut self) {
        if let Some(g) = self.discussions.selected.clone() {
            self.review_discussion(Change::Share(
                g,
                self.discussions.body.text.trim().into(),
                self.discussions.source.clone(),
            ));
        }
    }
    pub fn confirm_discussion(&mut self) {
        let Some(r) = self.discussions.review.take() else {
            return;
        };
        if self.dialog != crate::app::Dialog::GroupDiscussions
            || !self.live_allowed()
            || self.current().archived
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
            || Instant::now() >= r.expiry
        {
            return;
        }
        if let Change::Share(_, body, source) = &r.change {
            if body != self.discussions.body.text.trim() || source != &self.discussions.source {
                return;
            }
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| match &r.change {
                Change::Create(member, chat) => create(tx, r.bot, r.chat, *member, *chat).map(Some),
                Change::Share(g, body, source) => {
                    share(tx, r.bot, r.chat, g, body, source.as_ref()).map(|_| Some(g.clone()))
                }
                Change::Reply(g, m, b, c) => {
                    request_reply(tx, r.bot, r.chat, g, m, *b, *c).map(|_| Some(g.clone()))
                }
                Change::Member(g, b, c, add) => {
                    change_member(tx, r.bot, r.chat, g, *b, *c, *add).map(Some)
                }
                Change::Revoke(g) => revoke(tx, r.bot, r.chat, g).map(|_| Some(g.clone())),
            });
        match result {
            Ok(g) => {
                self.discussions.selected = g;
                self.discussions.body.replace_text("");
                self.discussions.source = None;
                self.discussions.notice =
                    Some("Reviewed local discussion change saved. No automatic execution.");
            }
            Err(_) => {
                self.discussions.notice =
                    Some("Change rejected: stale scope, invalid excerpt or capacity. Review again.")
            }
        }
        self.refresh_discussions();
        self.refresh_runs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution},
        storage::Store,
    };
    #[test]
    fn membership_audience_revision_and_restart() {
        let path = std::env::temp_dir().join(format!(
            "tara-membership-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        s.start_bot();
        s.bot_name.replace_text("Synthetic member one");
        s.create_bot();
        let b = s.active_bot_id();
        let bc = s.current().id;
        s.start_bot();
        s.bot_name.replace_text("Synthetic member two");
        s.create_bot();
        let c = s.active_bot_id();
        let cc = s.current().id;
        s.choose_bot(owner);
        s.checkpoint();
        let store = s.store.as_mut().unwrap();
        let g = store
            .intelligence_write(|tx| create(tx, owner, chat, b, bc))
            .unwrap();
        store
            .intelligence_write(|tx| share(tx, owner, chat, &g, "Original audience only.", None))
            .unwrap();
        let m = messages(store.connection(), owner, chat, &g)
            .unwrap()
            .remove(0);
        let pending = store
            .intelligence_write(|tx| request_reply(tx, owner, chat, &g, &m, b, bc))
            .unwrap();
        store.decide_run(b, &pending, Decision::Approve).unwrap();
        assert!(
            store
                .intelligence_write(|tx| change_member(tx, b, bc, &g, c, cc, true))
                .is_err()
        );
        let expanded = store
            .intelligence_write(|tx| change_member(tx, owner, chat, &g, c, cc, true))
            .unwrap();
        assert_eq!(expanded.members.len(), 3);
        assert_eq!(expanded.revision, g.revision + 1);
        assert_eq!(store.runs().unwrap()[0].status, Status::Revoked);
        assert!(
            messages(store.connection(), c, cc, &expanded)
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .intelligence_write(|tx| share(tx, owner, chat, &g, "Stale review.", None))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| request_reply(tx, owner, chat, &expanded, &m, c, cc))
                .is_err()
        );
        store
            .intelligence_write(|tx| {
                share(tx, owner, chat, &expanded, "Three member audience.", None)
            })
            .unwrap();
        let shared = messages(store.connection(), c, cc, &expanded).unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].audience.len(), 3);
        let next = store
            .intelligence_write(|tx| request_reply(tx, owner, chat, &expanded, &shared[0], c, cc))
            .unwrap();
        assert_eq!(next.bot, c);
        assert!(
            store
                .intelligence_write(|tx| request_reply(
                    tx, owner, chat, &expanded, &shared[0], c, cc
                ))
                .is_err()
        );
        let removed = store
            .intelligence_write(|tx| change_member(tx, owner, chat, &expanded, c, cc, false))
            .unwrap();
        assert!(list(store.connection(), c, cc).unwrap().is_empty());
        assert!(messages(store.connection(), c, cc, &removed).is_err());
        assert!(store.decide_run(c, &next, Decision::Approve).is_err());
        assert!(
            store
                .intelligence_write(|tx| change_member(tx, owner, chat, &removed, c, cc, true))
                .is_err()
        );
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let db = s.store.as_ref().unwrap().connection();
        assert_eq!(list(db, owner, chat).unwrap(), vec![removed.clone()]);
        assert_eq!(messages(db, b, bc, &removed).unwrap().len(), 2);
        assert!(list(db, c, cc).unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn legacy_discussion_migration_preserves_exact_original_audience() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE local_discussions(id INTEGER PRIMARY KEY AUTOINCREMENT,owner INTEGER NOT NULL,owner_chat INTEGER NOT NULL,member INTEGER NOT NULL,member_chat INTEGER NOT NULL,revision INTEGER NOT NULL,active INTEGER NOT NULL); CREATE TABLE local_discussion_messages(id INTEGER PRIMARY KEY AUTOINCREMENT,group_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,source_run INTEGER,body TEXT NOT NULL); INSERT INTO local_discussions VALUES(7,0,10,1,11,1,1); INSERT INTO local_discussion_messages VALUES(9,7,0,10,NULL,'Synthetic historical message');").unwrap();
        let tx = db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        let g = get(&db, 7).unwrap();
        assert_eq!(g.members, vec![(0, 10), (1, 11)]);
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM local_discussion_audience WHERE message_id=9",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
        let tx = db.transaction().unwrap();
        tx.execute(
            "UPDATE local_discussion_members SET active=0 WHERE group_id=7 AND bot_id=1",
            [],
        )
        .unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(get(&db, 7).unwrap().members, vec![(0, 10)]);
    }
    #[test]
    fn group_discussion_scoped_review_reply_and_revoke_reopen() {
        let path =
            std::env::temp_dir().join(format!("tara-discussion-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        s.start_bot();
        s.bot_name.replace_text("Synthetic specialist");
        s.bot_instructions.replace_text("Private recipient marker");
        s.create_bot();
        let member = s.active_bot_id();
        let member_chat = s.current().id;
        s.choose_bot(owner);
        s.open_bots();
        s.open_group_discussions();
        s.review_discussion(Change::Create(member, member_chat));
        s.confirm_discussion();
        let g = s.discussions.selected.clone().unwrap();
        s.discussions.body.replace_text("Shared synthetic task.");
        s.review_discussion_share();
        s.discussions.body.replace_text("Changed before review");
        s.confirm_discussion();
        assert!(s.discussions.messages.is_empty());
        s.discussions.body.replace_text("Shared synthetic task.");
        s.review_discussion_share();
        s.confirm_discussion();
        let m = s.discussions.messages[0].clone();
        s.review_discussion(Change::Reply(g.clone(), m.clone(), member, member_chat));
        s.confirm_discussion();
        let store = s.store.as_mut().unwrap();
        let c = store.connection();
        assert!(messages(c, 999, chat, &g).is_err());
        assert_eq!(
            messages(c, member, member_chat, &g).unwrap(),
            vec![m.clone()]
        );
        let run = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.bot == member && r.payload.contains("Shared synthetic task."))
            .unwrap();
        assert_eq!(run.status, Status::AwaitingApproval);
        let context = run.context.as_ref().unwrap();
        assert!(!context.instructions.contains("Private recipient marker"));
        assert!(
            context.memory_data.is_empty()
                && context.personal_data.is_empty()
                && context.resume_data.is_none()
        );
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        assert!(store.decide_run(owner, &run, Decision::Approve).is_err());
        store.decide_run(member, &run, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!("expected approved reason")
        };
        store
            .finish_run(
                run.id,
                &claim,
                &Ok("Shared response. Private remainder.".into()),
                false,
            )
            .unwrap();
        let completed = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        // No automatic sharing after completion.
        assert_eq!(
            messages(store.connection(), owner, chat, &g).unwrap().len(),
            1
        );
        s.choose_bot(member);
        s.open_bots();
        s.open_group_discussions();
        s.select_discussion(&g);
        s.discussions.source = Some(completed.clone());
        s.discussions.body.replace_text("Not an exact excerpt");
        s.review_discussion_share();
        s.confirm_discussion();
        assert_eq!(s.discussions.messages.len(), 1);
        s.discussions.source = Some(completed);
        s.discussions.body.replace_text("Shared response.");
        s.review_discussion_share();
        s.confirm_discussion();
        assert_eq!(s.discussions.messages.len(), 2);
        let response = s.discussions.messages[1].clone();
        assert_eq!(response.body, "Shared response.");
        s.review_discussion(Change::Reply(g.clone(), response, owner, chat));
        s.confirm_discussion();
        let pending = s
            .store
            .as_ref()
            .unwrap()
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.bot == owner && r.status == Status::AwaitingApproval)
            .unwrap();
        s.review_discussion(Change::Revoke(g.clone()));
        s.confirm_discussion();
        let store = s.store.as_mut().unwrap();
        assert!(messages(store.connection(), member, member_chat, &g).is_err());
        assert_eq!(
            store
                .runs()
                .unwrap()
                .into_iter()
                .find(|r| r.id == pending.id)
                .unwrap()
                .status,
            Status::Cancelled
        );
        assert!(
            store
                .decide_run(owner, &pending, Decision::Approve)
                .is_err()
        );
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let c = s.store.as_ref().unwrap().connection();
        assert!(list(c, member, member_chat).unwrap().is_empty());
        let revoked = list(c, owner, chat).unwrap().remove(0);
        assert!(!revoked.active);
        assert_eq!(messages(c, owner, chat, &revoked).unwrap().len(), 2);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
