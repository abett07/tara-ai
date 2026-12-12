//! Reviewed finite civil-time recurrence using pinned Jiff and installed TZif.
use jiff::{
    Span,
    civil::DateTime,
    tz::{AmbiguousOffset, TimeZoneDatabase},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gap {
    Reject,
    Skip,
    ShiftForward,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fold {
    Reject,
    Earlier,
    Later,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub zone: String,
    pub start: String,
    pub every_days: i32,
    pub count: u8,
    pub gap: Gap,
    pub fold: Fold,
    pub task: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub bot: i64,
    pub chat: i64,
    pub spec: Spec,
    pub due: Vec<i64>,
    pub labels: Vec<String>,
    pub skipped: Vec<String>,
    pub tzif_hash: String,
}
impl Preview {
    pub fn prepare(bot: i64, chat: i64, now: i64, spec: Spec) -> Result<Self, String> {
        let bad = || "Invalid recurrence, unavailable timezone, DST policy or bound.".to_string();
        if bot < 0
            || chat < 0
            || now <= 0
            || !(1..=366).contains(&spec.every_days)
            || !(1..=50).contains(&spec.count)
            || spec.zone.len() > 100
            || spec.zone.starts_with('/')
            || spec.zone.contains("..")
            || !spec
                .zone
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
            || spec.start.len() != 16
            || spec.task.len() > 2048
        {
            return Err(bad());
        }
        let (_, _, _) = crate::schedule::parse(&format!("1 {}", spec.task)).map_err(|_| bad())?;
        let start: DateTime = format!("{}:00", spec.start.replace(' ', "T"))
            .parse()
            .map_err(|_| bad())?;
        let db = TimeZoneDatabase::from_dir("/usr/share/zoneinfo").map_err(|_| bad())?;
        let zone = db.get(&spec.zone).map_err(|_| bad())?;
        let path = std::path::Path::new("/usr/share/zoneinfo").join(&spec.zone);
        let bytes = std::fs::read(path).map_err(|_| bad())?;
        if bytes.len() > 1024 * 1024 || !bytes.starts_with(b"TZif") {
            return Err(bad());
        }
        let mut due = Vec::new();
        let mut labels = Vec::new();
        let mut skipped = Vec::new();
        for n in 0..416 {
            let civil = start
                .checked_add(Span::new().days(n * spec.every_days))
                .map_err(|_| bad())?;
            let ambiguous = zone.to_ambiguous_zoned(civil);
            let zoned = match ambiguous.offset() {
                AmbiguousOffset::Gap { .. } => match spec.gap {
                    Gap::Reject => return Err(
                        "Civil time falls in a DST gap; choose Skip or ShiftForward explicitly."
                            .into(),
                    ),
                    Gap::Skip => {
                        skipped.push(civil.to_string());
                        continue;
                    }
                    Gap::ShiftForward => ambiguous.later(),
                },
                AmbiguousOffset::Fold { .. } => match spec.fold {
                    Fold::Reject => {
                        return Err(
                            "Civil time occurs twice; choose Earlier or Later explicitly.".into(),
                        );
                    }
                    Fold::Earlier => ambiguous.earlier(),
                    Fold::Later => ambiguous.later(),
                },
                AmbiguousOffset::Unambiguous { .. } => ambiguous.unambiguous(),
            }
            .map_err(|_| bad())?;
            let at = zoned.timestamp().as_second();
            if at <= now
                || at > now.saturating_add(366 * 86400)
                || due.last().is_some_and(|last| *last >= at)
            {
                return Err(bad());
            }
            labels.push(zoned.to_string());
            due.push(at);
            if due.len() == usize::from(spec.count) {
                break;
            }
        }
        if due.len() != usize::from(spec.count) {
            return Err(bad());
        }
        Ok(Self {
            bot,
            chat,
            spec,
            due,
            labels,
            skipped,
            tzif_hash: crate::library::digest(&bytes),
        })
    }
}
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS named_timezone_recurrences(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,preview TEXT NOT NULL,next_due INTEGER,status TEXT NOT NULL CHECK(status IN ('active','paused','completed','cancelled')));
 CREATE TABLE IF NOT EXISTS named_timezone_occurrences(recurrence_id INTEGER NOT NULL REFERENCES named_timezone_recurrences(id),due INTEGER NOT NULL,run_id INTEGER UNIQUE REFERENCES agent_runs(id),PRIMARY KEY(recurrence_id,due));")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub id: i64,
    pub preview: Preview,
    pub next_due: Option<i64>,
    pub status: String,
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Saved>> {
    let mut q=c.prepare("SELECT id,preview,next_due,status FROM named_timezone_recurrences WHERE bot_id=? ORDER BY id DESC LIMIT 100")?;
    q.query_map([bot], |r| {
        let raw: String = r.get(1)?;
        if raw.len() > 32768 {
            return Err(invalid());
        }
        Ok(Saved {
            id: r.get(0)?,
            preview: serde_json::from_str(&raw).map_err(|_| invalid())?,
            next_due: r.get(2)?,
            status: r.get(3)?,
        })
    })?
    .collect()
}
pub fn save(tx: &Transaction<'_>, p: &Preview, now: i64) -> rusqlite::Result<i64> {
    if !crate::runs::owner_exists(tx, p.bot, p.chat)?
        || Preview::prepare(p.bot, p.chat, now, p.spec.clone()).map_err(|_| invalid())? != *p
        || list(tx, p.bot)?.len() >= 100
    {
        return Err(invalid());
    }
    tx.execute("INSERT INTO named_timezone_recurrences(bot_id,chat_id,preview,next_due,status) VALUES(?,?,?,?,'active')",params![p.bot,p.chat,serde_json::to_string(p).map_err(|_|invalid())?,p.due[0]])?;
    let id = tx.last_insert_rowid();
    for due in &p.due {
        tx.execute(
            "INSERT INTO named_timezone_occurrences VALUES(?,?,NULL)",
            params![id, due],
        )?;
    }
    Ok(id)
}
pub fn change(
    tx: &Transaction<'_>,
    bot: i64,
    expected: &Saved,
    status: &str,
) -> rusqlite::Result<()> {
    if !matches!(status, "active" | "paused" | "cancelled")
        || !matches!(expected.status.as_str(), "active" | "paused")
        || !list(tx, bot)?.contains(expected)
    {
        return Err(invalid());
    }
    tx.execute(
        "UPDATE named_timezone_recurrences SET status=? WHERE id=? AND bot_id=?",
        params![status, expected.id, bot],
    )?;
    Ok(())
}
/// Generates one awaiting-approval proposal. Missed dates are coalesced to the next reviewed instant.
pub fn tick(tx: &Transaction<'_>, now: i64) -> rusqlite::Result<bool> {
    if crate::dispatch_pause::get(tx)?.paused {
        return Ok(false);
    }
    let row:Option<(i64,i64,i64,String,i64)>=tx.query_row("SELECT id,bot_id,chat_id,preview,next_due FROM named_timezone_recurrences WHERE status='active' AND next_due<=? AND NOT EXISTS(SELECT 1 FROM named_timezone_occurrences o JOIN agent_runs r ON r.id=o.run_id WHERE o.recurrence_id=named_timezone_recurrences.id AND r.status!='completed') ORDER BY next_due,id LIMIT 1",[now],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
    let Some((id, bot, chat, raw, due)) = row else {
        return Ok(false);
    };
    if raw.len() > 32768 {
        return Err(invalid());
    }
    let p: Preview = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if p.bot != bot
        || p.chat != chat
        || !p.due.contains(&due)
        || !crate::runs::owner_exists(tx, bot, chat)?
    {
        return Err(invalid());
    }
    let previous:Option<String>=tx.query_row("SELECT r.status FROM named_timezone_occurrences o JOIN agent_runs r ON r.id=o.run_id WHERE o.recurrence_id=? ORDER BY o.due DESC LIMIT 1",[id],|r|r.get(0)).optional()?;
    if previous.as_deref().is_some_and(|s| s != "completed") {
        return Ok(false);
    }
    let task = format!("1 {}", p.spec.task);
    let (_, op, payload) = crate::schedule::parse(&task)?;
    let run = crate::runs::insert_proposal(tx, bot, chat, op, payload, None)?;
    if tx.execute("UPDATE named_timezone_occurrences SET run_id=? WHERE recurrence_id=? AND due=? AND run_id IS NULL",params![run.id,id,due])?!=1{return Err(invalid());}
    let next = p.due.iter().copied().find(|d| *d > now);
    tx.execute(
        "UPDATE named_timezone_recurrences SET next_due=?,status=? WHERE id=?",
        params![
            next,
            if next.is_some() {
                "active"
            } else {
                "completed"
            },
            id
        ],
    )?;
    Ok(true)
}
impl crate::storage::Store {
    pub fn save_timezone(&mut self, p: &Preview) -> rusqlite::Result<i64> {
        self.intelligence_write(|tx| save(tx, p, crate::runs::unix_now() as i64))
    }
    pub fn timezone_schedules(&self, bot: i64) -> rusqlite::Result<Vec<Saved>> {
        list(self.connection(), bot)
    }
    pub fn change_timezone(&mut self, bot: i64, p: &Saved, status: &str) -> rusqlite::Result<()> {
        self.intelligence_write(|tx| change(tx, bot, p, status))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn spec(start: &str) -> Spec {
        Spec {
            zone: "America/Chicago".into(),
            start: start.into(),
            every_days: 1,
            count: 2,
            gap: Gap::Reject,
            fold: Fold::Reject,
            task: "note: synthetic recurrence".into(),
        }
    }
    #[test]
    fn civil_recurrence_handles_gap_fold_and_wall_clock_days_explicitly() {
        let now = 1767225600;
        let mut s = spec("2026-03-08 02:30");
        assert!(Preview::prepare(0, 1, now, s.clone()).is_err());
        s.gap = Gap::Skip;
        let p = Preview::prepare(0, 1, now, s.clone()).unwrap();
        assert_eq!(p.skipped.len(), 1);
        s.gap = Gap::ShiftForward;
        let p = Preview::prepare(0, 1, now, s).unwrap();
        assert_eq!(p.due[1] - p.due[0], 23 * 3600);
        let mut s = spec("2026-11-01 01:30");
        assert!(Preview::prepare(0, 1, now, s.clone()).is_err());
        s.fold = Fold::Earlier;
        let early = Preview::prepare(0, 1, now, s.clone()).unwrap();
        s.fold = Fold::Later;
        let late = Preview::prepare(0, 1, now, s).unwrap();
        assert_eq!(late.due[0] - early.due[0], 3600);
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution, Status},
        storage::Store,
    };
    #[test]
    fn recurrence_survives_restart_pause_and_separate_occurrence_approvals() {
        let path = std::env::temp_dir().join(format!(
            "tara-zoned-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let now = crate::runs::unix_now() as i64;
        let stamp = jiff::Timestamp::from_second(now + 86400)
            .unwrap()
            .to_string();
        let start = stamp[..16].replace('T', " ");
        let p = Preview::prepare(
            0,
            chat,
            now,
            Spec {
                zone: "Etc/UTC".into(),
                start,
                every_days: 1,
                count: 2,
                gap: Gap::Reject,
                fold: Fold::Reject,
                task: "note: Synthetic zoned note".into(),
            },
        )
        .unwrap();
        let id = store.save_timezone(&p).unwrap();
        let pause = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(pause, true).unwrap();
        assert!(!store.tick_timezone(p.due[0]).unwrap());
        assert!(store.runs().unwrap().is_empty());
        let pause = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(pause, false).unwrap();
        assert!(store.tick_timezone(p.due[0]).unwrap());
        assert!(!store.tick_timezone(p.due[1]).unwrap());
        let run = store.runs().unwrap().remove(0);
        assert_eq!(run.status, Status::AwaitingApproval);
        store.decide_run(0, &run, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert!(store.tick_timezone(p.due[1]).unwrap());
        assert_eq!(store.runs().unwrap().len(), 2);
        assert!(
            store
                .runs()
                .unwrap()
                .iter()
                .any(|r| r.status == Status::AwaitingApproval)
        );
        let saved = store.timezone_schedules(0).unwrap().remove(0);
        assert_eq!(saved.id, id);
        assert_eq!(saved.next_due, None);
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.timezone_schedules(0).unwrap()[0], saved);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod concurrency_tests {
    use super::*;
    use crate::{app::State, storage::Store};
    #[test]
    fn runtime_tick_is_exclusive_without_invalidating_unrelated_native_snapshot_revision() {
        let path = std::env::temp_dir().join(format!(
            "tara-timezone-concurrency-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let now = crate::runs::unix_now() as i64;
        let date = jiff::Timestamp::from_second(now + 86400)
            .unwrap()
            .to_string();
        let p = Preview::prepare(
            0,
            chat,
            now,
            Spec {
                zone: "Etc/UTC".into(),
                start: date[..16].replace('T', " "),
                every_days: 1,
                count: 2,
                gap: Gap::Reject,
                fold: Fold::Reject,
                task: "note: Synthetic concurrency case".into(),
            },
        )
        .unwrap();
        store.save_timezone(&p).unwrap();
        let briefing =
            crate::calendar_plan::Preview::prepare(0, chat, now, &p.spec.start, "0", true, "")
                .unwrap();
        store.save_calendar(&briefing, now).unwrap();
        let mut other = Store::open(&path).unwrap();
        let before: i64 = store
            .connection()
            .query_row("SELECT revision FROM settings WHERE id=1", [], |r| r.get(0))
            .unwrap();
        assert!(other.tick_timezone(p.due[0]).unwrap());
        assert!(!store.tick_timezone(p.due[0]).unwrap());
        assert_eq!(
            store
                .connection()
                .query_row("SELECT revision FROM settings WHERE id=1", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            before
        );
        assert_eq!(store.runs().unwrap().len(), 1);
        assert!(other.tick_briefing(0, p.due[0]).unwrap());
        assert!(!store.tick_briefing(0, p.due[0]).unwrap());
        assert_eq!(
            store
                .connection()
                .query_row("SELECT revision FROM settings WHERE id=1", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            before
        );

        drop(other);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
