//! User-private milestones and commitments. No implicit context sharing.
use crate::{commitment_attention, context_access::Kind, milestone_progress, personal};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemKind {
    Milestone,
    Commitment,
}
impl ItemKind {
    fn key(self) -> &'static str {
        match self {
            Self::Milestone => "milestone",
            Self::Commitment => "commitment",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: i64,
    pub goal: i64,
    pub kind: ItemKind,
    pub body: String,
    pub due: Option<i64>,
    pub done: bool,
    pub revision: i64,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS personal_goal_tracking(id INTEGER PRIMARY KEY AUTOINCREMENT,goal_id INTEGER NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('milestone','commitment')),body TEXT NOT NULL CHECK(length(body)<=512),due INTEGER,done INTEGER NOT NULL DEFAULT 0 CHECK(done IN(0,1)),revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0));")?;
    let existed = history_ready(tx)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS personal_tracking_versions(item_id INTEGER NOT NULL,revision INTEGER NOT NULL,raw TEXT NOT NULL CHECK(length(raw)<=4096),digest TEXT NOT NULL CHECK(length(digest)=64),origin TEXT NOT NULL CHECK(origin IN('created','legacy','complete','reopen','edit','restore')),source_revision INTEGER,PRIMARY KEY(item_id,revision));
    CREATE TABLE IF NOT EXISTS personal_tracking_baselines(item_id INTEGER PRIMARY KEY,revision INTEGER NOT NULL,legacy INTEGER NOT NULL CHECK(legacy IN(0,1)));
    CREATE TRIGGER IF NOT EXISTS tracking_versions_no_update BEFORE UPDATE ON personal_tracking_versions BEGIN SELECT RAISE(ABORT,'immutable tracking revision'); END;
    CREATE TRIGGER IF NOT EXISTS tracking_versions_no_delete BEFORE DELETE ON personal_tracking_versions WHEN EXISTS(SELECT 1 FROM personal_goal_tracking WHERE id=OLD.item_id) BEGIN SELECT RAISE(ABORT,'live tracking history'); END;
    CREATE TRIGGER IF NOT EXISTS tracking_baselines_no_update BEFORE UPDATE ON personal_tracking_baselines BEGIN SELECT RAISE(ABORT,'immutable tracking baseline'); END;
    CREATE TRIGGER IF NOT EXISTS tracking_baselines_no_delete BEFORE DELETE ON personal_tracking_baselines WHEN EXISTS(SELECT 1 FROM personal_goal_tracking WHERE id=OLD.item_id) BEGIN SELECT RAISE(ABORT,'live tracking baseline'); END;
    CREATE TRIGGER IF NOT EXISTS tracking_history_cleanup AFTER DELETE ON personal_goal_tracking BEGIN DELETE FROM personal_tracking_versions WHERE item_id=OLD.id; DELETE FROM personal_tracking_baselines WHERE item_id=OLD.id; END;")?;
    if !existed {
        for i in list(tx)? {
            let count: i64 = tx.query_row(
                "SELECT count(*) FROM personal_tracking_baselines WHERE item_id=?",
                [i.id],
                |r| r.get(0),
            )?;
            if count == 0 {
                if tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM personal_tracking_versions WHERE item_id=?)",
                    [i.id],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(invalid());
                }
                tx.execute(
                    "INSERT INTO personal_tracking_baselines VALUES(?,?,1)",
                    params![i.id, i.revision],
                )?;
                capture(tx, &i, "legacy", None)?;
            }
        }
    }
    Ok(())
}
pub fn history_ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.prepare("SELECT item_id,revision,raw,digest,origin,source_revision FROM personal_tracking_versions LIMIT 0").is_ok()&&c.prepare("SELECT item_id,revision,legacy FROM personal_tracking_baselines LIMIT 0").is_ok()&&c.query_row("SELECT count(*)=5 FROM sqlite_master WHERE type='trigger' AND name IN ('tracking_versions_no_update','tracking_versions_no_delete','tracking_baselines_no_update','tracking_baselines_no_delete','tracking_history_cleanup')",[],|r|r.get::<_,bool>(0))?)
}
pub fn list(c: &Connection) -> rusqlite::Result<Vec<Item>> {
    let mut q=c.prepare("SELECT id,goal_id,kind,body,due,done,revision FROM personal_goal_tracking ORDER BY id LIMIT 501")?;
    let v = q
        .query_map([], |r| {
            let item = Item {
                id: r.get(0)?,
                goal: r.get(1)?,
                kind: match r.get::<_, String>(2)?.as_str() {
                    "milestone" => ItemKind::Milestone,
                    "commitment" => ItemKind::Commitment,
                    _ => return Err(invalid()),
                },
                body: r.get(3)?,
                due: r.get(4)?,
                done: r.get(5)?,
                revision: r.get(6)?,
            };
            if item.id <= 0
                || item.goal <= 0
                || item.revision <= 0
                || !valid_body(&item.body)
                || item.due.is_some_and(|d| d < 0)
            {
                return Err(invalid());
            }
            Ok(item)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if v.len() > 500 {
        return Err(invalid());
    }
    Ok(v)
}
fn valid_body(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.len() <= 512 && !s.chars().any(char::is_control)
}
pub fn due_after(now: i64, hours: &str) -> Result<Option<i64>, String> {
    let hours = hours.trim();
    if hours.is_empty() {
        return Ok(None);
    }
    let n = hours
        .parse::<i64>()
        .map_err(|_| "Enter a whole number of hours (1–8760).")?;
    if !(1..=8760).contains(&n) || now < 0 {
        return Err("Deadline is outside the supported range.".into());
    }
    now.checked_add(n * 3600)
        .map(Some)
        .ok_or_else(|| "Deadline overflow.".into())
}
pub fn create(
    tx: &Transaction<'_>,
    goal: &personal::Record,
    kind: ItemKind,
    body: &str,
    due: Option<i64>,
) -> rusqlite::Result<()> {
    if goal.kind != Kind::Goal
        || goal.done
        || personal::get(tx, goal.id)?.as_ref() != Some(goal)
        || !valid_body(body)
        || due.is_some_and(|d| d < 0)
    {
        return Err(invalid());
    }
    let all = list(tx)?;
    if all.len() >= 500
        || all
            .iter()
            .filter(|i| i.goal == goal.id && i.kind == kind)
            .count()
            >= if kind == ItemKind::Milestone { 50 } else { 100 }
        || kind == ItemKind::Commitment && all.iter().filter(|i| i.kind == kind).count() >= 100
    {
        return Err(invalid());
    }
    atomic(tx, || {
        tx.execute(
            "INSERT INTO personal_goal_tracking(goal_id,kind,body,due) VALUES(?,?,?,?)",
            params![goal.id, kind.key(), body, due],
        )?;
        let item = Item {
            id: tx.last_insert_rowid(),
            goal: goal.id,
            kind,
            body: body.into(),
            due,
            done: false,
            revision: 1,
        };
        tx.execute(
            "INSERT INTO personal_tracking_baselines VALUES(?,1,0)",
            [item.id],
        )?;
        capture(tx, &item, "created", None)
    })
}
fn atomic<T>(tx: &Transaction<'_>, f: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    tx.execute_batch("SAVEPOINT tracking_history_write")?;
    match f() {
        Ok(v) => {
            tx.execute_batch("RELEASE tracking_history_write")?;
            Ok(v)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO tracking_history_write; RELEASE tracking_history_write")?;
            Err(e)
        }
    }
}
fn capture(
    tx: &Transaction<'_>,
    item: &Item,
    origin: &str,
    source: Option<i64>,
) -> rusqlite::Result<()> {
    let raw = serde_json::to_string(item).map_err(|_| invalid())?;
    if raw.len() > 4096
        || tx.query_row(
            "SELECT count(*) FROM personal_tracking_versions WHERE item_id=?",
            [item.id],
            |r| r.get::<_, i64>(0),
        )? >= 32
        || tx.query_row("SELECT count(*) FROM personal_tracking_versions", [], |r| {
            r.get::<_, i64>(0)
        })? >= 16000
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO personal_tracking_versions VALUES(?,?,?,?,?,?)",
        params![
            item.id,
            item.revision,
            raw,
            crate::library::digest(raw.as_bytes()),
            origin,
            source
        ],
    )?;
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub item: Item,
    pub origin: String,
    pub source: Option<i64>,
    pub digest: String,
}
fn versions(c: &Connection, current: &Item) -> rusqlite::Result<Vec<Version>> {
    if !history_ready(c)? || !list(c)?.contains(current) {
        return Err(invalid());
    }
    let (base, legacy): (i64, bool) = c.query_row(
        "SELECT revision,legacy FROM personal_tracking_baselines WHERE item_id=?",
        [current.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut q=c.prepare("SELECT revision,raw,digest,origin,source_revision FROM personal_tracking_versions WHERE item_id=? ORDER BY revision LIMIT 33")?;
    let rows = q
        .query_map([current.id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty() || rows.len() > 32 || base <= 0 || (!legacy && base != 1) {
        return Err(invalid());
    }
    let mut out: Vec<Version> = vec![];
    for (rev, raw, digest, origin, source) in rows {
        let item: Item = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if raw.len() > 4096
            || crate::library::digest(raw.as_bytes()) != digest
            || item.id != current.id
            || item.goal != current.goal
            || item.kind != current.kind
            || item.revision != rev
            || !valid_body(&item.body)
            || item.due.is_some_and(|d| d < 0)
            || rev != base.checked_add(out.len() as i64).ok_or_else(invalid)?
        {
            return Err(invalid());
        }
        if let Some(prev) = out.last() {
            let p = &prev.item;
            let ok = match origin.as_str() {
                "complete" => {
                    !p.done
                        && item.done
                        && p.body == item.body
                        && p.due == item.due
                        && source.is_none()
                }
                "reopen" => {
                    p.done
                        && !item.done
                        && p.body == item.body
                        && p.due == item.due
                        && source.is_none()
                }
                "edit" => {
                    p.done == item.done
                        && (p.body != item.body || p.due != item.due)
                        && source.is_none()
                }
                "restore" => {
                    p.done == item.done
                        && source.is_some_and(|r| {
                            out.iter().any(|v| {
                                v.item.revision == r
                                    && v.item.done == item.done
                                    && v.item.body == item.body
                                    && v.item.due == item.due
                            })
                        })
                }
                _ => false,
            };
            if !ok {
                return Err(invalid());
            }
        } else if origin != if legacy { "legacy" } else { "created" } || source.is_some() {
            return Err(invalid());
        }
        out.push(Version {
            item,
            origin,
            source,
            digest,
        });
    }
    if out.last().map(|v| &v.item) != Some(current) {
        return Err(invalid());
    }
    Ok(out)
}
pub fn change(tx: &Transaction<'_>, expected: &Item, remove: bool) -> rusqlite::Result<()> {
    if !list(tx)?.contains(expected) {
        return Err(invalid());
    }
    if remove {
        // Deliberately bypass corrupt/full revision history for logical deletion.
        if tx.execute(
            "DELETE FROM personal_goal_tracking WHERE id=? AND revision=?",
            params![expected.id, expected.revision],
        )? != 1
        {
            return Err(invalid());
        }
        return Ok(());
    }
    atomic(tx, || {
        versions(tx, expected)?;
        let next = Item {
            done: !expected.done,
            revision: expected.revision.checked_add(1).ok_or_else(invalid)?,
            ..expected.clone()
        };
        if tx.execute(
            "UPDATE personal_goal_tracking SET done=?,revision=? WHERE id=? AND revision=?",
            params![next.done, next.revision, next.id, expected.revision],
        )? != 1
        {
            return Err(invalid());
        }
        capture(
            tx,
            &next,
            if next.done { "complete" } else { "reopen" },
            None,
        )
    })
}
fn scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<()> {
    if bot != 0
        || !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn history(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Item,
) -> rusqlite::Result<Vec<Version>> {
    scope(c, bot, chat)?;
    versions(c, current)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub chat: i64,
    pub current: Item,
    pub body: String,
    pub due: Option<i64>,
    pub selected: Option<i64>,
    pub nonce: String,
    goal: personal::Record,
    history: Vec<Version>,
    issued: u64,
    expires: u64,
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Item,
    body: &str,
    due: Option<i64>,
    selected: Option<i64>,
    now: u64,
) -> rusqlite::Result<Review> {
    let rows = history(c, bot, chat, current)?;
    let goal = personal::get(c, current.goal)?.ok_or_else(invalid)?;
    if goal.kind != Kind::Goal
        || goal.archived
        || goal.done
        || !valid_body(body)
        || due.is_some_and(|d| d < 0)
        || rows.len() >= 32
        || (body == current.body && due == current.due)
    {
        return Err(invalid());
    }
    if let Some(rev) = selected {
        if !rows.iter().any(|v| {
            v.item.revision == rev
                && rev < current.revision
                && v.item.done == current.done
                && v.item.body == body
                && v.item.due == due
        }) {
            return Err(invalid());
        }
    }
    Ok(Review {
        chat,
        current: current.clone(),
        body: body.into(),
        due,
        selected,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        goal,
        history: rows,
        issued: now,
        expires: now.checked_add(300).ok_or_else(invalid)?,
    })
}
pub fn confirm(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &Review,
    nonce: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if r.chat != chat
        || r.nonce != nonce
        || now < r.issued
        || now >= r.expires
        || r.expires - r.issued != 300
    {
        return Err(invalid());
    }
    let fresh = preview(tx, bot, chat, &r.current, &r.body, r.due, r.selected, now)?;
    if fresh.goal != r.goal || fresh.history != r.history {
        return Err(invalid());
    }
    atomic(tx, || {
        let next = Item {
            body: r.body.clone(),
            due: r.due,
            revision: r.current.revision.checked_add(1).ok_or_else(invalid)?,
            ..r.current.clone()
        };
        if tx.execute(
            "UPDATE personal_goal_tracking SET body=?,due=?,revision=? WHERE id=? AND revision=?",
            params![
                next.body,
                next.due,
                next.revision,
                next.id,
                r.current.revision
            ],
        )? != 1
        {
            return Err(invalid());
        }
        // This is never a completion transition; old trigger generations cannot dispatch.
        capture(
            tx,
            &next,
            if r.selected.is_some() {
                "restore"
            } else {
                "edit"
            },
            r.selected,
        )
    })
}
pub fn progress(
    now: i64,
    items: &[Item],
    goal: i64,
) -> Result<milestone_progress::MilestoneSummary, &'static str> {
    milestone_progress::summarize_milestones(
        now,
        &items
            .iter()
            .filter(|i| i.goal == goal && i.kind == ItemKind::Milestone)
            .map(|i| milestone_progress::Milestone {
                id: i.id,
                complete: i.done,
                due: i.due,
            })
            .collect::<Vec<_>>(),
    )
}
pub fn attention(
    now: i64,
    items: &[Item],
) -> Result<Vec<commitment_attention::RankedCommitment>, &'static str> {
    commitment_attention::rank_commitments(
        now,
        &items
            .iter()
            .filter(|i| i.kind == ItemKind::Commitment)
            .map(|i| commitment_attention::Commitment {
                id: i.id,
                unresolved: !i.done,
                due: i.due,
            })
            .collect::<Vec<_>>(),
    )
}
pub fn due_label(now: i64, due: Option<i64>) -> String {
    let Some(due) = due else {
        return "No deadline".into();
    };
    let delta = due.saturating_sub(now);
    if delta < 0 {
        format!(
            "Overdue by {}h",
            delta.saturating_abs().saturating_add(3599) / 3600
        )
    } else {
        format!("Due in {}h", delta.saturating_add(3599) / 3600)
    }
}
pub fn briefing(now: i64, items: &[Item]) -> Result<String, &'static str> {
    use crate::briefing_sections::{BriefingItem, draft_briefing};
    let mut upcoming = items
        .iter()
        .filter(|i| {
            !i.done
                && i.due
                    .is_some_and(|due| due >= now && due <= now.saturating_add(7 * 86400))
        })
        .collect::<Vec<_>>();
    let mut overdue = items
        .iter()
        .filter(|i| i.kind == ItemKind::Commitment && !i.done && i.due.is_some_and(|due| due < now))
        .collect::<Vec<_>>();
    upcoming.sort_by_key(|i| (i.due, i.id));
    overdue.sort_by_key(|i| (i.due, i.id));
    // Use explicit labels and mark excerpts; no run records included.
    let summaries = |rows: Vec<&Item>| {
        rows.into_iter()
            .take(12)
            .map(|i| {
                let mut body = i.body.clone();
                if body.len() > 160 {
                    let mut end = 157;
                    while !body.is_char_boundary(end) {
                        end -= 1;
                    }
                    body.truncate(end);
                    body.push_str("…");
                }
                (i.id, body, i.due)
            })
            .collect::<Vec<_>>()
    };
    let a = summaries(upcoming);
    let b = summaries(overdue);
    let a = a
        .iter()
        .map(|(id, text, due)| BriefingItem {
            source_id: *id,
            text,
            recorded_seconds: *due,
        })
        .collect::<Vec<_>>();
    let b = b
        .iter()
        .map(|(id, text, due)| BriefingItem {
            source_id: *id,
            text,
            recorded_seconds: *due,
        })
        .collect::<Vec<_>>();
    draft_briefing(&a, &b, &[])
}
#[cfg(test)]
mod tests {
    use super::*;
    fn history_fixture() -> (
        std::path::PathBuf,
        crate::storage::Store,
        i64,
        personal::Record,
        Item,
    ) {
        let path = std::env::temp_dir().join(format!(
            "tara-tracking-history-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        store
            .create_personal(Kind::Goal, "Project", "Private goal")
            .unwrap();
        let goal = store.personal().unwrap().remove(0);
        store
            .create_tracking(&goal, ItemKind::Milestone, "Original", Some(100))
            .unwrap();
        let item = store.goal_tracking().unwrap().remove(0);
        (path, store, chat, goal, item)
    }
    #[test]
    fn private_tracking_edit_restore_scope_and_no_completion_trigger() {
        let (path, mut store, chat, goal, item) = history_fixture();
        let r = preview(
            store.connection(),
            0,
            chat,
            &item,
            "Edited",
            Some(200),
            None,
            1000,
        )
        .unwrap();
        for (bot, scope, nonce, now) in [
            (1, chat, r.nonce.as_str(), 1001),
            (0, chat + 1, r.nonce.as_str(), 1001),
            (0, chat, "wrong", 1001),
            (0, chat, r.nonce.as_str(), 1300),
        ] {
            assert!(
                store
                    .intelligence_write(|tx| confirm(tx, bot, scope, &r, nonce, now))
                    .is_err()
            );
        }
        store
            .intelligence_write(|tx| confirm(tx, 0, chat, &r, &r.nonce, 1001))
            .unwrap();
        let current = store.goal_tracking().unwrap().remove(0);
        assert_eq!(current.revision, 2);
        assert!(!current.done);
        assert!(
            store
                .intelligence_write(|tx| confirm(tx, 0, chat, &r, &r.nonce, 1002))
                .is_err()
        );
        let restore = preview(
            store.connection(),
            0,
            chat,
            &current,
            &item.body,
            item.due,
            Some(1),
            1002,
        )
        .unwrap();
        store
            .intelligence_write(|tx| confirm(tx, 0, chat, &restore, &restore.nonce, 1003))
            .unwrap();
        let current = store.goal_tracking().unwrap().remove(0);
        assert_eq!(current.revision, 3);
        assert_eq!(current.body, item.body);
        assert!(store.runs().unwrap().is_empty());
        store.change_tracking(&current, false).unwrap();
        let current = store.goal_tracking().unwrap().remove(0);
        assert!(
            preview(
                store.connection(),
                0,
                chat,
                &current,
                "Edited",
                Some(200),
                Some(2),
                1004
            )
            .is_err()
        );
        let rows = history(store.connection(), 0, chat, &current).unwrap();
        assert_eq!(
            rows.iter().map(|v| v.origin.as_str()).collect::<Vec<_>>(),
            ["created", "edit", "restore", "complete"]
        );
        drop(store);
        let mut store = crate::app::State::from_store(crate::storage::Store::open(&path).unwrap())
            .unwrap()
            .store
            .unwrap();
        assert_eq!(
            history(store.connection(), 0, chat, &current).unwrap(),
            rows
        );
        store
            .change_personal(&goal, personal::Change::Remove)
            .unwrap();
        assert!(
            preview(
                store.connection(),
                0,
                chat,
                &current,
                "Detached",
                None,
                None,
                1005
            )
            .is_err()
        );
        store.change_tracking(&current, true).unwrap();
        assert_eq!(
            store
                .connection()
                .query_row("SELECT count(*) FROM personal_tracking_versions", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn tracking_history_capacity_deletion_and_atomic_failure() {
        let (path, mut store, chat, _, mut item) = history_fixture();
        let r = preview(
            store.connection(),
            0,
            chat,
            &item,
            "Edited",
            None,
            None,
            1000,
        )
        .unwrap();
        store.connection().execute_batch("CREATE TRIGGER fixture_history_failure BEFORE INSERT ON personal_tracking_versions BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        store
            .intelligence_write(|tx| {
                assert!(confirm(tx, 0, chat, &r, &r.nonce, 1001).is_err());
                Ok(())
            })
            .unwrap();
        assert_eq!(store.goal_tracking().unwrap(), [item.clone()]);
        store
            .connection()
            .execute_batch("DROP TRIGGER fixture_history_failure")
            .unwrap();
        for _ in 1..32 {
            store.change_tracking(&item, false).unwrap();
            item = store.goal_tracking().unwrap().remove(0);
        }
        assert!(store.change_tracking(&item, false).is_err());
        assert!(preview(store.connection(), 0, chat, &item, "New", None, None, 1000).is_err());
        assert!(
            store
                .connection()
                .execute(
                    "DELETE FROM personal_tracking_versions WHERE item_id=?",
                    [item.id]
                )
                .is_err()
        );
        store.change_tracking(&item, true).unwrap();
        assert!(store.goal_tracking().unwrap().is_empty());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn tracking_legacy_migration_seeds_current_only() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE personal_goal_tracking(id INTEGER PRIMARY KEY AUTOINCREMENT,goal_id INTEGER NOT NULL,kind TEXT NOT NULL,body TEXT NOT NULL,due INTEGER,done INTEGER NOT NULL,revision INTEGER NOT NULL); INSERT INTO personal_goal_tracking VALUES(1,1,'commitment','Legacy',NULL,1,7);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        let item = list(&c).unwrap().remove(0);
        let rows = versions(&c, &item).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].origin, "legacy");
        assert_eq!(rows[0].item.revision, 7);
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(versions(&c, &item).unwrap(), rows);
    }
    #[test]
    fn private_goal_tracking_revision_deadlines_and_restart() {
        use crate::{app::State, personal::Change, storage::Store};
        let path =
            std::env::temp_dir().join(format!("tara-goal-tracking-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        store
            .create_personal(Kind::Goal, "Project", "Synthetic project")
            .unwrap();
        let goal = store.personal().unwrap().remove(0);
        store
            .create_tracking(&goal, ItemKind::Milestone, "First milestone", Some(100))
            .unwrap();
        store
            .create_tracking(&goal, ItemKind::Commitment, "Review plan", Some(200))
            .unwrap();
        let items = store.goal_tracking().unwrap();
        assert_eq!(
            progress(150, &items, goal.id).unwrap().overdue_ids,
            [items[0].id]
        );
        assert_eq!(attention(250, &items).unwrap()[0].id, items[1].id);
        store.change_tracking(&items[0], false).unwrap();
        assert!(store.change_tracking(&items[0], false).is_err());
        assert_eq!(
            progress(250, &store.goal_tracking().unwrap(), goal.id)
                .unwrap()
                .complete_percent,
            Some(100)
        );
        assert!(
            !store
                .personal_context(0)
                .unwrap()
                .contains("First milestone")
        );
        store.change_personal(&goal, Change::Remove).unwrap();
        assert!(
            store
                .create_tracking(&goal, ItemKind::Milestone, "Stale", None)
                .is_err()
        );
        drop(store);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        let items = store.goal_tracking().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].done);
        store.change_tracking(&items[1], true).unwrap();
        assert_eq!(store.goal_tracking().unwrap().len(), 1);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn relative_deadline_checks() {
        assert_eq!(due_after(100, "1").unwrap(), Some(3700));
        assert_eq!(due_after(0, "").unwrap(), None);
        assert!(due_after(0, "0").is_err());
        assert!(due_after(i64::MAX, "1").is_err());
    }
}
