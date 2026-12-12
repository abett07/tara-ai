//! Workspace-local dispatch fence, not remote cancellation or permission revocation.
use rusqlite::{Connection, Transaction, params};
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workspace_dispatch_pause(id INTEGER PRIMARY KEY CHECK(id=1),paused INTEGER NOT NULL CHECK(paused IN(0,1)),revision INTEGER NOT NULL CHECK(revision>0));
    INSERT OR IGNORE INTO workspace_dispatch_pause VALUES(1,0,1);")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub paused: bool,
    pub revision: i64,
}
pub fn get(c: &Connection) -> rusqlite::Result<Pause> {
    c.query_row(
        "SELECT paused,revision FROM workspace_dispatch_pause WHERE id=1",
        [],
        |r| {
            let value: i64 = r.get(0)?;
            let revision: i64 = r.get(1)?;
            if !(0..=1).contains(&value) || revision <= 0 {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(Pause {
                paused: value == 1,
                revision,
            })
        },
    )
}
pub fn set(tx: &Transaction<'_>, expected: Pause, paused: bool) -> rusqlite::Result<()> {
    if get(tx)? != expected || expected.paused == paused {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let revision = expected
        .revision
        .checked_add(1)
        .ok_or(rusqlite::Error::InvalidQuery)?;
    if tx.execute(
        "UPDATE workspace_dispatch_pause SET paused=?,revision=? WHERE id=1 AND revision=?",
        params![paused, revision, expected.revision],
    )? != 1
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}
