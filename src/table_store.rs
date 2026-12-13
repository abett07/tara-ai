//! Agent-owned local tables and reviewed formula definitions.
use crate::artifact_table::ArtifactTable;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

const MAX_JSON: usize = 512 * 1024;
const MAX_TABLES: i64 = 32;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
}
pub fn parse(raw: &str) -> Result<ArtifactTable, String> {
    if raw.len() > MAX_JSON {
        return Err("Table JSON exceeds the input limit.".into());
    }
    let data: Data = serde_json::from_str(raw).map_err(|_| {
        "Enter a JSON object containing columns and rows (strings only).".to_owned()
    })?;
    ArtifactTable::new(data.columns, data.rows)
}
pub fn encode(table: &ArtifactTable) -> String {
    serde_json::json!({"columns":table.columns,"rows":table.rows}).to_string()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub title: String,
    pub data: ArtifactTable,
    pub formulas: Option<String>,
}
pub const HISTORY_LIMIT: usize = 32;
const HISTORY_COUNT: i64 = 8192;
const HISTORY_BYTES: i64 = 64 * 1024 * 1024;

// Lead: readiness must include both new tables and all five triggers below,
// then run migrate inside the existing workspace migration transaction. Never
// backfill invented revisions or depend on cleaning/import/report receipts.
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    atomic(tx, "table_migrate", || {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS local_table_artifacts(
            id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,
            revision INTEGER NOT NULL CHECK(revision>0),title TEXT NOT NULL,
            data TEXT NOT NULL CHECK(length(data)<=524288));
            CREATE TABLE IF NOT EXISTS local_table_formulas(table_id INTEGER PRIMARY KEY REFERENCES local_table_artifacts(id) ON DELETE CASCADE,revision INTEGER NOT NULL CHECK(revision>0),definitions TEXT NOT NULL CHECK(length(definitions)<=65536));
            CREATE TABLE IF NOT EXISTS local_table_versions(table_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),snapshot TEXT NOT NULL CHECK(length(CAST(snapshot AS BLOB))<=1048576),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(table_id,revision)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS local_table_restores(table_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,revision INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_digest TEXT NOT NULL,nonce TEXT NOT NULL UNIQUE,PRIMARY KEY(table_id,revision));
            CREATE TRIGGER IF NOT EXISTS table_versions_immutable BEFORE UPDATE ON local_table_versions BEGIN SELECT RAISE(ABORT,'immutable table revision'); END;
            CREATE TRIGGER IF NOT EXISTS table_versions_no_delete BEFORE DELETE ON local_table_versions WHEN EXISTS(SELECT 1 FROM local_table_artifacts WHERE id=OLD.table_id) BEGIN SELECT RAISE(ABORT,'immutable table revision'); END;
            CREATE TRIGGER IF NOT EXISTS table_restores_immutable BEFORE UPDATE ON local_table_restores BEGIN SELECT RAISE(ABORT,'immutable table restore'); END;
            CREATE TRIGGER IF NOT EXISTS table_restores_no_delete BEFORE DELETE ON local_table_restores WHEN EXISTS(SELECT 1 FROM local_table_artifacts WHERE id=OLD.table_id) BEGIN SELECT RAISE(ABORT,'immutable table restore'); END;
            CREATE TRIGGER IF NOT EXISTS table_history_delete AFTER DELETE ON local_table_artifacts BEGIN DELETE FROM local_table_versions WHERE table_id=OLD.id; DELETE FROM local_table_restores WHERE table_id=OLD.id; DELETE FROM local_table_formulas WHERE table_id=OLD.id; END;",
        )?;
        let mut q = tx.prepare("SELECT id FROM local_table_artifacts ORDER BY id LIMIT 8193")?;
        let ids = q
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.len() > HISTORY_COUNT as usize {
            return Err(invalid());
        }
        for id in ids {
            capture(tx, &snapshot(tx, id)?)?;
        }
        Ok(())
    })
}
fn atomic(
    tx: &Transaction<'_>,
    name: &str,
    f: impl FnOnce() -> rusqlite::Result<()>,
) -> rusqlite::Result<()> {
    tx.execute_batch(&format!("SAVEPOINT {name}"))?;
    match f() {
        Ok(()) => tx.execute_batch(&format!("RELEASE {name}")),
        Err(e) => {
            tx.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}"))?;
            Err(e)
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    id: i64,
    bot: i64,
    revision: i64,
    title: String,
    data: String,
    formulas: Option<String>,
    formula_revision: Option<i64>,
}
impl Snapshot {
    fn table(&self) -> rusqlite::Result<Table> {
        let data = parse(&self.data).map_err(|_| invalid())?;
        if self.id <= 0
            || self.revision <= 0
            || !valid_title(&self.title)
            || match &self.formulas {
                Some(raw) => {
                    self.formula_revision != Some(self.revision) || !consistent(&data, raw)
                }
                None => self.formula_revision.is_some(),
            }
        {
            return Err(invalid());
        }
        Ok(Table {
            id: self.id,
            bot: self.bot,
            revision: self.revision,
            title: self.title.clone(),
            data,
            formulas: self.formulas.clone(),
        })
    }
    fn raw(&self) -> rusqlite::Result<String> {
        self.table()?;
        serde_json::to_string(self).map_err(|_| invalid())
    }
}
fn snapshot(c: &Connection, id: i64) -> rusqlite::Result<Snapshot> {
    c.query_row("SELECT t.id,t.bot_id,t.revision,t.title,t.data,f.definitions,f.revision FROM local_table_artifacts t LEFT JOIN local_table_formulas f ON f.table_id=t.id WHERE t.id=?", [id], |r| Ok(Snapshot { id:r.get(0)?,bot:r.get(1)?,revision:r.get(2)?,title:r.get(3)?,data:r.get(4)?,formulas:r.get(5)?,formula_revision:r.get(6)? }))
}
fn capture(tx: &Transaction<'_>, s: &Snapshot) -> rusqlite::Result<()> {
    let raw = s.raw()?;
    let digest = crate::library::digest(raw.as_bytes());
    let existing: Option<(i64,String,String)> = tx.query_row("SELECT bot_id,snapshot,digest FROM local_table_versions WHERE table_id=? AND revision=?",params![s.id,s.revision], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    if let Some(old) = existing {
        return if old == (s.bot, raw, digest) {
            Ok(())
        } else {
            Err(invalid())
        };
    }
    let (count, bytes, local): (i64,i64,i64) = tx.query_row("SELECT count(*),coalesce(sum(length(CAST(snapshot AS BLOB))+64),0),coalesce(sum(table_id=?),0) FROM local_table_versions",[s.id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if raw.len() > 1048576
        || count >= HISTORY_COUNT
        || local >= HISTORY_LIMIT as i64
        || bytes
            .checked_add(raw.len() as i64 + 64)
            .is_none_or(|n| n > HISTORY_BYTES)
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO local_table_versions VALUES(?,?,?,?,?)",
        params![s.id, s.bot, s.revision, raw, digest],
    )?;
    Ok(())
}
fn valid_title(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= 160 && !s.chars().any(char::is_control)
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Table> {
    let raw: String = r.get(4)?;
    let t = Table {
        id: r.get(0)?,
        bot: r.get(1)?,
        revision: r.get(2)?,
        title: r.get(3)?,
        data: parse(&raw).map_err(|_| invalid())?,
        formulas: r.get(5)?,
    };
    if t.id <= 0 || t.revision <= 0 || !valid_title(&t.title) {
        return Err(invalid());
    }
    let formula_revision: Option<i64> = r.get(6)?;
    if let Some(raw) = &t.formulas {
        if formula_revision != Some(t.revision) || !consistent(&t.data, raw) {
            return Err(invalid());
        }
    } else if formula_revision.is_some() {
        return Err(invalid());
    }
    Ok(t)
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Table>> {
    let mut q=c.prepare("SELECT t.id,t.bot_id,t.revision,t.title,t.data,f.definitions,f.revision FROM local_table_artifacts t LEFT JOIN local_table_formulas f ON f.table_id=t.id WHERE t.bot_id=? ORDER BY t.id DESC LIMIT 33")?;
    let rows = q
        .query_map([bot], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > MAX_TABLES as usize {
        return Err(invalid());
    }
    Ok(rows)
}
fn consistent(data: &ArtifactTable, raw: &str) -> bool {
    crate::table_formula::Preview::prepare(data, raw)
        .and_then(|p| p.apply(data, raw))
        .is_ok_and(|calculated| calculated == *data)
}
#[cfg(test)]
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Table>,
    title: &str,
    data: &ArtifactTable,
) -> rusqlite::Result<()> {
    save_with_formulas(
        tx,
        bot,
        chat,
        expected,
        title,
        data,
        expected.and_then(|t| t.formulas.as_deref()),
    )
}
pub fn save_with_formulas(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Table>,
    title: &str,
    data: &ArtifactTable,
    formulas: Option<&str>,
) -> rusqlite::Result<()> {
    atomic(tx, "table_save", || {
        save_inner(tx, bot, chat, expected, title, data, formulas, None)
    })
}
fn save_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Table>,
    title: &str,
    data: &ArtifactTable,
    formulas: Option<&str>,
    exact_data: Option<&str>,
) -> rusqlite::Result<()> {
    if formulas.is_some_and(|raw| !consistent(data, raw)) {
        return Err(invalid());
    }
    if !crate::runs::owner_exists(tx, bot, chat)? || !valid_title(title) || data.validate().is_err()
    {
        return Err(invalid());
    }
    let raw = exact_data
        .map(str::to_owned)
        .unwrap_or_else(|| encode(data));
    if parse(&raw).map_err(|_| invalid())? != *data {
        return Err(invalid());
    }
    if raw.len() > MAX_JSON {
        return Err(invalid());
    }
    let (id, revision) = if let Some(e) = expected {
        let current=tx.query_row("SELECT t.id,t.bot_id,t.revision,t.title,t.data,f.definitions,f.revision FROM local_table_artifacts t LEFT JOIN local_table_formulas f ON f.table_id=t.id WHERE t.id=? AND t.bot_id=?",params![e.id,bot],row).optional()?;
        if current.as_ref() != Some(e) || e.bot != bot {
            return Err(invalid());
        }
        capture(tx, &snapshot(tx, e.id)?)?;
        let next = e.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute("UPDATE local_table_artifacts SET revision=?,title=?,data=? WHERE id=? AND bot_id=? AND revision=?",params![next,title,raw,e.id,bot,e.revision])?!=1{return Err(invalid());}
        (e.id, next)
    } else {
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM local_table_artifacts WHERE bot_id=?",
            [bot],
            |r| r.get(0),
        )?;
        if count >= MAX_TABLES {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_table_artifacts(bot_id,revision,title,data) VALUES(?,1,?,?)",
            params![bot, title, raw],
        )?;
        (tx.last_insert_rowid(), 1)
    };
    if let Some(raw) = formulas {
        tx.execute("INSERT INTO local_table_formulas(table_id,revision,definitions) VALUES(?,?,?) ON CONFLICT(table_id) DO UPDATE SET revision=excluded.revision,definitions=excluded.definitions",params![id,revision,raw])?;
    } else {
        tx.execute("DELETE FROM local_table_formulas WHERE table_id=?", [id])?;
    }
    capture(tx, &snapshot(tx, id)?)?;
    Ok(())
}
/// Exact saved bytes and formula revision are private to prevent review mutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub revision: i64,
    pub digest: String,
    pub table: Table,
    snapshot: Snapshot,
}
fn scope(c: &Connection, bot: i64, chat: i64, current: &Table) -> rusqlite::Result<()> {
    if current.bot != bot
        || !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || snapshot(c, current.id)?.table()? != *current
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn history(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Table,
) -> rusqlite::Result<Vec<Version>> {
    scope(c, bot, chat, current)?;
    owned_history(c, bot, current)
}
// Internal read-only verification for owner-scoped receipt inventories. Unlike
// restore review, this does not depend on the original chat still being active.
pub(crate) fn owned_history(
    c: &Connection,
    bot: i64,
    current: &Table,
) -> rusqlite::Result<Vec<Version>> {
    if current.bot != bot || snapshot(c, current.id)?.table()? != *current {
        return Err(invalid());
    }
    let mut q = c.prepare("SELECT bot_id,revision,snapshot,digest FROM local_table_versions WHERE table_id=? ORDER BY revision DESC LIMIT 33")?;
    let mut rows = q.query([current.id])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let owner: i64 = r.get(0)?;
        let revision: i64 = r.get(1)?;
        let raw: String = r.get(2)?;
        let digest: String = r.get(3)?;
        if raw.len() > 1048576 || crate::library::digest(raw.as_bytes()) != digest {
            return Err(invalid());
        }
        let s: Snapshot = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if owner != bot
            || s.bot != bot
            || s.id != current.id
            || s.revision != revision
            || revision > current.revision
            || s.raw()? != raw
        {
            return Err(invalid());
        }
        out.push(Version {
            revision,
            digest,
            table: s.table()?,
            snapshot: s,
        });
    }
    if out.is_empty() || out.len() > HISTORY_LIMIT || out[0].snapshot != snapshot(c, current.id)? {
        return Err(invalid());
    }
    // A legacy baseline may begin above r1; all subsequent saves must be contiguous.
    if out
        .windows(2)
        .any(|w| w[0].revision.checked_sub(1) != Some(w[1].revision))
    {
        return Err(invalid());
    }
    Ok(out)
}
#[derive(Clone, Debug)]
pub struct RestoreReview {
    chat: i64,
    current: Table,
    current_snapshot: Snapshot,
    current_digest: String,
    version: Version,
    nonce: String,
    until: std::time::Instant,
}
impl RestoreReview {
    pub fn matches_nonce(&self, nonce: &str) -> bool {
        self.nonce == nonce
    }
}
fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn preview_restore(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Table,
    revision: i64,
    digest: &str,
    nonce: &str,
) -> rusqlite::Result<RestoreReview> {
    if !hex(nonce, 32)
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_table_restores WHERE nonce=?)",
            [nonce],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let rows = history(c, bot, chat, current)?;
    let prior = rows
        .iter()
        .find(|v| v.revision == revision && v.digest == digest && revision < current.revision)
        .ok_or_else(invalid)?
        .clone();
    Ok(RestoreReview {
        chat,
        current: current.clone(),
        current_snapshot: rows[0].snapshot.clone(),
        current_digest: rows[0].digest.clone(),
        version: prior,
        nonce: nonce.into(),
        until: std::time::Instant::now() + std::time::Duration::from_secs(300),
    })
}
/// Restores exact values/definitions as a new revision. Formula revision is rebound
/// to that new revision; the source snapshot retains its original formula revision.
/// No source/report receipt is created, copied or renewed; pinned references and
/// exports remain historical. Active refresh policies for this owner/table stop;
/// pinned widgets and refresh receipts are untouched. No refresh or dispatch occurs.
pub fn restore(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &RestoreReview,
) -> rusqlite::Result<()> {
    if review.chat != chat || review.current.bot != bot || std::time::Instant::now() >= review.until
    {
        return Err(invalid());
    }
    let fresh = preview_restore(
        tx,
        bot,
        chat,
        &review.current,
        review.version.revision,
        &review.version.digest,
        &review.nonce,
    )?;
    if fresh.version != review.version
        || fresh.current_snapshot != review.current_snapshot
        || fresh.current_digest != review.current_digest
    {
        return Err(invalid());
    }
    atomic(tx, "table_restore", || {
        let s = &review.version.snapshot;
        let table = s.table()?;
        save_inner(
            tx,
            bot,
            chat,
            Some(&review.current),
            &s.title,
            &table.data,
            s.formulas.as_deref(),
            Some(&s.data),
        )?;
        // Restore is an edit, never inherited refresh authorization. Restrict
        // existing policies atomically without changing pinned widgets/receipts.
        // Optional presence keeps legacy/standalone migrations independent.
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='local_dashboard_refresh')", [], |r| r.get::<_, bool>(0))? {
            tx.execute("UPDATE local_dashboard_refresh SET active=0 WHERE bot_id=? AND source_id=? AND active=1", params![bot,s.id])?;
        }
        tx.execute(
            "INSERT INTO local_table_restores VALUES(?,?,?,?,?,?,?)",
            params![
                s.id,
                bot,
                chat,
                review.current.revision.checked_add(1).ok_or_else(invalid)?,
                s.revision,
                review.version.digest,
                review.nonce
            ],
        )?;
        Ok(())
    })
}

