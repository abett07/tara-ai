//! Reviewed, local saved-list visibility only. Never restores sources or applications.
//!
//! Lead integration (this module deliberately owns no shared State/UI files):
//! * Store migration readiness must call `history_ready`; `migrate` is additive and
//!   must run for existing workspaces, not only new databases.
//! * Keep the existing pending Review, clear it on navigation/filter/owner/chat
//!   changes, display `Review::nonce()` as the confirmation token, and call
//!   `confirm_nonce` with the selected active owner/chat and submitted token.
//!   `confirm` remains compatible with the existing State's separately checked token.
//! * State: add `job_visibility_history: Option<History>` (default None) and an
//!   `inspect_job_visibility_history(record_id)` action guarded by
//!   `job_write_ready(active_bot_id())` and `!current().archived`. The action calls
//!   `history(store.connection(), active_bot_id(), current().id, record_id)`.
//!   Clear this field alongside `job_visibility_review` on refresh/navigation,
//!   filter/selection and scope changes; surface errors via `job_notice`.
//! * Add a per-listing history button in the existing Library card. Load `history`
//!   with the selected owner/nonarchived chat and exact record ID; discard the panel
//!   on scope changes. Render baseline, current revision, and ordered receipts.
//!   Label the card `VISIBILITY_ONLY`, show legacy unknown history explicitly,
//!   and show errors as unavailable (never an empty successful history).
//! * History is read-only: restoring visibility always uses a fresh `preview` of
//!   the CURRENT record, never a historical source snapshot or application draft.
use crate::records::{self, Record};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::time::{Duration, Instant};

pub const VISIBILITY_ONLY: &str = "Saved-list visibility only; no source or application restoration, deletion, re-fetch or employer action. Source observations, shortlists, pinned drafts and ATS history retained.";
pub const LEGACY_UNKNOWN: &str = "Current visibility only; prior history unknown.";
pub const MAX_HISTORY: usize = 128;
const MAX_TOTAL: i64 = 10_000;
const MAX_RECORDS: i64 = 2_000;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}

pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS job_saved_visibility(
            record_id INTEGER PRIMARY KEY REFERENCES source_records(id),
            bot_id INTEGER NOT NULL, hidden INTEGER NOT NULL CHECK(hidden IN (0,1)),
            revision INTEGER NOT NULL CHECK(revision>0));",
    )?;
    let existed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='job_saved_history_baselines')",
        [],
        |r| r.get(0),
    )?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS job_saved_history_baselines(
            record_id INTEGER PRIMARY KEY, bot_id INTEGER NOT NULL,
            revision INTEGER NOT NULL CHECK(revision>=0),
            hidden INTEGER NOT NULL CHECK(hidden IN (0,1)));
        CREATE TABLE IF NOT EXISTS job_saved_history(
            record_id INTEGER NOT NULL, bot_id INTEGER NOT NULL,
            revision INTEGER NOT NULL CHECK(revision>0),
            before_hidden INTEGER NOT NULL CHECK(before_hidden IN (0,1)),
            hidden INTEGER NOT NULL CHECK(hidden IN (0,1) AND hidden<>before_hidden),
            chat_id INTEGER NOT NULL, nonce TEXT NOT NULL UNIQUE CHECK(length(nonce)=32),
            observation INTEGER NOT NULL CHECK(observation>0), run_id INTEGER NOT NULL CHECK(run_id>0),
            source_digest TEXT NOT NULL CHECK(length(source_digest)=64),
            created_at TEXT NOT NULL, previous_digest TEXT NOT NULL,
            receipt_digest TEXT NOT NULL CHECK(length(receipt_digest)=64),
            PRIMARY KEY(record_id,revision));
        CREATE TRIGGER IF NOT EXISTS job_saved_history_no_update BEFORE UPDATE ON job_saved_history BEGIN SELECT RAISE(ABORT,'immutable visibility receipt'); END;
        CREATE TRIGGER IF NOT EXISTS job_saved_history_no_delete BEFORE DELETE ON job_saved_history BEGIN SELECT RAISE(ABORT,'immutable visibility receipt'); END;
        CREATE TRIGGER IF NOT EXISTS job_saved_baselines_no_update BEFORE UPDATE ON job_saved_history_baselines BEGIN SELECT RAISE(ABORT,'immutable visibility baseline'); END;
        CREATE TRIGGER IF NOT EXISTS job_saved_baselines_no_delete BEFORE DELETE ON job_saved_history_baselines BEGIN SELECT RAISE(ABORT,'immutable visibility baseline'); END;",
    )?;
    // Seed only on first upgrade. Re-running migration must not hide lost evidence.
    if !existed {
        tx.execute("INSERT INTO job_saved_history_baselines SELECT record_id,bot_id,revision,hidden FROM job_saved_visibility", [])?;
    }
    bounds(tx)?;
    let mut q = tx.prepare("SELECT bot_id FROM job_saved_visibility UNION SELECT bot_id FROM job_saved_history_baselines UNION SELECT bot_id FROM job_saved_history")?;
    let owners = q
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for owner in owners {
        list(tx, owner)?;
    }
    Ok(())
}

