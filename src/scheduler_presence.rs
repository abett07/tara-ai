//! Local proposal worker heartbeat. Evidence of a recent successful poll,
//! not a guarantee of process liveness or permission to execute.
use rusqlite::{Connection, OptionalExtension, Transaction, params};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presence {
    pub last_poll: i64,
    pub process: u32,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS scheduler_presence(id INTEGER PRIMARY KEY CHECK(id=1),last_poll INTEGER NOT NULL CHECK(last_poll>0),process INTEGER NOT NULL CHECK(process>0));")
}
pub fn get(c: &Connection) -> rusqlite::Result<Option<Presence>> {
    c.query_row(
        "SELECT last_poll,process FROM scheduler_presence WHERE id=1",
        [],
        |r| {
            let p = Presence {
                last_poll: r.get(0)?,
                process: r.get(1)?,
            };
            if p.last_poll <= 0 || p.process == 0 {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(p)
        },
    )
    .optional()
}
pub fn record(tx: &Transaction<'_>, now: i64, process: u32) -> rusqlite::Result<()> {
    if now <= 0 || process == 0 {
        return Err(rusqlite::Error::InvalidQuery);
    }
    tx.execute("INSERT INTO scheduler_presence VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET last_poll=excluded.last_poll,process=excluded.process WHERE excluded.last_poll>=scheduler_presence.last_poll",params![now,process])?;
    Ok(())
}
impl Presence {
    pub fn recent(self, now: i64) -> bool {
        self.last_poll <= now && now - self.last_poll <= 20
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heartbeat_is_recent_evidence_not_process_status() {
        let mut c = Connection::open_in_memory().unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        assert!(get(&tx).unwrap().is_none());
        record(&tx, 100, 3).unwrap();
        record(&tx, 99, 4).unwrap();
        let p = get(&tx).unwrap().unwrap();
        assert_eq!(p.process, 3);
        assert!(p.recent(120));
        assert!(!p.recent(121));
        assert!(!p.recent(99));
        assert!(record(&tx, 100, 0).is_err());
        record(&tx, 121, 4).unwrap();
        assert_eq!(get(&tx).unwrap().unwrap().process, 4);
        tx.commit().unwrap();
    }
}