/// Lead State hook: add `table_history: table_store::HistoryPanel` (Default).
/// Clear on owner/chat/navigation/archive/editor/draft/formula changes, save,
/// restore, deletion, workspace reload and cancel. Selection/authorization must
/// be rechecked by State before every action; rendering is not authorization.
#[derive(Default)]
pub struct HistoryPanel {
    pub selected: Option<(i64, Table, Vec<Version>)>,
    pub review: Option<RestoreReview>,
}
impl HistoryPanel {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn inspect(
        &mut self,
        c: &Connection,
        bot: i64,
        chat: i64,
        current: &Table,
    ) -> rusqlite::Result<()> {
        self.clear();
        self.selected = Some((chat, current.clone(), history(c, bot, chat, current)?));
        Ok(())
    }
    pub fn review(
        &mut self,
        c: &Connection,
        bot: i64,
        chat: i64,
        current: &Table,
        revision: i64,
        digest: &str,
        nonce: &str,
    ) -> rusqlite::Result<()> {
        self.review = None;
        if !self
            .selected
            .as_ref()
            .is_some_and(|(ch, t, _)| *ch == chat && t == current)
        {
            return Err(invalid());
        }
        self.review = Some(preview_restore(
            c, bot, chat, current, revision, digest, nonce,
        )?);
        Ok(())
    }
    /// Consume the UI review even on failure; pass this through intelligence_write
    /// to restore, then reload tables and clear editors/previews on success.
    pub fn take_confirmation(
        &mut self,
        chat: i64,
        current: &Table,
        nonce: &str,
    ) -> rusqlite::Result<RestoreReview> {
        let review = self.review.take().ok_or_else(invalid)?;
        if review.chat != chat
            || review.current != *current
            || review.nonce != nonce
            || std::time::Instant::now() >= review.until
            || !self
                .selected
                .as_ref()
                .is_some_and(|(ch, t, _)| *ch == chat && t == current)
        {
            return Err(invalid());
        }
        Ok(review)
    }
}
#[derive(Clone, Debug)]
pub enum HistoryAction {
    Inspect {
        chat: i64,
        current: Table,
    },
    Review {
        chat: i64,
        current: Table,
        revision: i64,
        digest: String,
    },
    Confirm {
        chat: i64,
        current: Table,
        nonce: String,
    },
    Close,
}
/// Lead UI hook: append to each saved table in existing Spaces. `enabled` requires
/// selected owner, exact current nonarchived chat, no busy/write or dirty editor.
/// Route callback through State, recheck these gates and exact Table/chat; Review
/// generates native_session_auth::nonce(), Confirm consumes take_confirmation and
/// calls restore in intelligence_write. Never use generic save/recalculation or
/// dispatch/refresh hooks to confirm. Refresh only the local saved-table listing.
pub fn history_card<S: 'static>(
    panel: &HistoryPanel,
    current: &Table,
    chat: i64,
    enabled: bool,
    k: &rune_kit::Kit,
    action: fn(&mut S, HistoryAction),
) -> rune::El {
    use rune_kit::{Button, ButtonVariant};
    let expected = current.clone();
    let mut card = rune::col().gap(8.0).child(
        Button::new("Inspect immutable table history")
            .disabled(!enabled)
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut S| {
                action(
                    s,
                    HistoryAction::Inspect {
                        chat,
                        current: expected.clone(),
                    },
                )
            })
            .build(k)
            .key(format!("table-history-{}", current.id)),
    );
    if let Some((selected_chat, selected, rows)) = &panel.selected {
        if *selected_chat == chat && selected == current {
            card = card.child(rune::text("Exact saved title, data and formula definitions. Maximum 32 revisions per table, 8192 workspace revisions, 64 MiB snapshot/digest bytes. Capacity rejects saves; no pruning. Table deletion removes history. Source/report receipts and exports remain historical; restoration grants no attestation or refresh authority.").color(k.c.text_muted).wrap());
            for v in rows {
                card = card.child(rune::text(format!("Revision {} · SHA-256 {}\nTitle: {}\nExact data: {}\nFormula revision: {:?}\nDefinitions (null means absent): {}",v.revision,v.digest,v.table.title,v.snapshot.data,v.snapshot.formula_revision,serde_json::to_string(&v.snapshot.formulas).unwrap_or_default())).color(k.c.text_base).wrap());
                if v.revision < current.revision {
                    let expected = current.clone();
                    let revision = v.revision;
                    let digest = v.digest.clone();
                    card = card.child(
                        Button::new("Review restore as new revision")
                            .disabled(!enabled)
                            .on_press(move |s: &mut S| {
                                action(
                                    s,
                                    HistoryAction::Review {
                                        chat,
                                        current: expected.clone(),
                                        revision,
                                        digest: digest.clone(),
                                    },
                                )
                            })
                            .build(k)
                            .key(format!("table-history-review-{}-{}", current.id, revision)),
                    );
                }
            }
            if let Some(r) = &panel.review {
                if r.chat == chat && r.current == *current {
                    let nonce = r.nonce.clone();
                    let expected = current.clone();
                    card = card.child(rune::text(format!("Restore table #{} r{} SHA-256 {} over current r{} SHA-256 {} as NEW r{}. Exact title/data/definitions above; formula revision will be the new revision. Five-minute one-use confirmation. Existing automatic refresh policies for this owner/table will stop and need separate review to enable again. No source/report re-attestation or dashboard refresh.",current.id,r.version.revision,r.version.digest,current.revision,r.current_digest,current.revision.saturating_add(1))).color(k.c.text_muted).wrap())
                        .child(Button::new("Confirm reviewed new revision").disabled(!enabled || std::time::Instant::now() >= r.until).variant(ButtonVariant::Submit).on_press(move |s: &mut S|action(s,HistoryAction::Confirm {chat,current:expected.clone(),nonce:nonce.clone()})).build(k).key(format!("table-history-confirm-{}",current.id)));
                }
            }
            card = card.child(
                Button::new("Close history")
                    .on_press(move |s: &mut S| action(s, HistoryAction::Close))
                    .build(k),
            );
        }
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1),(12,0);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        c
    }
    fn sample() -> ArtifactTable {
        parse(r#"{"columns":["Input","Output"],"rows":[["2","6"]]}"#).unwrap()
    }
    fn edit(c: &mut Connection, old: Option<&Table>, title: &str, formulas: Option<&str>) -> Table {
        let tx = c.transaction().unwrap();
        save_with_formulas(&tx, 0, 10, old, title, &sample(), formulas).unwrap();
        tx.commit().unwrap();
        list(c, 0).unwrap().remove(0)
    }
    fn review(c: &Connection, t: &Table, revision: i64, nonce: char) -> RestoreReview {
        let v = history(c, 0, 10, t)
            .unwrap()
            .into_iter()
            .find(|v| v.revision == revision)
            .unwrap();
        preview_restore(
            c,
            0,
            10,
            t,
            revision,
            &v.digest,
            &nonce.to_string().repeat(32),
        )
        .unwrap()
    }
    #[test]
    fn legacy_baseline_is_exact_current_only_idempotent_and_restorable() {
        let mut c = fixture();
        let raw = "{ \"rows\":[[\"2\",\"6\"]], \"columns\":[\"Input\",\"Output\"] }";
        // Existing storage may contain noncanonical JSON and a revision above r1.
        c.execute(
            "INSERT INTO local_table_artifacts VALUES(7,0,9,'Legacy',?)",
            [raw],
        )
        .unwrap();
        let formula = "[ { \"cell\": \"B1\", \"expression\": \"A1*3\" } ]";
        c.execute("INSERT INTO local_table_formulas VALUES(7,9,?)", [formula])
            .unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        let first = list(&c, 0).unwrap().remove(0);
        let rows = history(&c, 0, 10, &first).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].revision, 9);
        assert_eq!(rows[0].snapshot.data, raw);
        assert_eq!(rows[0].snapshot.formula_revision, Some(9));
        assert!(preview_restore(&c, 0, 10, &first, 8, &rows[0].digest, &"a".repeat(32)).is_err());
        let current = edit(&mut c, Some(&first), "Static", None);
        let r = review(&c, &current, 9, 'a');
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r).unwrap();
        tx.commit().unwrap();
        let saved = snapshot(&c, 7).unwrap();
        assert_eq!(saved.revision, 11);
        assert_eq!(saved.title, "Legacy");
        assert_eq!(saved.data, raw);
        assert_eq!(saved.formulas.as_deref(), Some(formula));
        assert_eq!(saved.formula_revision, Some(11));
        let rows = history(&c, 0, 10, &saved.table().unwrap()).unwrap();
        assert_eq!(rows[2].snapshot, r.version.snapshot);
    }
    #[test]
    fn invalid_legacy_formula_migration_rolls_back_baselines() {
        let mut c = fixture();
        c.execute(
            "INSERT INTO local_table_artifacts VALUES(1,0,4,'Good',?),(2,0,8,'Bad',?)",
            params![encode(&sample()), encode(&sample())],
        )
        .unwrap();
        c.execute(
            "INSERT INTO local_table_formulas VALUES(2,7,?)",
            [r#"[{"cell":"B1","expression":"A1*3"}]"#],
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        assert!(migrate(&tx).is_err());
        tx.commit().unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_table_versions", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_table_artifacts", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
    }
    #[test]
    fn ordinary_formula_edits_null_definitions_and_digest_identity() {
        let mut c = fixture();
        let first = edit(&mut c, None, "Ordinary", None);
        let formula = r#"[{"cell":"B1","expression":"A1*3"}]"#;
        let second = edit(&mut c, Some(&first), "Formula", Some(formula));
        let third = edit(&mut c, Some(&second), "Removed", None);
        let rows = history(&c, 0, 10, &third).unwrap();
        assert!(rows[2].snapshot.formulas.is_none());
        assert!(rows[2].snapshot.formula_revision.is_none());
        assert_eq!(rows[1].snapshot.formulas.as_deref(), Some(formula));
        assert_eq!(rows[1].snapshot.formula_revision, Some(2));
        assert!(rows[0].snapshot.formulas.is_none());
        let r = review(&c, &third, 1, 'a');
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r).unwrap();
        tx.commit().unwrap();
        let restored = list(&c, 0).unwrap().remove(0);
        assert_eq!(restored.title, first.title);
        assert_eq!(restored.data, first.data);
        assert_eq!(restored.formulas, None);
        assert_eq!(restored.revision, 4);
        let rows = history(&c, 0, 10, &restored).unwrap();
        assert_ne!(rows[0].digest, rows[3].digest); // revision identity is digest-bound
        assert_eq!(rows[3].snapshot, r.version.snapshot);
        let mut absent = rows[3].snapshot.clone();
        absent.formulas = Some("null".into());
        absent.formula_revision = Some(1);
        assert!(absent.raw().is_err()); // present JSON null is not absence
        absent.formulas = Some("[]".into());
        assert!(absent.raw().is_err());
        absent.formulas = None;
        assert!(absent.raw().is_err()); // orphan formula revision
    }
    #[test]
    fn restore_rejects_wrong_scope_stale_archive_replay_expiry_and_tamper() {
        let mut c = fixture();
        let first = edit(&mut c, None, "First", None);
        let current = edit(&mut c, Some(&first), "Second", None);
        assert!(history(&c, 1, 11, &current).is_err());
        assert!(history(&c, 0, 11, &current).is_err());
        assert!(history(&c, 0, 10, &first).is_err());
        let r = review(&c, &current, 1, 'a');
        assert!(preview_restore(&c, 0, 10, &current, 1, &"0".repeat(64), &"b".repeat(32)).is_err());
        assert!(
            preview_restore(&c, 0, 10, &current, 2, &r.current_digest, &"b".repeat(32)).is_err()
        );
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 1, 11, &r).is_err());
        assert!(restore(&tx, 0, 12, &r).is_err());
        let mut expired = r.clone();
        expired.until = std::time::Instant::now();
        assert!(restore(&tx, 0, 10, &expired).is_err());
        let mut bad = r.clone();
        bad.version.snapshot.title = "Tampered".into();
        assert!(restore(&tx, 0, 10, &bad).is_err());
        let mut bad = r.clone();
        bad.current_digest = "0".repeat(64);
        assert!(restore(&tx, 0, 10, &bad).is_err());
        tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(restore(&tx, 0, 10, &r).is_err());
        tx.execute("DELETE FROM archived_conversations", [])
            .unwrap();
        restore(&tx, 0, 10, &r).unwrap();
        assert!(restore(&tx, 0, 10, &r).is_err());
        tx.commit().unwrap();
        let restored = list(&c, 0).unwrap().remove(0);
        assert!(preview_restore(&c, 0, 10, &restored, 1, &r.version.digest, &r.nonce).is_err());
        let stale = review(&c, &restored, 2, 'b');
        let _ = edit(&mut c, Some(&restored), "Later", None);
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &stale).is_err());
        tx.commit().unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_table_restores", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn current_exact_bytes_and_cross_table_selection_are_revalidated() {
        let mut c = fixture();
        let first = edit(&mut c, None, "First", None);
        let current = edit(&mut c, Some(&first), "Second", None);
        let r = review(&c, &current, 1, 'a');
        let other = edit(&mut c, None, "Other", None);
        let mut panel = HistoryPanel::default();
        panel.inspect(&c, 0, 10, &other).unwrap();
        assert!(
            panel
                .review(&c, 0, 10, &current, 1, &r.version.digest, &"b".repeat(32))
                .is_err()
        );
        // A semantically identical current value with different saved bytes is stale.
        let original = snapshot(&c, current.id).unwrap().data;
        c.execute(
            "UPDATE local_table_artifacts SET data=? WHERE id=?",
            params![format!(" {original} "), current.id],
        )
        .unwrap();
        assert_eq!(snapshot(&c, current.id).unwrap().table().unwrap(), current);
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r).is_err());
        tx.commit().unwrap();
        assert!(history(&c, 0, 10, &current).is_err());
    }
    #[test]
    fn recalculated_edit_and_restore_preserve_exact_source_pins_and_receipts() {
        let mut c = fixture();
        let formula = r#"[{"cell":"B1","expression":"A1*3"}]"#;
        let first = edit(&mut c, None, "Formula", Some(formula));
        let baseline = snapshot(&c, first.id).unwrap();
        let digest = history(&c, 0, 10, &first).unwrap()[0].digest.clone();
        // Synthetic pinned downstream source/export/creation receipt stays historical.
        c.execute_batch("CREATE TABLE historical_pin(table_id INTEGER,revision INTEGER,digest TEXT,receipt TEXT,export BLOB)").unwrap();
        c.execute(
            "INSERT INTO historical_pin VALUES(?,?,?,?,?)",
            params![
                first.id,
                first.revision,
                digest,
                "creation only",
                b"old export".as_slice()
            ],
        )
        .unwrap();
        c.execute_batch("CREATE TABLE local_dashboard_refresh(bot_id INTEGER,source_id INTEGER,active INTEGER); INSERT INTO local_dashboard_refresh VALUES(0,1,1),(1,1,1),(0,999,1)").unwrap();
        let mut draft = sample();
        draft.rows[0][0] = "4".into();
        let values = crate::table_formula::Preview::prepare(&draft, formula)
            .unwrap()
            .apply(&draft, formula)
            .unwrap();
        let tx = c.transaction().unwrap();
        assert!(
            save_with_formulas(&tx, 0, 10, Some(&first), "Invalid", &draft, Some(formula)).is_err()
        );
        save_with_formulas(&tx, 0, 10, Some(&first), "Changed", &values, Some(formula)).unwrap();
        tx.commit().unwrap();
        let current = list(&c, 0).unwrap().remove(0);
        assert_eq!(current.data.rows[0][1], "12");
        let r = review(&c, &current, 1, 'a');
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r).unwrap();
        tx.commit().unwrap();
        let policies = c
            .prepare("SELECT active FROM local_dashboard_refresh ORDER BY rowid")
            .unwrap()
            .query_map([], |r| r.get::<_, i64>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(policies, vec![0, 1, 1]);
        let restored = snapshot(&c, first.id).unwrap();
        assert_eq!(restored.data, baseline.data);
        assert_eq!(restored.formulas, baseline.formulas);
        assert_eq!(restored.formula_revision, Some(3));
        let pin: (i64, i64, String, String, Vec<u8>) = c
            .query_row("SELECT * FROM historical_pin", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap();
        assert_eq!(
            pin,
            (
                first.id,
                1,
                digest,
                "creation only".into(),
                b"old export".to_vec()
            )
        );
        let rows = history(&c, 0, 10, &restored.table().unwrap()).unwrap();
        assert_eq!(rows[2].snapshot, baseline);
        assert_eq!(rows[1].table, current);
    }
    #[test]
    fn snapshot_tamper_is_detected_and_history_is_immutable() {
        let mut c = fixture();
        let first = edit(&mut c, None, "First", None);
        assert!(
            c.execute("UPDATE local_table_versions SET digest=?", ["0".repeat(64)])
                .is_err()
        );
        assert!(c.execute("DELETE FROM local_table_versions", []).is_err());
        c.execute_batch("DROP TRIGGER table_versions_immutable")
            .unwrap();
        c.execute("UPDATE local_table_versions SET digest=?", ["0".repeat(64)])
            .unwrap();
        assert!(history(&c, 0, 10, &first).is_err());
        let tx = c.transaction().unwrap();
        assert!(save(&tx, 0, 10, Some(&first), "Fail", &sample()).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0], first);
    }
    #[test]
    fn count_capacity_is_atomic_even_when_caller_commits_error() {
        let mut c = fixture();
        let mut current = edit(&mut c, None, "First", None);
        for _ in 1..HISTORY_LIMIT {
            current = edit(&mut c, Some(&current), "Next", None);
        }
        let rows = history(&c, 0, 10, &current).unwrap();
        let r = review(&c, &current, 1, 'a');
        let tx = c.transaction().unwrap();
        assert!(
            save_with_formulas(
                &tx,
                0,
                10,
                Some(&current),
                "Formula",
                &sample(),
                Some(r#"[{"cell":"B1","expression":"A1*3"}]"#)
            )
            .is_err()
        );
        assert!(restore(&tx, 0, 10, &r).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0], current);
        assert_eq!(history(&c, 0, 10, &current).unwrap(), rows);
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_table_restores", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        c.execute("DELETE FROM local_table_artifacts WHERE id=?", [current.id])
            .unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_table_versions", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn late_restore_receipt_failure_rolls_back_content_history_and_policy_stop() {
        let mut c = fixture();
        let first = edit(&mut c, None, "First", None);
        let current = edit(&mut c, Some(&first), "Next", None);
        c.execute_batch("CREATE TABLE local_dashboard_refresh(bot_id INTEGER,source_id INTEGER,active INTEGER); INSERT INTO local_dashboard_refresh VALUES(0,1,1); CREATE TRIGGER reject_table_restore BEFORE INSERT ON local_table_restores BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap();
        let rows = history(&c, 0, 10, &current).unwrap();
        let r = review(&c, &current, 1, 'a');
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0], current);
        assert_eq!(history(&c, 0, 10, &current).unwrap(), rows);
        assert_eq!(
            c.query_row("SELECT active FROM local_dashboard_refresh", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn workspace_count_and_byte_capacity_roll_back_new_and_existing_saves() {
        for byte_limit in [false, true] {
            let mut c = fixture();
            let current = edit(&mut c, None, "First", None);
            // Capacity fixtures need no source receipt or formula dependencies.
            let filler = if byte_limit {
                "x".repeat(1024 * 1024)
            } else {
                "x".into()
            };
            let n = if byte_limit { 64 } else { HISTORY_COUNT - 1 };
            let tx = c.transaction().unwrap();
            for i in 0..n {
                tx.execute(
                    "INSERT INTO local_table_versions VALUES(?,1,1,?,?)",
                    params![100 + i, filler, "0".repeat(64)],
                )
                .unwrap();
            }
            tx.commit().unwrap();
            let tx = c.transaction().unwrap();
            assert!(save(&tx, 0, 10, None, "New", &sample()).is_err());
            assert!(save(&tx, 0, 10, Some(&current), "Edited", &sample()).is_err());
            tx.commit().unwrap();
            assert_eq!(list(&c, 0).unwrap(), vec![current]);
            assert_eq!(
                c.query_row("SELECT count(*) FROM local_table_versions", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                n + 1
            );
        }
    }
    #[test]
    fn reopen_preserves_history_and_deletion_cleans_without_source_dependencies() {
        let path = std::env::temp_dir().join(format!(
            "tara-table-history-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let c = fixture();
        // VACUUM copies only this synthetic fixture; no runtime workspace is opened.
        c.execute("VACUUM INTO ?", [path.to_str().unwrap()])
            .unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let first = edit(
            &mut c,
            None,
            "First",
            Some(r#"[{"cell":"B1","expression":"A1*3"}]"#),
        );
        let current = edit(&mut c, Some(&first), "Second", None);
        let r = review(&c, &current, 1, 'a');
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r).unwrap();
        tx.commit().unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let current = list(&c, 0).unwrap().remove(0);
        assert_eq!(current.revision, 3);
        assert_eq!(history(&c, 0, 10, &current).unwrap().len(), 3);
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(c.execute("DELETE FROM local_table_restores", []).is_err());
        // Cleanup works with FK enforcement off too; history has no source FKs.
        c.execute("DELETE FROM local_table_artifacts WHERE id=?", [current.id])
            .unwrap();
        for table in [
            "local_table_versions",
            "local_table_restores",
            "local_table_formulas",
        ] {
            assert_eq!(
                c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn panel_confirmation_binds_selection_nonce_and_consumes_review() {
        let mut c = fixture();
        let first = edit(&mut c, None, "First", None);
        let current = edit(&mut c, Some(&first), "Next", None);
        let mut panel = HistoryPanel::default();
        panel.inspect(&c, 0, 10, &current).unwrap();
        let v = panel.selected.as_ref().unwrap().2[1].clone();
        panel
            .review(&c, 0, 10, &current, 1, &v.digest, &"a".repeat(32))
            .unwrap();
        assert!(
            panel
                .take_confirmation(12, &current, &"a".repeat(32))
                .is_err()
        );
        assert!(panel.review.is_none());
        panel
            .review(&c, 0, 10, &current, 1, &v.digest, &"a".repeat(32))
            .unwrap();
        assert!(
            panel
                .take_confirmation(10, &current, &"b".repeat(32))
                .is_err()
        );
        panel
            .review(&c, 0, 10, &current, 1, &v.digest, &"a".repeat(32))
            .unwrap();
        panel.clear();
        assert!(
            panel
                .take_confirmation(10, &current, &"a".repeat(32))
                .is_err()
        );
    }
    #[test]
    fn persisted_formulas_require_consistent_values_and_exact_revision() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let t = parse(r#"{"columns":["Input","Output"],"rows":[["2","6"]]}"#).unwrap();
        let formulas = r#"[{"cell":"B1","expression":"A1*3"}]"#;
        save_with_formulas(&tx, 0, 10, None, "Formula", &t, Some(formulas)).unwrap();
        let old = list(&tx, 0).unwrap().remove(0);
        assert_eq!(old.formulas.as_deref(), Some(formulas));
        let mut draft = t.clone();
        draft.rows[0][0] = "4".into();
        assert!(save(&tx, 0, 10, Some(&old), "Formula", &draft).is_err());
        assert!(save_with_formulas(&tx, 1, 11, Some(&old), "Wrong", &t, Some(formulas)).is_err());
        let p = crate::table_formula::Preview::prepare(&draft, formulas).unwrap();
        let result = p.apply(&draft, formulas).unwrap();
        assert_eq!(result.rows[0][1], "12");
        save(&tx, 0, 10, Some(&old), "Recalculated", &result).unwrap();
        assert!(save_with_formulas(&tx, 0, 10, Some(&old), "Stale", &t, None).is_err());
        let current = list(&tx, 0).unwrap().remove(0);
        assert_eq!(current.formulas.as_deref(), Some(formulas));
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0], current);
        let tx = c.transaction().unwrap();
        save_with_formulas(&tx, 0, 10, Some(&current), "Static", &result, None).unwrap();
        assert!(list(&tx, 0).unwrap()[0].formulas.is_none());
    }
    #[test]
    fn table_json_is_strict_and_roundtrips() {
        let t = parse(r#"{"columns":["Task","Status"],"rows":[["Draft","Open"]]}"#).unwrap();
        assert_eq!(parse(&encode(&t)).unwrap(), t);
        assert!(parse(r#"{"columns":["x"],"rows":[[2]]}"#).is_err());
        assert!(parse(r#"{"columns":["x"],"rows":[],"extra":1}"#).is_err());
    }

    #[test]
    fn save_is_owner_and_snapshot_scoped() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let t = parse(r#"{"columns":["Task"],"rows":[["Draft"]]}"#).unwrap();
        assert!(save(&tx, 0, 11, None, "Private", &t).is_err());
        save(&tx, 0, 10, None, "Private", &t).unwrap();
        let old = list(&tx, 0).unwrap().remove(0);
        assert!(list(&tx, 1).unwrap().is_empty());
        assert!(save(&tx, 1, 11, Some(&old), "Wrong", &t).is_err());
        save(&tx, 0, 10, Some(&old), "Updated", &t).unwrap();
        assert!(save(&tx, 0, 10, Some(&old), "Stale", &t).is_err());
        tx.commit().unwrap();
        let latest = list(&c, 0).unwrap().remove(0);
        assert_eq!(
            (latest.id, latest.revision, latest.title),
            (old.id, 2, "Updated".into())
        );
    }
}