/// Lead must include this in Store's additive migration readiness predicate.
pub fn history_ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.query_row("SELECT count(*)=6 FROM sqlite_master WHERE (type='table' AND name IN ('job_saved_history','job_saved_history_baselines')) OR (type='trigger' AND name IN ('job_saved_history_no_update','job_saved_history_no_delete','job_saved_baselines_no_update','job_saved_baselines_no_delete'))", [], |r| r.get::<_, bool>(0))?
        && c.prepare("SELECT record_id,bot_id,revision,before_hidden,hidden,chat_id,nonce,observation,run_id,source_digest,created_at,previous_digest,receipt_digest FROM job_saved_history LIMIT 0").is_ok()
        && c.prepare("SELECT record_id,bot_id,revision,hidden FROM job_saved_history_baselines LIMIT 0").is_ok())
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visibility {
    pub hidden: bool,
    pub revision: i64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub revision: i64,
    pub before_hidden: bool,
    pub hidden: bool,
    pub chat: i64,
    pub observation: i64,
    pub run: i64,
    pub source_digest: String,
    pub created_at: String,
    nonce: String,
    previous: String,
    digest: String,
}
impl Receipt {
    pub fn receipt_digest(&self) -> &str {
        &self.digest
    }
    pub fn label(&self) -> &'static str {
        if self.hidden {
            "Unsaved · visibility only"
        } else {
            "Restored to saved list · visibility only"
        }
    }
    fn digest(&self, bot: i64, record: i64) -> String {
        crate::library::digest(
            serde_json::json!([
                "saved-visibility-v1",
                bot,
                record,
                self.revision,
                self.before_hidden,
                self.hidden,
                self.chat,
                self.nonce,
                self.observation,
                self.run,
                self.source_digest,
                self.created_at,
                self.previous
            ])
            .to_string()
            .as_bytes(),
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub record: i64,
    pub current: Visibility,
    /// This baseline has no reviewed provenance. Never fabricate earlier events.
    pub baseline: Visibility,
    pub baseline_label: &'static str,
    pub receipts: Vec<Receipt>,
}
fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn bounds(c: &Connection) -> rusqlite::Result<()> {
    let (heads, receipts): (i64, i64) = c.query_row("SELECT (SELECT count(*) FROM job_saved_history_baselines),(SELECT count(*) FROM job_saved_history)", [], |r| Ok((r.get(0)?,r.get(1)?)))?;
    let current: i64 = c.query_row("SELECT count(*) FROM job_saved_visibility", [], |r| {
        r.get(0)
    })?;
    if !history_ready(c)? || heads > MAX_RECORDS || current > MAX_RECORDS || receipts > MAX_TOTAL {
        return Err(invalid());
    }
    Ok(())
}
fn raw_list(
    c: &Connection,
    bot: i64,
) -> rusqlite::Result<std::collections::HashMap<i64, Visibility>> {
    let mut q=c.prepare("SELECT v.record_id,v.hidden,v.revision,r.bot_id,v.bot_id FROM job_saved_visibility v LEFT JOIN source_records r ON r.id=v.record_id WHERE v.bot_id=? OR r.bot_id=?")?;
    q.query_map(params![bot, bot], |r| {
        let (id, hidden, revision): (i64, i64, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
        if id <= 0
            || !(0..=1).contains(&hidden)
            || revision <= 0
            || r.get::<_, Option<i64>>(3)? != Some(bot)
            || r.get::<_, i64>(4)? != bot
        {
            return Err(invalid());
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
fn read_history(
    c: &Connection,
    bot: i64,
    id: i64,
    current: Visibility,
) -> rusqlite::Result<History> {
    let baseline = c
        .query_row(
            "SELECT bot_id,revision,hidden FROM job_saved_history_baselines WHERE record_id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    let baseline = match baseline {
        Some((owner, revision, hidden))
            if owner == bot
                && revision >= 0
                && (0..=1).contains(&hidden)
                && (revision != 0 || hidden == 0) =>
        {
            Visibility {
                hidden: hidden == 1,
                revision,
            }
        }
        None if current == Visibility::default() => Visibility::default(),
        _ => return Err(invalid()),
    };
    let count: i64 = c.query_row(
        "SELECT count(*) FROM job_saved_history WHERE record_id=?",
        [id],
        |r| r.get(0),
    )?;
    if count > MAX_HISTORY as i64 {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT bot_id,revision,before_hidden,hidden,chat_id,nonce,observation,run_id,source_digest,created_at,previous_digest,receipt_digest FROM job_saved_history WHERE record_id=? ORDER BY revision")?;
    let rows = q
        .query_map([id], |r| {
            let before: i64 = r.get(2)?;
            let hidden: i64 = r.get(3)?;
            if r.get::<_, i64>(0)? != bot
                || !(0..=1).contains(&before)
                || !(0..=1).contains(&hidden)
            {
                return Err(invalid());
            }
            Ok(Receipt {
                revision: r.get(1)?,
                before_hidden: before == 1,
                hidden: hidden == 1,
                chat: r.get(4)?,
                nonce: r.get(5)?,
                observation: r.get(6)?,
                run: r.get(7)?,
                source_digest: r.get(8)?,
                created_at: r.get(9)?,
                previous: r.get(10)?,
                digest: r.get(11)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut expected = baseline;
    let mut previous = String::new();
    for r in &rows {
        if r.revision != expected.revision.checked_add(1).ok_or_else(invalid)?
            || r.before_hidden != expected.hidden
            || r.hidden == r.before_hidden
            || r.observation <= 0
            || r.run <= 0
            || !hex(&r.nonce, 32)
            || !hex(&r.source_digest, 64)
            || r.created_at.len() != 24
            || r.previous != previous
            || r.digest != r.digest(bot, id)
        {
            return Err(invalid());
        }
        expected = Visibility {
            hidden: r.hidden,
            revision: r.revision,
        };
        previous = r.digest.clone();
    }
    if expected != current {
        return Err(invalid());
    }
    Ok(History {
        record: id,
        current,
        baseline,
        baseline_label: LEGACY_UNKNOWN,
        receipts: rows,
    })
}
pub fn list(
    c: &Connection,
    bot: i64,
) -> rusqlite::Result<std::collections::HashMap<i64, Visibility>> {
    bounds(c)?;
    let values = raw_list(c, bot)?;
    // Union catches orphaned/foreign evidence rather than silently filtering it out.
    let mut q=c.prepare("SELECT record_id FROM job_saved_history_baselines WHERE bot_id=?1 OR record_id IN (SELECT id FROM source_records WHERE bot_id=?1) UNION SELECT record_id FROM job_saved_history WHERE bot_id=?1 OR record_id IN (SELECT id FROM source_records WHERE bot_id=?1) UNION SELECT record_id FROM job_saved_visibility WHERE bot_id=?1")?;
    let ids = q
        .query_map([bot], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        let owner = c
            .query_row("SELECT bot_id FROM source_records WHERE id=?", [id], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?;
        if owner != Some(bot) {
            return Err(invalid());
        }
        read_history(c, bot, id, values.get(&id).copied().unwrap_or_default())?;
    }
    Ok(values)
}
fn scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(c, bot, chat)?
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
pub fn history(c: &Connection, bot: i64, chat: i64, record: i64) -> rusqlite::Result<History> {
    scope(c, bot, chat)?;
    if c.query_row(
        "SELECT bot_id FROM source_records WHERE id=?",
        [record],
        |r| r.get::<_, i64>(0),
    )? != bot
    {
        return Err(invalid());
    }
    let v = list(c, bot)?.get(&record).copied().unwrap_or_default();
    read_history(c, bot, record, v)
}
fn source(c: &Connection, bot: i64, record: &Record) -> rusqlite::Result<(i64, String)> {
    let observation = records::verified_observation(c, bot, record)?;
    let raw: String=c.query_row("SELECT json_array(o.id,o.record_id,o.run_id,o.raw_sha256,b.body_sha256,b.completed_seq,b.record_count) FROM source_observations o JOIN source_batches b ON b.run_id=o.run_id WHERE o.id=?",[observation],|r|r.get(0))?;
    Ok((
        observation,
        crate::library::digest(format!("{record:?}\n{raw}").as_bytes()),
    ))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub chat: i64,
    pub record: Record,
    pub before: Visibility,
    pub hidden: bool,
    observation: i64,
    source_digest: String,
    nonce: String,
    issued: Instant,
    seal: String,
}
impl Review {
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    pub fn observation(&self) -> i64 {
        self.observation
    }
    pub fn source_digest(&self) -> &str {
        &self.source_digest
    }
    fn binding(&self) -> String {
        crate::library::digest(
            format!(
                "{:?}",
                (
                    &self.record,
                    self.chat,
                    self.before,
                    self.hidden,
                    self.observation,
                    &self.source_digest,
                    &self.nonce
                )
            )
            .as_bytes(),
        )
    }
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    record: &Record,
    before: Visibility,
    hidden: bool,
) -> rusqlite::Result<Review> {
    scope(c, bot, chat)?;
    if record.bot != bot
        || before.hidden == hidden
        || list(c, bot)?.get(&record.id).copied().unwrap_or_default() != before
    {
        return Err(invalid());
    }
    let h = read_history(c, bot, record.id, before)?;
    let total: i64 = c.query_row("SELECT count(*) FROM job_saved_history", [], |r| r.get(0))?;
    if h.receipts.len() >= MAX_HISTORY || total >= MAX_TOTAL {
        return Err(invalid());
    }
    let (observation, source_digest) = source(c, bot, record)?;
    let mut r = Review {
        chat,
        record: record.clone(),
        before,
        hidden,
        observation,
        source_digest,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: Instant::now(),
        seal: String::new(),
    };
    r.seal = r.binding();
    Ok(r)
}
/// Compatibility entry point: the existing State separately verifies its UI token.
pub fn confirm(tx: &Transaction<'_>, bot: i64, chat: i64, review: &Review) -> rusqlite::Result<()> {
    confirm_nonce(tx, bot, chat, review, review.nonce())
}
pub fn confirm_nonce(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &Review,
    nonce: &str,
) -> rusqlite::Result<()> {
    scope(tx, bot, chat)?;
    if review.record.bot != bot
        || review.chat != chat
        || nonce != review.nonce
        || !hex(nonce, 32)
        || review.issued.elapsed() >= Duration::from_secs(300)
        || review.seal != review.binding()
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM job_saved_history WHERE nonce=?)",
            [nonce],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    if list(tx, bot)?
        .get(&review.record.id)
        .copied()
        .unwrap_or_default()
        != review.before
        || review.before.hidden == review.hidden
        || source(tx, bot, &review.record)? != (review.observation, review.source_digest.clone())
    {
        return Err(invalid());
    }
    let h = read_history(tx, bot, review.record.id, review.before)?;
    let count: i64 = tx.query_row("SELECT count(*) FROM job_saved_history", [], |r| r.get(0))?;
    if h.receipts.len() >= MAX_HISTORY || count >= MAX_TOTAL {
        return Err(invalid());
    }
    let revision = review.before.revision.checked_add(1).ok_or_else(invalid)?;
    let mut receipt = Receipt {
        revision,
        before_hidden: review.before.hidden,
        hidden: review.hidden,
        chat,
        observation: review.observation,
        run: review.record.run,
        source_digest: review.source_digest.clone(),
        created_at: tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |r| {
            r.get(0)
        })?,
        nonce: nonce.into(),
        previous: h
            .receipts
            .last()
            .map(|r| r.digest.clone())
            .unwrap_or_default(),
        digest: String::new(),
    };
    receipt.digest = receipt.digest(bot, review.record.id);
    // Internal savepoint guarantees rollback even if a caller catches the error and
    // commits the outer transaction. No partial revision, receipt or nonce claim.
    tx.execute_batch("SAVEPOINT saved_visibility_change")?;
    let result = (|| {
        tx.execute("INSERT OR IGNORE INTO job_saved_history_baselines(record_id,bot_id,revision,hidden) VALUES(?,?,?,?)",params![review.record.id,bot,review.before.revision,review.before.hidden])?;
        bounds(tx)?;
        tx.execute(
            "INSERT INTO job_saved_history VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                review.record.id,
                bot,
                revision,
                receipt.before_hidden,
                receipt.hidden,
                chat,
                nonce,
                receipt.observation,
                receipt.run,
                receipt.source_digest,
                receipt.created_at,
                receipt.previous,
                receipt.digest
            ],
        )?;
        if tx.execute("INSERT INTO job_saved_visibility(record_id,bot_id,hidden,revision) VALUES(?,?,?,?) ON CONFLICT(record_id) DO UPDATE SET hidden=excluded.hidden,revision=excluded.revision WHERE bot_id=excluded.bot_id AND revision=? AND hidden=?",params![review.record.id,bot,review.hidden,revision,review.before.revision,review.before.hidden])?!=1 { return Err(invalid()); }
        list(tx, bot)?;
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE saved_visibility_change"),
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO saved_visibility_change; RELEASE saved_visibility_change",
            )?;
            Err(e)
        }
    }
}
/// Test-fixture compatibility only. Production visibility changes require review.
#[cfg(test)]
pub fn set(
    tx: &Transaction<'_>,
    bot: i64,
    record: &Record,
    expected: Visibility,
    hidden: bool,
) -> rusqlite::Result<()> {
    let run = crate::runs::find(tx, record.run)?.ok_or_else(invalid)?;
    let r = preview(tx, bot, run.chat, record, expected, hidden)?;
    confirm(tx, bot, run.chat, &r)
}
pub fn visible(c: &Connection, bot: i64, id: i64) -> rusqlite::Result<bool> {
    Ok(!list(c, bot)?.get(&id).is_some_and(|v| v.hidden))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, job_store, runs, storage::Store};
    use std::path::PathBuf;

    struct Fixture {
        path: PathBuf,
        state: State,
    }
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "tara-c110-saved-{}.sqlite3",
                crate::native_session_auth::nonce().unwrap()
            ));
            let state = State::from_store(Store::open(&path).unwrap()).unwrap();
            let mut f = Self { path, state };
            f.ingest("Rust Engineer");
            f
        }
        fn c(&self) -> &Connection {
            self.state.store.as_ref().unwrap().connection()
        }
        fn chat(&self) -> i64 {
            self.state.current().id
        }
        fn record(&self) -> Record {
            records::list(self.c(), 0).unwrap().remove(0)
        }
        fn review(&self, hidden: bool) -> Review {
            let record = self.record();
            let before = list(self.c(), 0)
                .unwrap()
                .get(&record.id)
                .copied()
                .unwrap_or_default();
            preview(self.c(), 0, self.chat(), &record, before, hidden).unwrap()
        }
        fn apply(&mut self, r: &Review) -> rusqlite::Result<()> {
            let chat = self.chat();
            self.state
                .store
                .as_mut()
                .unwrap()
                .intelligence_write(|tx| confirm(tx, 0, chat, r))
        }
        fn ingest(&mut self, title: &str) {
            let chat = self.chat();
            self.state.draft_for(chat).replace_text("/jobs lever demo");
            assert!(self.state.send_draft());
            let r = self
                .state
                .runs
                .iter()
                .find(|r| r.status == runs::Status::AwaitingApproval)
                .unwrap()
                .clone();
            self.state.decide_run(&r, runs::Decision::Approve);
            let store = self.state.store.as_mut().unwrap();
            let runs::Execution::Tool { run, claim } = store.execute_run().unwrap() else {
                panic!("synthetic claim")
            };
            let body = serde_json::json!([{"id":"same-listing","text":title,"descriptionPlain":"Rust and SQL","categories":{},"hostedUrl":"https://example.com/job"}]);
            store
                .finish_run(
                    run.id,
                    &claim,
                    &Ok(format!(
                        "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{}",
                        run.payload, body
                    )),
                    false,
                )
                .unwrap();
            let done = runs::find(store.connection(), run.id).unwrap().unwrap();
            store.save_source(0, &done).unwrap();
        }
        fn reopen(&mut self) {
            drop(self.state.store.take());
            let replacement = State::from_store(Store::open(&self.path).unwrap()).unwrap();
            self.state = replacement;
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
    fn snapshot(c: &Connection, tables: &[&str]) -> Vec<Vec<String>> {
        tables
            .iter()
            .map(|table| {
                let mut q = c
                    .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
                    .unwrap();
                let n = q.column_count();
                q.query_map([], |r| {
                    Ok((0..n)
                        .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                        .collect::<Vec<_>>()
                        .join("|"))
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
            })
            .collect()
    }
    const OWN_TABLES: &[&str] = &[
        "job_saved_visibility",
        "job_saved_history_baselines",
        "job_saved_history",
    ];

    #[test]
    fn reviewed_cycle_same_state_stale_revision_replay_and_restart() {
        let mut f = Fixture::new();
        let record = f.record();
        let no_change = snapshot(f.c(), OWN_TABLES);
        let old = f.review(true);
        let pending_same_state = f.review(true);
        assert_eq!(no_change, snapshot(f.c(), OWN_TABLES));
        assert!(preview(f.c(), 0, f.chat(), &record, Visibility::default(), false).is_err());
        f.apply(&old).unwrap();
        assert!(f.apply(&old).is_err());
        let restore = f.review(false);
        f.apply(&restore).unwrap();
        assert!(visible(f.c(), 0, record.id).unwrap());
        // Same hidden flag as preview, different revision: cannot revive approval.
        assert!(f.apply(&pending_same_state).is_err());
        let h = history(f.c(), 0, f.chat(), record.id).unwrap();
        assert_eq!(
            h.current,
            Visibility {
                hidden: false,
                revision: 2
            }
        );
        assert_eq!(
            h.receipts
                .iter()
                .map(|r| (r.revision, r.hidden))
                .collect::<Vec<_>>(),
            vec![(1, true), (2, false)]
        );
        assert!(h.receipts[0].label().contains("visibility only"));
        assert_eq!(h.baseline_label, LEGACY_UNKNOWN);
        f.reopen();
        assert_eq!(history(f.c(), 0, f.chat(), record.id).unwrap(), h);
        assert!(f.apply(&old).is_err());
        assert!(f.apply(&restore).is_err());
    }

    #[test]
    fn scope_expiry_nonce_and_forged_review_fail_without_writes() {
        let mut f = Fixture::new();
        let r = f.review(true);
        let initial = snapshot(f.c(), OWN_TABLES);
        let chat = f.chat();
        assert!(preview(f.c(), 1, chat, &r.record, r.before, true).is_err());
        assert!(history(f.c(), 1, chat, r.record.id).is_err());
        assert!(history(f.c(), 0, chat + 999, r.record.id).is_err());
        for (bot, selected_chat, token) in [
            (1, chat, r.nonce()),
            (0, chat + 999, r.nonce()),
            (0, chat, "wrong"),
        ] {
            assert!(
                f.state
                    .store
                    .as_mut()
                    .unwrap()
                    .intelligence_write(|tx| confirm_nonce(tx, bot, selected_chat, &r, token))
                    .is_err()
            );
        }
        let mut expired = r.clone();
        expired.issued = Instant::now() - Duration::from_secs(300);
        assert!(f.apply(&expired).is_err());
        for field in 0..5 {
            let mut forged = r.clone();
            match field {
                0 => forged.record.title.push_str(" forged"),
                1 => forged.before.revision += 2,
                2 => forged.chat += 1,
                3 => forged.hidden = false,
                _ => forged.nonce = "f".repeat(32),
            }
            assert!(f.apply(&forged).is_err());
        }
        f.state.archive_current();
        f.state.checkpoint();
        assert!(f.apply(&r).is_err());
        assert!(history(f.c(), 0, chat, r.record.id).is_err());
        assert_eq!(snapshot(f.c(), OWN_TABLES), initial);
    }

    #[test]
    fn changed_replaced_and_forged_source_observations_reject() {
        let mut f = Fixture::new();
        let r = f.review(true);
        f.c()
            .execute(
                "UPDATE source_observations SET raw_sha256=? WHERE id=?",
                params!["f".repeat(64), r.observation],
            )
            .unwrap();
        assert!(f.apply(&r).is_err());
        // A forged current source cannot obtain a new review either.
        assert!(preview(f.c(), 0, f.chat(), &f.record(), r.before, true).is_err());
        let mut f = Fixture::new();
        let r = f.review(true);
        f.ingest("Rust Engineer"); // Identical display text, new observation identity.
        assert_eq!(f.record().id, r.record.id);
        assert_ne!(f.record().run, r.record.run);
        assert!(f.apply(&r).is_err());
        assert!(snapshot(f.c(), OWN_TABLES).iter().all(Vec::is_empty));
        let fresh = f.review(true);
        assert_ne!(fresh.observation, r.observation);
        f.apply(&fresh).unwrap();
    }

    #[test]
    fn failure_rolls_back_receipt_revision_and_nonce_even_when_outer_commits() {
        let mut f = Fixture::new();
        let r = f.review(true);
        let before = snapshot(f.c(), OWN_TABLES);
        f.c().execute_batch("CREATE TRIGGER synthetic_saved_failure BEFORE INSERT ON job_saved_visibility BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        let chat = f.chat();
        // Intentionally catch the inner error and COMMIT the outer transaction.
        f.state
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                assert!(confirm(tx, 0, chat, &r).is_err());
                Ok(())
            })
            .unwrap();
        assert_eq!(snapshot(f.c(), OWN_TABLES), before);
        f.c()
            .execute_batch("DROP TRIGGER synthetic_saved_failure")
            .unwrap();
        f.apply(&r).unwrap(); // Failed confirmation did not consume nonce.
        let restore = f.review(false);
        f.c().execute_batch("CREATE TRIGGER synthetic_saved_update_failure BEFORE UPDATE ON job_saved_visibility BEGIN SELECT RAISE(ABORT,'fixture update failure'); END;").unwrap();
        let before = snapshot(f.c(), OWN_TABLES);
        f.state
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                assert!(confirm(tx, 0, chat, &restore).is_err());
                Ok(())
            })
            .unwrap();
        assert_eq!(snapshot(f.c(), OWN_TABLES), before);
    }

    #[test]
    fn immutable_tamper_and_capacity_fail_closed_without_pruning() {
        let mut f = Fixture::new();
        let r = f.review(true);
        f.apply(&r).unwrap();
        assert!(
            f.c()
                .execute("UPDATE job_saved_history SET hidden=0", [])
                .is_err()
        );
        assert!(f.c().execute("DELETE FROM job_saved_history", []).is_err());
        assert!(
            f.c()
                .execute("DELETE FROM job_saved_history_baselines", [])
                .is_err()
        );
        // Simulate corruption outside the API, then restore the schema guard.
        let guard: String = f
            .c()
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name='job_saved_history_no_update'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        f.c().execute_batch("DROP TRIGGER job_saved_history_no_update; UPDATE job_saved_history SET source_digest=printf('%064d',0)").unwrap();
        f.c().execute_batch(&guard).unwrap();
        assert!(history(f.c(), 0, f.chat(), r.record.id).is_err());
        assert!(list(f.c(), 0).is_err());
        assert!(f.apply(&r).is_err());

        let mut f = Fixture::new();
        for i in 0..MAX_HISTORY {
            let r = f.review(i % 2 == 0);
            f.apply(&r).unwrap();
        }
        let before = snapshot(f.c(), OWN_TABLES);
        assert!(
            preview(
                f.c(),
                0,
                f.chat(),
                &f.record(),
                Visibility {
                    hidden: false,
                    revision: MAX_HISTORY as i64
                },
                true
            )
            .is_err()
        );
        assert_eq!(
            history(f.c(), 0, f.chat(), f.record().id)
                .unwrap()
                .receipts
                .len(),
            MAX_HISTORY
        );
        assert_eq!(snapshot(f.c(), OWN_TABLES), before);
        let mut f = Fixture::new();
        let r = f.review(true);
        f.c().execute_batch("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10000) INSERT INTO job_saved_history SELECT x+10000,99,1,0,1,999,printf('%032x',x),1,1,printf('%064d',0),'2026-12-13T00:00:00.000Z','',printf('%064d',0) FROM n").unwrap();
        assert!(f.apply(&r).is_err());
        assert!(preview(f.c(), 0, f.chat(), &r.record, r.before, true).is_err());
        assert_eq!(
            f.c()
                .query_row("SELECT count(*) FROM job_saved_history", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            MAX_TOTAL
        );
        assert!(raw_list(f.c(), 0).unwrap().is_empty());
    }

    #[test]
    fn legacy_migration_is_current_only_unknown_and_idempotent() {
        let mut f = Fixture::new();
        let record = f.record();
        // Exact legacy layout: visibility existed; no receipt/history tables.
        f.c()
            .execute_batch("DROP TABLE job_saved_history; DROP TABLE job_saved_history_baselines")
            .unwrap();
        f.c()
            .execute(
                "INSERT INTO job_saved_visibility VALUES(?,0,1,7)",
                [record.id],
            )
            .unwrap();
        f.state
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(migrate)
            .unwrap();
        let h = history(f.c(), 0, f.chat(), record.id).unwrap();
        assert_eq!(
            h.current,
            Visibility {
                hidden: true,
                revision: 7
            }
        );
        assert_eq!(h.baseline, h.current);
        assert_eq!(h.baseline_label, LEGACY_UNKNOWN);
        assert!(h.receipts.is_empty());
        let restore = f.review(false);
        f.apply(&restore).unwrap();
        f.state
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(migrate)
            .unwrap();
        f.reopen();
        let h = history(f.c(), 0, f.chat(), record.id).unwrap();
        assert_eq!(h.baseline.revision, 7);
        assert_eq!(h.current.revision, 8);
        assert_eq!(h.receipts.len(), 1);
        assert_eq!(
            h.receipts[0].label(),
            "Restored to saved list · visibility only"
        );
        // Migration cannot reinterpret a changed current row as a new baseline.
        f.c()
            .execute("UPDATE job_saved_visibility SET revision=9", [])
            .unwrap();
        assert!(
            f.state
                .store
                .as_mut()
                .unwrap()
                .intelligence_write(migrate)
                .is_err()
        );
    }

    #[test]
    fn visibility_preserves_pinned_drafts_shortlists_ats_and_source_evidence() {
        let mut f = Fixture::new();
        let record = f.record();
        f.c().execute_batch("INSERT INTO job_candidate_versions(id,facts) VALUES(1,'[\"Synthetic\",\"\",\"Rust\",\"\",\"\",\"\",\"\",\"\"]');
            INSERT INTO job_resume_versions(id,bot_id,library_id,name,sha256) VALUES(1,0,1,'Synthetic',printf('%064d',0));
            INSERT INTO local_ats_transfers(id,owner,digest,intent,manifest,status) VALUES(1,0,'synthetic-independent-evidence','synthetic','{}','unknown');
            INSERT INTO local_ats_actions VALUES(1,'submit','synthetic-request','unknown',NULL);").unwrap();
        f.c().execute("INSERT INTO job_application_drafts(id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status) VALUES(1,0,?,?,1,1,'demo','Pinned title','https://example.com/job','cancelled')",params![record.id,record.run]).unwrap();
        let chat = f.chat();
        let artifact = f
            .state
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                crate::structured_store::save(
                    tx,
                    0,
                    chat,
                    None,
                    &crate::structured_store::Content::starter(false),
                )?;
                tx.query_row("SELECT id FROM local_structured_artifacts WHERE bot_id=0 ORDER BY id DESC LIMIT 1", [], |r| r.get::<_, i64>(0))
            })
            .unwrap();
        f.c()
            .execute(
                "INSERT INTO local_job_shortlist_receipts VALUES(?,0,?,1,?,?)",
                params![artifact, chat, "a".repeat(64), "[]"],
            )
            .unwrap();
        let tables = &[
            "source_records",
            "source_batches",
            "source_observations",
            "source_job_descriptions",
            "agent_runs",
            "agent_run_events",
            "job_candidate_versions",
            "job_resume_versions",
            "job_application_drafts",
            "job_field_reviews",
            "job_preparation_revisions",
            "local_job_shortlist_receipts",
            "local_structured_artifacts",
            "local_ats_transfers",
            "local_ats_actions",
        ];
        let before = snapshot(f.c(), tables);
        for hidden in [true, false] {
            let r = f.review(hidden);
            f.apply(&r).unwrap();
            assert_eq!(snapshot(f.c(), tables), before);
            assert!(
                job_store::removal(f.c(), 0, job_store::RemovalKind::CandidateHistory).is_err()
            );
            assert!(
                job_store::removal(f.c(), 0, job_store::RemovalKind::CancelledDraft(1)).is_err()
            );
        }
    }

    #[test]
    fn independent_reviewed_data_rights_does_not_remove_visibility_history() {
        let mut f = Fixture::new();
        let r = f.review(true);
        f.apply(&r).unwrap();
        f.c()
            .execute(
                "INSERT INTO job_candidate_versions(facts) VALUES(?)",
                ["[\"Synthetic\",\"\",\"Rust\",\"\",\"\",\"\",\"\",\"\"]"],
            )
            .unwrap();
        let before = snapshot(f.c(), OWN_TABLES);
        f.c().execute_batch("INSERT INTO job_resume_versions(id,bot_id,library_id,name,sha256) VALUES(1,0,1,'Synthetic',printf('%064d',0));").unwrap();
        f.c().execute("INSERT INTO job_application_drafts(id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status) VALUES(1,0,?,?,1,1,'demo','Synthetic','https://example.com/job','cancelled')",params![r.record.id,r.record.run]).unwrap();
        assert!(job_store::removal(f.c(), 0, job_store::RemovalKind::CandidateHistory).is_err());
        assert!(job_store::removal(f.c(), 0, job_store::RemovalKind::ResumeSelections).is_err());
        for kind in [
            job_store::RemovalKind::CancelledDraft(1),
            job_store::RemovalKind::ResumeSelections,
            job_store::RemovalKind::CandidateHistory,
        ] {
            let review = job_store::removal(f.c(), 0, kind).unwrap();
            f.state
                .store
                .as_mut()
                .unwrap()
                .intelligence_write(|tx| job_store::remove_reviewed(tx, 0, &review))
                .unwrap();
            assert_eq!(snapshot(f.c(), OWN_TABLES), before);
        }
        assert_eq!(snapshot(f.c(), OWN_TABLES), before);
        assert_eq!(records::list(f.c(), 0).unwrap(), vec![r.record.clone()]);
        assert_eq!(
            history(f.c(), 0, f.chat(), r.record.id)
                .unwrap()
                .receipts
                .len(),
            1
        );
        // Data-rights operation never restores saved visibility or replays review.
        assert!(!visible(f.c(), 0, r.record.id).unwrap());
        assert!(f.apply(&r).is_err());
    }
}
