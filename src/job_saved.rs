//! Reversible unsave without destroying source provenance or pinned drafts.
use crate::records::{self, Record};
use rusqlite::{Connection, Transaction, params};
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS job_saved_visibility(
      record_id INTEGER PRIMARY KEY REFERENCES source_records(id),
      bot_id INTEGER NOT NULL,
      hidden INTEGER NOT NULL CHECK(hidden IN (0,1)),
      revision INTEGER NOT NULL CHECK(revision>0)
    );",
    )
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visibility {
    pub hidden: bool,
    pub revision: i64,
}
pub fn list(
    c: &Connection,
    bot: i64,
) -> rusqlite::Result<std::collections::HashMap<i64, Visibility>> {
    let mut q=c.prepare("SELECT v.record_id,v.hidden,v.revision,r.bot_id,v.bot_id FROM job_saved_visibility v LEFT JOIN source_records r ON r.id=v.record_id WHERE v.bot_id=? OR r.bot_id=?")?;
    q.query_map(params![bot, bot], |r| {
        let id: i64 = r.get(0)?;
        let hidden: i64 = r.get(1)?;
        let revision: i64 = r.get(2)?;
        if id <= 0
            || !(0..=1).contains(&hidden)
            || revision <= 0
            || r.get::<_, Option<i64>>(3)? != Some(bot)
            || r.get::<_, i64>(4)? != bot
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok((
            id,
            Visibility {
                hidden: hidden == 1,
                revision,
            },
        ))
    })?
    .collect()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub chat: i64,
    pub record: Record,
    pub before: Visibility,
    pub hidden: bool,
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    record: &Record,
    before: Visibility,
    hidden: bool,
) -> rusqlite::Result<Review> {
    if record.bot != bot
        || !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || before.hidden == hidden
        || list(c, bot)?.get(&record.id).copied().unwrap_or_default() != before
        || !records::list(c, bot)?.contains(record)
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(Review {
        chat,
        record: record.clone(),
        before,
        hidden,
    })
}
pub fn confirm(tx: &Transaction<'_>, bot: i64, chat: i64, review: &Review) -> rusqlite::Result<()> {
    if preview(tx, bot, chat, &review.record, review.before, review.hidden)? != *review {
        return Err(rusqlite::Error::InvalidQuery);
    }
    set(tx, bot, &review.record, review.before, review.hidden)
}

pub fn set(
    tx: &Transaction<'_>,
    bot: i64,
    record: &Record,
    expected: Visibility,
    hidden: bool,
) -> rusqlite::Result<()> {
    if record.bot != bot
        || expected.hidden == hidden
        || !records::list(tx, bot)?.iter().any(|r| r == record)
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let current = list(tx, bot)?.get(&record.id).copied().unwrap_or_default();
    if current != expected {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let revision = current
        .revision
        .checked_add(1)
        .ok_or(rusqlite::Error::InvalidQuery)?;
    if tx.execute("INSERT INTO job_saved_visibility(record_id,bot_id,hidden,revision) VALUES(?,?,?,?)
    ON CONFLICT(record_id) DO UPDATE SET hidden=excluded.hidden,revision=excluded.revision WHERE bot_id=excluded.bot_id",
    params![record.id,bot,hidden,revision])?!=1{return Err(rusqlite::Error::InvalidQuery);}
    Ok(())
}
pub fn visible(c: &Connection, bot: i64, id: i64) -> rusqlite::Result<bool> {
    Ok(!list(c, bot)?.get(&id).is_some_and(|v| v.hidden))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visibility_is_revisioned_scoped_and_keeps_source_history() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE agent_runs(id INTEGER PRIMARY KEY); CREATE TABLE agent_run_events(seq INTEGER PRIMARY KEY);").unwrap();
        let tx = c.transaction().unwrap();
        records::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        tx.execute_batch("INSERT INTO agent_runs VALUES(1);INSERT INTO agent_run_events VALUES(1);
            INSERT INTO source_batches(run_id,bot_id,adapter,board,source_url,body_sha256,completed_seq,fetched_at,record_count) VALUES(1,0,'lever','demo','https://example.com','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1,'2026-12-12',1);
            INSERT INTO source_records(id,bot_id,kind,adapter,board,external_id) VALUES(1,0,'job','lever','demo','x');
            INSERT INTO source_observations(record_id,run_id,title,location,url,raw_sha256) VALUES(1,1,'Rust Engineer','Dallas','https://example.com/job','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa');").unwrap();
        let r = records::list(&tx, 0).unwrap().remove(0);
        assert!(visible(&tx, 0, r.id).unwrap());
        assert!(set(&tx, 1, &r, Visibility::default(), true).is_err());
        set(&tx, 0, &r, Visibility::default(), true).unwrap();
        assert!(!visible(&tx, 0, r.id).unwrap());
        assert_eq!(records::list(&tx, 0).unwrap(), vec![r.clone()]);
        assert!(list(&tx, 1).unwrap().is_empty());
        let v = list(&tx, 0).unwrap()[&r.id];
        assert!(set(&tx, 0, &r, Visibility::default(), false).is_err());
        set(&tx, 0, &r, v, false).unwrap();
        assert!(visible(&tx, 0, r.id).unwrap());
        assert!(set(&tx, 0, &r, Visibility::default(), true).is_err());
        tx.commit().unwrap();
        assert!(visible(&c, 0, r.id).unwrap());
    }
}
