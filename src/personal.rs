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
    /// Archived is a restriction, distinct from goal completion.
    pub archived: bool,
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
    INSERT OR IGNORE INTO personal_context_migrations VALUES(1);")?;
    migrate_history(tx)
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
        archived: r.get(6)?,
        shared: Vec::new(),
    })
}
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Record>> {
    let mut q = conn.prepare(
        "SELECT id,kind,category,body,done,revision,archived FROM personal_context ORDER BY id",
    )?;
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
            "SELECT id,kind,category,body,done,revision,archived FROM personal_context WHERE id=?",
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
    atomic(tx, || {
        validate(kind, category, body)?;
        capacity(tx, None)?;
        tx.execute(
            "INSERT INTO personal_context(kind,category,body) VALUES(?,?,?)",
            params![kind.key(), category.trim(), body.trim()],
        )?;
        capture(tx, tx.last_insert_rowid(), false, None)?;
        Ok(())
    })
}
pub enum Change<'a> {
    Edit(&'a str),
    Toggle,
    /// Archive is terminal for restoration; removal remains available.
    Archive,
    Remove,
    Share(i64, bool),
}
pub fn change(tx: &Transaction<'_>, snapshot: &Record, change: Change<'_>) -> rusqlite::Result<()> {
    atomic(tx, || change_inner(tx, snapshot, change))
}
fn change_inner(
    tx: &Transaction<'_>,
    snapshot: &Record,
    change: Change<'_>,
) -> rusqlite::Result<()> {
    let current = get(tx, snapshot.id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    if &current != snapshot {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let version_change = matches!(change, Change::Edit(_) | Change::Toggle | Change::Archive);
    if current.archived && !matches!(change, Change::Remove | Change::Share(_, false)) {
        return Err(invalid());
    }
    if version_change {
        capacity(tx, Some(current.id))?;
        // Never reconstruct missing historical versions on a normal write.
        if history_versions(tx, current.id)?.last().map(|v| &v.record) != Some(&unshared(&current))
        {
            return Err(invalid());
        }
    }
    match change {
        Change::Share(bot, allowed) => {
            if allowed && current.done {
                return Err(invalid());
            }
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
        Change::Archive => {
            context_access::invalidate(tx, current.kind, current.id)?;
            tx.execute("UPDATE personal_context SET archived=1,done=1,revision=revision+1,updated_at=CURRENT_TIMESTAMP WHERE id=?", [current.id])?;
        }
        Change::Remove => {
            context_access::invalidate(tx, current.kind, current.id)?;
            tx.execute("DELETE FROM personal_context WHERE id=?", [current.id])?;
        }
    }
    if version_change {
        capture(tx, current.id, false, None)?;
    }
    tx.execute(
        "DELETE FROM personal_restore_reviews WHERE record_id=?",
        [current.id],
    )?;
    crate::plans::invalidate_goal(tx, current.id)?;
    Ok(())
}
/// Conservative bounds: no silent eviction. At capacity, version-producing writes
/// fail before invalidation (including completion/archive; the UI must report
/// this explicitly, never claim a blocked status write succeeded). Remove and
/// grant revocation are always available. Removal logically purges ALL retained
/// bodies/reviews (also for direct data-rights DELETEs). This is not disk
/// erasure or recall of transcripts/provider data. No historical grants are stored.
pub const HISTORY_PER_RECORD: i64 = 64;
pub const HISTORY_TOTAL: i64 = 4096;

/// Lead integration: readiness must require `personal_context.archived`,
/// `personal_history_schema` version 1, `personal_context_versions`,
/// `personal_restore_reviews` and triggers `personal_versions_immutable`,
/// `personal_versions_delete_guard`, `personal_delete_history`; call `migrate`
/// in the existing component transaction. Keep personal_context_migrations=1;
/// the history component has its own marker. Oversized/invalid legacy data must
/// block migration for explicit user resolution, never silently discard it.
/// State hooks: `personal_history: Vec<HistoryVersion>`,
/// `personal_history_selected: Option<HistoryVersion>`, and
/// `personal_restore_review: Option<(RestoreReview, std::time::Instant)>` (300s).
/// Add review/select/confirm/cancel handlers, consuming the review on confirm.
/// Clear on navigation, owner/chat change, edits, deletion, archive, cancel and
/// refresh. Check both the State Instant deadline and service expiry.
/// Only explicit local Goals actions may call history/preview_restore. Render a
/// native history card with exact current + selected category/body/status/revision,
/// baseline marker, digest and restore lineage. Wrap full text, never truncate the
/// approval. Confirm passes the displayed nonce and current owner/chat, after the
/// normal checkpoint/backend_snapshot_ready guard, through intelligence_write.
/// Refresh personal/runs/plans afterwards; never add history to provider context.
/// Archived records must be labeled Archived and must not offer Toggle/Restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryVersion {
    pub record: Record,
    pub digest: String,
    /// Only the current legacy row was observed, not any earlier revisions.
    pub baseline: bool,
    pub restored_from: Option<i64>,
}
impl Record {
    pub fn status(&self) -> &'static str {
        if self.archived {
            "archived"
        } else if self.done {
            "completed"
        } else {
            "active"
        }
    }
}
fn unshared(r: &Record) -> Record {
    let mut r = r.clone();
    r.shared.clear();
    r
}
fn sha(value: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, value.as_bytes())
        .as_ref()
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn version_digest(r: &Record, baseline: bool, restored: Option<i64>) -> String {
    sha(&json!([
        "personal-v1",
        r.id,
        r.kind.key(),
        r.category,
        r.body,
        r.done,
        r.archived,
        r.revision,
        baseline,
        restored
    ])
    .to_string())
}
fn atomic<T>(tx: &Transaction<'_>, f: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    tx.execute_batch("SAVEPOINT personal_write")?;
    match f() {
        Ok(v) => {
            tx.execute_batch("RELEASE personal_write")?;
            Ok(v)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO personal_write; RELEASE personal_write")?;
            Err(e)
        }
    }
}
fn migrate_history(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let ready: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('personal_context') WHERE name='archived')",
        [],
        |r| r.get(0),
    )?;
    if !ready {
        tx.execute_batch("ALTER TABLE personal_context ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1));")?;
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS personal_history_schema(version INTEGER PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS personal_context_versions(
      id INTEGER NOT NULL,kind TEXT NOT NULL,category TEXT NOT NULL,body TEXT NOT NULL,
      done INTEGER NOT NULL CHECK(done IN (0,1)),revision INTEGER NOT NULL CHECK(revision>0),
      archived INTEGER NOT NULL CHECK(archived IN (0,1)),digest TEXT NOT NULL,
      baseline INTEGER NOT NULL CHECK(baseline IN (0,1)),restored_from INTEGER,
      PRIMARY KEY(id,revision));
    CREATE TABLE IF NOT EXISTS personal_restore_reviews(
      nonce TEXT PRIMARY KEY,record_id INTEGER NOT NULL UNIQUE,binding TEXT NOT NULL,
      issued INTEGER NOT NULL,expires INTEGER NOT NULL);
    CREATE TRIGGER IF NOT EXISTS personal_versions_immutable BEFORE UPDATE ON personal_context_versions
      BEGIN SELECT RAISE(ABORT,'immutable personal history'); END;
    CREATE TRIGGER IF NOT EXISTS personal_delete_history AFTER DELETE ON personal_context BEGIN
      DELETE FROM personal_context_versions WHERE id=OLD.id;
      DELETE FROM personal_restore_reviews WHERE record_id=OLD.id;
    END;
    CREATE TRIGGER IF NOT EXISTS personal_versions_delete_guard BEFORE DELETE ON personal_context_versions
      WHEN EXISTS(SELECT 1 FROM personal_context WHERE id=OLD.id)
      BEGIN SELECT RAISE(ABORT,'remove personal record to purge history'); END;")?;
    let migrated: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM personal_history_schema WHERE version=1)",
        [],
        |r| r.get(0),
    )?;
    if !migrated {
        // Fail closed for oversized legacy datasets; never trim or fabricate.
        let count: i64 = tx.query_row("SELECT count(*) FROM personal_context", [], |r| r.get(0))?;
        if count > HISTORY_TOTAL {
            return Err(invalid());
        }
        for r in list(tx)? {
            capture(tx, r.id, true, None)?;
        }
        tx.execute("INSERT INTO personal_history_schema VALUES(1)", [])?;
    }
    Ok(())
}
fn capacity(c: &Connection, id: Option<i64>) -> rusqlite::Result<()> {
    let (all, local): (i64, i64) = c.query_row(
        "SELECT count(*),COALESCE(sum(id=?),0) FROM personal_context_versions",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if all >= HISTORY_TOTAL || local >= HISTORY_PER_RECORD {
        return Err(invalid());
    }
    Ok(())
}
fn capture(
    tx: &Transaction<'_>,
    id: i64,
    baseline: bool,
    restored: Option<i64>,
) -> rusqlite::Result<()> {
    let r = get(tx, id)?.ok_or_else(invalid)?;
    validate(r.kind, &r.category, &r.body)?;
    if r.id <= 0 || r.revision <= 0 || (r.archived && !r.done) {
        return Err(invalid());
    }
    capacity(tx, Some(id))?;
    tx.execute("INSERT INTO personal_context_versions(id,kind,category,body,done,revision,archived,digest,baseline,restored_from) VALUES(?,?,?,?,?,?,?,?,?,?)",
        params![r.id,r.kind.key(),r.category,r.body,r.done,r.revision,r.archived,version_digest(&r,baseline,restored),baseline,restored])?;
    Ok(())
}
fn history_versions(c: &Connection, id: i64) -> rusqlite::Result<Vec<HistoryVersion>> {
    let mut q = c.prepare("SELECT id,kind,category,body,done,revision,archived,digest,baseline,restored_from FROM personal_context_versions WHERE id=? ORDER BY revision LIMIT 65")?;
    let versions = q
        .query_map([id], |r| {
            Ok(HistoryVersion {
                record: row(r)?,
                digest: r.get(7)?,
                baseline: r.get(8)?,
                restored_from: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if versions.is_empty() || versions.len() > HISTORY_PER_RECORD as usize {
        return Err(invalid());
    }
    for v in &versions {
        validate(v.record.kind, &v.record.category, &v.record.body)?;
        if v.record.id <= 0
            || v.record.revision <= 0
            || v.digest != version_digest(&v.record, v.baseline, v.restored_from)
            || (v.record.archived && !v.record.done)
        {
            return Err(invalid());
        }
    }
    if versions.windows(2).any(|v| {
        v[0].record.revision.checked_add(1) != Some(v[1].record.revision)
            || v[0].record.kind != v[1].record.kind
            || v[1].baseline
    }) {
        return Err(invalid());
    }
    Ok(versions)
}
fn local_scope(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<()> {
    let ok: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM chats c JOIN bots b ON b.id=c.bot_id WHERE c.id=? AND c.bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations a WHERE a.chat_id=c.id))", params![chat,owner], |r|r.get(0))?;
    if !ok {
        return Err(invalid());
    }
    Ok(())
}
/// Trusted user-local review only. Agent grants never authorize historical access.
pub fn history(
    c: &Connection,
    owner: i64,
    chat: i64,
    current: &Record,
) -> rusqlite::Result<Vec<HistoryVersion>> {
    local_scope(c, owner, chat)?;
    if get(c, current.id)?.as_ref() != Some(current) {
        return Err(invalid());
    }
    let versions = history_versions(c, current.id)?;
    if versions.last().map(|v| &v.record) != Some(&unshared(current)) {
        return Err(invalid());
    }
    Ok(versions)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreReview {
    pub owner: i64,
    pub chat: i64,
    pub current: Record,
    pub selected: HistoryVersion,
    pub nonce: String,
    pub issued: u64,
    pub expires: u64,
    grants: String,
}
/// Exact native review contents; lead appends Confirm/Cancel controls bound to
/// this review's nonce, not whichever selection happens to be current later.
pub fn restore_review_card(r: &RestoreReview, k: &rune_kit::Kit) -> rune::El {
    let line = |s: String| {
        rune::text(s)
            .font(k.ty.ui)
            .color(k.c.text_base)
            .w_full()
            .wrap_anywhere()
    };
    let mut card = rune::col()
        .w_full()
        .gap(8.0)
        .key("personal-history-review")
        .child(line(format!(
            "Private personal history · owner {} · chat {}",
            r.owner, r.chat
        )));
    for (label, record) in [
        ("Current", &r.current),
        ("Selected historical snapshot", &r.selected.record),
    ] {
        card = card
            .child(line(format!(
                "{label}: {} #{} · revision {} · {}",
                record.kind.key(),
                record.id,
                record.revision,
                record.status()
            )))
            .child(line(format!("Category: {}", record.category)))
            .child(line(record.body.clone()));
    }
    card.child(line(format!("Selected digest: {} · legacy current-only baseline: {} · restored from: {:?}",r.selected.digest,r.selected.baseline,r.selected.restored_from)))
        .child(line(format!("Confirm nonce: {} · expires UTC epoch {}",r.nonce,r.expires)))
        .child(line("Restore creates a new private version with the selected content and completion state. Previous grants stay revoked; blocked work stays blocked.".into()))
}
fn grant_binding(c: &Connection, r: &Record) -> rusqlite::Result<String> {
    let mut q = c.prepare(
        "SELECT grant_id FROM context_read_grants WHERE kind=? AND resource_id=? ORDER BY grant_id",
    )?;
    let ids = q
        .query_map(params![r.kind.key(), r.id], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!(ids).to_string())
}
fn review_binding(r: &RestoreReview) -> String {
    sha(&json!([
        r.owner,
        r.chat,
        version_digest(&r.current, false, None),
        r.current.shared,
        r.selected.digest,
        r.nonce,
        r.issued,
        r.expires,
        r.grants
    ])
    .to_string())
}
pub fn preview_restore(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    current: &Record,
    selected: &HistoryVersion,
) -> rusqlite::Result<RestoreReview> {
    preview_restore_at(tx, owner, chat, current, selected, crate::runs::unix_now())
}
fn preview_restore_at(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    current: &Record,
    selected: &HistoryVersion,
    now: u64,
) -> rusqlite::Result<RestoreReview> {
    atomic(tx, || {
        let versions = history(tx, owner, chat, current)?;
        if current.archived
            || selected.record.archived
            || selected.record.revision >= current.revision
            || !versions.contains(selected)
            || now == 0
        {
            return Err(invalid());
        }
        capacity(tx, Some(current.id))?;
        let r = RestoreReview {
            owner,
            chat,
            current: current.clone(),
            selected: selected.clone(),
            nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
            issued: now,
            expires: now.checked_add(300).ok_or_else(invalid)?,
            grants: grant_binding(tx, current)?,
        };
        tx.execute(
            "DELETE FROM personal_restore_reviews WHERE record_id=? OR expires<=?",
            params![current.id, now],
        )?;
        // One outstanding review per record, globally bounded, with no body copies.
        let count: i64 =
            tx.query_row("SELECT count(*) FROM personal_restore_reviews", [], |r| {
                r.get(0)
            })?;
        if count >= HISTORY_TOTAL {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO personal_restore_reviews VALUES(?,?,?,?,?)",
            params![r.nonce, current.id, review_binding(&r), r.issued, r.expires],
        )?;
        Ok(r)
    })
}
pub fn confirm_restore(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &RestoreReview,
    nonce: &str,
) -> rusqlite::Result<()> {
    confirm_restore_at(tx, owner, chat, review, nonce, crate::runs::unix_now())
}
fn confirm_restore_at(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &RestoreReview,
    nonce: &str,
    now: u64,
) -> rusqlite::Result<()> {
    atomic(tx, || {
        if owner != r.owner
            || chat != r.chat
            || nonce != r.nonce
            || now < r.issued
            || now >= r.expires
            || r.issued.checked_add(300) != Some(r.expires)
        {
            return Err(invalid());
        }
        let binding: Option<String> = tx.query_row("SELECT binding FROM personal_restore_reviews WHERE nonce=? AND record_id=? AND issued=? AND expires=?",params![nonce,r.current.id,r.issued,r.expires],|row|row.get(0)).optional()?;
        let versions = history(tx, owner, chat, &r.current)?;
        if binding.as_deref() != Some(review_binding(r).as_str())
            || r.current.archived
            || r.selected.record.archived
            || r.selected.record.revision >= r.current.revision
            || !versions.contains(&r.selected)
            || grant_binding(tx, &r.current)? != r.grants
        {
            return Err(invalid());
        }
        capacity(tx, Some(r.current.id))?;
        let next = r.current.revision.checked_add(1).ok_or_else(invalid)?;
        context_access::invalidate(tx, r.current.kind, r.current.id)?;
        crate::plans::invalidate_goal(tx, r.current.id)?;
        let s = &r.selected.record;
        tx.execute("UPDATE personal_context SET category=?,body=?,done=?,archived=0,revision=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",params![s.category,s.body,s.done,next,r.current.id])?;
        capture(tx, r.current.id, false, Some(s.revision))?;
        tx.execute(
            "DELETE FROM personal_restore_reviews WHERE record_id=?",
            [r.current.id],
        )?;
        Ok(())
    })
}
/// Cancel without retaining a new body copy. Scope must still match the review.
pub fn cancel_restore(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &RestoreReview,
) -> rusqlite::Result<()> {
    local_scope(tx, owner, chat)?;
    if owner != r.owner || chat != r.chat {
        return Err(invalid());
    }
    tx.execute(
        "DELETE FROM personal_restore_reviews WHERE nonce=? AND binding=?",
        params![r.nonce, review_binding(r)],
    )?;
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
    if get(c,r.id)?.as_ref()!=Some(r)||r.kind==Kind::Memory||(allow&&(r.done||r.archived))||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?||!c.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)",[recipient],|r|r.get::<_,bool>(0))?{return Err(invalid());}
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
    let mut query=conn.prepare("SELECT p.id,p.kind,p.category,p.body,p.done,p.revision,p.archived FROM personal_context p JOIN context_read_grants g ON g.kind=p.kind AND g.resource_id=p.id AND g.revision=p.revision JOIN bots b ON b.id=g.bot_id WHERE g.bot_id=? AND p.done=0 AND p.archived=0 ORDER BY p.id DESC LIMIT 64")?;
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
    fn fixture() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE workspace_items(id INTEGER,section TEXT,body TEXT,done INTEGER);
            CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO chats VALUES(10,0),(11,1);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        crate::plans::migrate(&tx).unwrap();
        tx.commit().unwrap();
        c
    }
    fn pair(tx: &Transaction<'_>, kind: Kind) -> (Record, HistoryVersion) {
        create(tx, kind, "Exact category", "original 🦀\nlast character: Z").unwrap();
        let first = list(tx).unwrap().pop().unwrap();
        let old = history(tx, 0, 10, &first).unwrap().remove(0);
        change(tx, &first, Change::Edit("changed")).unwrap();
        (get(tx, first.id).unwrap().unwrap(), old)
    }
    #[test]
    fn migration_observes_only_current_legacy_revision_and_persists_after_commit() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE workspace_items(id INTEGER,section TEXT,body TEXT,done INTEGER);
          CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0);
          CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO chats VALUES(10,0);
          CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
          CREATE TABLE personal_context(id INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT,category TEXT,body TEXT,done INTEGER,revision INTEGER,created_at TEXT DEFAULT CURRENT_TIMESTAMP,updated_at TEXT DEFAULT CURRENT_TIMESTAMP);
          INSERT INTO personal_context(kind,category,body,done,revision) VALUES('goal','Legacy','exact old text',1,9);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        crate::plans::migrate(&tx).unwrap();
        let r = list(&tx).unwrap().remove(0);
        let v = history(&tx, 0, 10, &r).unwrap();
        assert_eq!(v.len(), 1);
        assert!(v[0].baseline);
        assert_eq!(v[0].record.revision, 9);
        assert_eq!(v[0].record.status(), "completed");
        migrate(&tx).unwrap();
        assert_eq!(history(&tx, 0, 10, &r).unwrap(), v);
        change(&tx, &r, Change::Toggle).unwrap();
        tx.commit().unwrap();
        let r = get(&c, r.id).unwrap().unwrap();
        let versions = history(&c, 0, 10, &r).unwrap();
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0], v[0]);
        assert!(!versions[1].baseline);
    }
    #[test]
    fn exact_restore_is_new_private_revision_and_invalidates_context_and_plans() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let (current, old) = pair(&tx, Kind::Goal);
        change(&tx, &current, Change::Share(0, true)).unwrap();
        let current = get(&tx, current.id).unwrap().unwrap();
        assert!(context(&tx, 0).unwrap().contains("changed"));
        // A plan without runs still exercises the persistent blocking fence.
        tx.execute("INSERT INTO task_plans(goal_id,goal_revision,grant_id,goal_text,bot_id,chat_id,status) VALUES(?,?,?,?,0,10,'active')",params![current.id,current.revision,context_access::grant_id(&tx,&current.resource(),0).unwrap(),current.body]).unwrap();
        let review = preview_restore_at(&tx, 0, 10, &current, &old, 1000).unwrap();
        assert_eq!(get(&tx, current.id).unwrap().unwrap(), current);
        confirm_restore_at(&tx, 0, 10, &review, &review.nonce, 1299).unwrap();
        let restored = get(&tx, current.id).unwrap().unwrap();
        assert_eq!(restored.body, old.record.body);
        assert_eq!(restored.category, old.record.category);
        assert_eq!(restored.done, old.record.done);
        assert_eq!(restored.revision, current.revision + 1);
        assert!(restored.shared.is_empty());
        assert!(context(&tx, 0).unwrap().is_empty());
        assert_eq!(crate::plans::list(&tx).unwrap()[0].status, "blocked");
        let versions = history(&tx, 0, 10, &restored).unwrap();
        assert_eq!(versions[0], old);
        assert_eq!(
            versions.last().unwrap().restored_from,
            Some(old.record.revision)
        );
        assert!(confirm_restore_at(&tx, 0, 10, &review, &review.nonce, 1299).is_err());
    }
    #[test]
    fn restore_rejects_scope_expiry_replay_nonce_and_all_snapshot_tampering() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let (current, old) = pair(&tx, Kind::Preference);
        let r = preview_restore_at(&tx, 0, 10, &current, &old, 1000).unwrap();
        for (owner, chat, nonce, now) in [
            (1, 10, r.nonce.as_str(), 1001),
            (0, 11, r.nonce.as_str(), 1001),
            (0, 10, "bad", 1001),
            (0, 10, r.nonce.as_str(), 999),
            (0, 10, r.nonce.as_str(), 1300),
        ] {
            assert!(confirm_restore_at(&tx, owner, chat, &r, nonce, now).is_err());
        }
        let mut altered = r.clone();
        altered.selected.record.body.push('!');
        assert!(confirm_restore_at(&tx, 0, 10, &altered, &r.nonce, 1001).is_err());
        let mut altered = r.clone();
        altered.selected.record.category.push('!');
        assert!(confirm_restore_at(&tx, 0, 10, &altered, &r.nonce, 1001).is_err());
        let mut altered = r.clone();
        altered.current.done = true;
        assert!(confirm_restore_at(&tx, 0, 10, &altered, &r.nonce, 1001).is_err());
        let mut altered = r.clone();
        altered.expires += 1;
        assert!(confirm_restore_at(&tx, 0, 10, &altered, &r.nonce, 1001).is_err());
        let replacement = preview_restore_at(&tx, 0, 10, &current, &old, 1001).unwrap();
        assert!(confirm_restore_at(&tx, 0, 10, &r, &r.nonce, 1002).is_err());
        tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(confirm_restore_at(&tx, 0, 10, &replacement, &replacement.nonce, 1002).is_err());
        tx.execute("DELETE FROM archived_conversations", [])
            .unwrap();
        cancel_restore(&tx, 0, 10, &replacement).unwrap();
        assert!(confirm_restore_at(&tx, 0, 10, &replacement, &replacement.nonce, 1002).is_err());
        assert_eq!(get(&tx, current.id).unwrap().unwrap(), current);
    }
    #[test]
    fn changed_current_grants_deleted_and_archived_records_cannot_restore() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let (current, old) = pair(&tx, Kind::Goal);
        let r = preview_restore_at(&tx, 0, 10, &current, &old, 1000).unwrap();
        change(&tx, &current, Change::Edit("new current")).unwrap();
        assert!(confirm_restore_at(&tx, 0, 10, &r, &r.nonce, 1001).is_err());
        let current = get(&tx, current.id).unwrap().unwrap();
        let r = preview_restore_at(&tx, 0, 10, &current, &old, 1000).unwrap();
        // Bypass personal review cleanup to prove the grant identity fence itself.
        context_access::set_grant(&tx, &current.resource(), 0, true).unwrap();
        assert!(confirm_restore_at(&tx, 0, 10, &r, &r.nonce, 1001).is_err());
        let current = get(&tx, current.id).unwrap().unwrap();
        change(&tx, &current, Change::Archive).unwrap();
        let archived = get(&tx, current.id).unwrap().unwrap();
        assert_eq!(archived.status(), "archived");
        assert!(archived.done);
        assert!(change(&tx, &archived, Change::Toggle).is_err());
        assert!(preview_restore_at(&tx, 0, 10, &archived, &old, 1000).is_err());
        change(&tx, &archived, Change::Remove).unwrap();
        assert!(history(&tx, 0, 10, &archived).is_err());
        assert!(confirm_restore_at(&tx, 0, 10, &r, &r.nonce, 1001).is_err());
        assert_eq!(
            tx.query_row("SELECT count(*) FROM personal_context_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
    }
    #[test]
    fn completed_goal_restore_and_explicit_reopen_do_not_revive_grants() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let (current, old) = pair(&tx, Kind::Goal);
        change(&tx, &current, Change::Toggle).unwrap();
        let completed = get(&tx, current.id).unwrap().unwrap();
        assert_eq!(completed.status(), "completed");
        let complete_snapshot = history(&tx, 0, 10, &completed).unwrap().pop().unwrap();
        change(&tx, &completed, Change::Toggle).unwrap();
        let reopened = get(&tx, current.id).unwrap().unwrap();
        assert_eq!(reopened.status(), "active");
        assert!(reopened.shared.is_empty());
        let r = preview_restore_at(&tx, 0, 10, &reopened, &complete_snapshot, 1000).unwrap();
        confirm_restore_at(&tx, 0, 10, &r, &r.nonce, 1001).unwrap();
        let completed = get(&tx, current.id).unwrap().unwrap();
        assert!(completed.done);
        let r = preview_restore_at(&tx, 0, 10, &completed, &old, 1000).unwrap();
        confirm_restore_at(&tx, 0, 10, &r, &r.nonce, 1001).unwrap();
        assert!(!get(&tx, current.id).unwrap().unwrap().done);
    }
    #[test]
    fn history_capacity_is_atomic_and_deletion_always_cleans_up() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        create(&tx, Kind::Preference, "Capacity", "0").unwrap();
        let id = tx.last_insert_rowid();
        for n in 1..HISTORY_PER_RECORD {
            let r = get(&tx, id).unwrap().unwrap();
            change(&tx, &r, Change::Edit(&n.to_string())).unwrap();
        }
        let r = get(&tx, id).unwrap().unwrap();
        change(&tx, &r, Change::Share(0, true)).unwrap();
        let r = get(&tx, id).unwrap().unwrap();
        let old = history(&tx, 0, 10, &r).unwrap().remove(0);
        assert!(change(&tx, &r, Change::Edit("over limit")).is_err());
        assert!(preview_restore_at(&tx, 0, 10, &r, &old, 1000).is_err());
        assert_eq!(get(&tx, id).unwrap().unwrap(), r);
        assert!(!context(&tx, 0).unwrap().is_empty());
        assert!(
            tx.execute(
                "UPDATE personal_context_versions SET body='tampered' WHERE id=?",
                [id]
            )
            .is_err()
        );
        // Direct data-rights removal also removes bodies and reviews.
        tx.execute("DELETE FROM personal_context WHERE id=?", [id])
            .unwrap();
        assert_eq!(
            tx.query_row("SELECT count(*) FROM personal_context_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
        create(&tx, Kind::Preference, "Capacity", "available again").unwrap();
    }
    #[test]
    fn global_capacity_rejects_creation_without_leaking_rows() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        for _ in 0..HISTORY_TOTAL {
            create(&tx, Kind::Preference, "Bound", "exact").unwrap();
        }
        assert!(create(&tx, Kind::Goal, "Bound", "overflow").is_err());
        assert_eq!(
            tx.query_row("SELECT count(*) FROM personal_context", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            HISTORY_TOTAL
        );
        let r = get(&tx, 1).unwrap().unwrap();
        assert!(change(&tx, &r, Change::Archive).is_err());
        change(&tx, &r, Change::Remove).unwrap();
        create(&tx, Kind::Goal, "Bound", "room after removal").unwrap();
    }
    #[test]
    fn failed_snapshot_insert_rolls_back_content_and_grant_invalidation() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let (current, _) = pair(&tx, Kind::Goal);
        change(&tx, &current, Change::Share(0, true)).unwrap();
        let current = get(&tx, current.id).unwrap().unwrap();
        let context_before = context(&tx, 0).unwrap();
        tx.execute_batch("CREATE TRIGGER fail_personal_capture BEFORE INSERT ON personal_context_versions BEGIN SELECT RAISE(ABORT,'fixture capture failure'); END;").unwrap();
        assert!(change(&tx, &current, Change::Edit("must roll back")).is_err());
        assert_eq!(get(&tx, current.id).unwrap().unwrap(), current);
        assert_eq!(context(&tx, 0).unwrap(), context_before);
        tx.execute_batch("DROP TRIGGER fail_personal_capture")
            .unwrap();
        assert_eq!(history(&tx, 0, 10, &current).unwrap().len(), 2);
        assert!(
            tx.execute(
                "DELETE FROM personal_context_versions WHERE id=?",
                [current.id]
            )
            .is_err()
        );
    }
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
