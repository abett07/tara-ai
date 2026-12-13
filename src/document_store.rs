//! Local editable text artifacts. No markup execution or external document service.
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Report,
    SlideOutline,
}
impl Kind {
    pub const ALL: [Self; 3] = [Self::Document, Self::Report, Self::SlideOutline];
    pub fn label(self) -> &'static str {
        match self {
            Self::Document => "Document",
            Self::Report => "Report",
            Self::SlideOutline => "Presentation outline",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Report => "report",
            Self::SlideOutline => "outline",
        }
    }
    pub fn starter(self) -> &'static str {
        match self {
            Self::Document => "",
            Self::Report => "Summary\n\nFindings\n\nSources\n\nNext steps\n",
            Self::SlideOutline => {
                "Slide 1: Title\n\nSlide 2: Objective\n\nSlide 3: Key points\n\nSlide 4: Next steps\n"
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub kind: Kind,
    pub title: String,
    pub body: String,
}
/// Exact text history limits. No pruning: a full history rejects saves/restores.
pub const HISTORY_LIMIT: usize = 32;
pub const HISTORY_RECORD_BYTES: i64 = 2 * 1024 * 1024;
pub const HISTORY_GLOBAL_COUNT: i64 = 8192;
pub const HISTORY_GLOBAL_BYTES: i64 = 64 * 1024 * 1024;

/// Lead: Store::migrate_with_timeout must include this readiness predicate before
/// its v11 early return, then call migrate in the existing upgrade transaction.
/// No owner foreign keys: snapshot writers replace bots/chats. Owner deletion
/// must explicitly DELETE local_documents WHERE bot_id=? in its transaction.
pub fn history_ready(c: &Connection) -> rusqlite::Result<bool> {
    let present: bool = c.query_row("SELECT count(*)=10 FROM sqlite_master WHERE
        (type='table' AND name IN ('local_document_versions','local_document_heads','local_document_restores')) OR
        (type='trigger' AND name IN ('document_versions_immutable','document_versions_no_delete','document_heads_immutable','document_heads_no_delete','document_restores_immutable','document_restores_no_delete','document_history_delete'))", [], |r| r.get(0))?;
    if !present {
        return Ok(false);
    }
    for sql in [
        "SELECT id,bot_id,revision,kind,title,body FROM local_documents LIMIT 0",
        "SELECT document_id,bot_id,baseline FROM local_document_heads LIMIT 0",
        "SELECT document_id,bot_id,revision,kind,title,body,digest FROM local_document_versions LIMIT 0",
        "SELECT document_id,bot_id,chat_id,revision,source_revision,source_digest,nonce FROM local_document_restores LIMIT 0",
    ] {
        if c.prepare(sql).is_err() {
            return Ok(false);
        }
    }
    Ok(true)
}
fn atomic<T>(tx: &Transaction<'_>, f: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    tx.execute_batch("SAVEPOINT document_mutation")?;
    match f() {
        Ok(value) => {
            tx.execute_batch("RELEASE document_mutation")?;
            Ok(value)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO document_mutation; RELEASE document_mutation")?;
            Err(e)
        }
    }
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    atomic(tx, || {
        tx.execute_batch("CREATE TABLE IF NOT EXISTS local_documents(
            id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),
            kind TEXT NOT NULL CHECK(kind IN('document','report','outline')),
            title TEXT NOT NULL CHECK(length(title)<=160),body TEXT NOT NULL CHECK(length(body)<=65536));
            CREATE TABLE IF NOT EXISTS local_document_heads(document_id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,baseline INTEGER NOT NULL CHECK(baseline>0));
            CREATE TABLE IF NOT EXISTS local_document_versions(document_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),kind TEXT NOT NULL CHECK(kind IN('document','report','outline')),title TEXT NOT NULL CHECK(length(CAST(title AS BLOB))<=160),body TEXT NOT NULL CHECK(length(CAST(body AS BLOB))<=65536),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(document_id,revision)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS local_document_restores(document_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,revision INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_digest TEXT NOT NULL,nonce TEXT NOT NULL UNIQUE CHECK(length(nonce)=32),PRIMARY KEY(document_id,revision));
            CREATE TRIGGER IF NOT EXISTS document_versions_immutable BEFORE UPDATE ON local_document_versions BEGIN SELECT RAISE(ABORT,'immutable document revision'); END;
            CREATE TRIGGER IF NOT EXISTS document_versions_no_delete BEFORE DELETE ON local_document_versions WHEN EXISTS(SELECT 1 FROM local_documents WHERE id=OLD.document_id) BEGIN SELECT RAISE(ABORT,'immutable document revision'); END;
            CREATE TRIGGER IF NOT EXISTS document_heads_immutable BEFORE UPDATE ON local_document_heads BEGIN SELECT RAISE(ABORT,'immutable document baseline'); END;
            CREATE TRIGGER IF NOT EXISTS document_heads_no_delete BEFORE DELETE ON local_document_heads WHEN EXISTS(SELECT 1 FROM local_documents WHERE id=OLD.document_id) BEGIN SELECT RAISE(ABORT,'immutable document baseline'); END;
            CREATE TRIGGER IF NOT EXISTS document_restores_immutable BEFORE UPDATE ON local_document_restores BEGIN SELECT RAISE(ABORT,'immutable document restore'); END;
            CREATE TRIGGER IF NOT EXISTS document_restores_no_delete BEFORE DELETE ON local_document_restores WHEN EXISTS(SELECT 1 FROM local_documents WHERE id=OLD.document_id) BEGIN SELECT RAISE(ABORT,'immutable document restore'); END;
            CREATE TRIGGER IF NOT EXISTS document_history_delete AFTER DELETE ON local_documents BEGIN
                DELETE FROM local_document_versions WHERE document_id=OLD.id;
                DELETE FROM local_document_heads WHERE document_id=OLD.id;
                DELETE FROM local_document_restores WHERE document_id=OLD.id;
            END;")?;
        let mut q = tx.prepare("SELECT DISTINCT bot_id FROM local_documents LIMIT 257")?;
        let bots = q
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let count: i64 = tx.query_row("SELECT count(*) FROM local_documents", [], |r| r.get(0))?;
        if count > 256 {
            return Err(invalid());
        }
        for bot in bots {
            for d in list(tx, bot)? {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM local_document_heads WHERE document_id=?)",
                    [d.id],
                    |r| r.get(0),
                )?;
                if !exists {
                    let n: i64 = tx.query_row(
                        "SELECT count(*) FROM local_document_versions WHERE document_id=?",
                        [d.id],
                        |r| r.get(0),
                    )?;
                    if n != 0 {
                        return Err(invalid());
                    }
                    tx.execute(
                        "INSERT INTO local_document_heads VALUES(?,?,?)",
                        params![d.id, d.bot, d.revision],
                    )?;
                    capture(tx, &d)?;
                }
                versions(tx, &d)?;
            }
        }
        Ok(())
    })
}
pub fn validate(title: &str, body: &str) -> Result<(), String> {
    if title.trim() != title
        || title.is_empty()
        || title.len() > 160
        || title.chars().any(char::is_control)
    {
        return Err("Title must be nonempty, printable, at most 160 UTF-8 bytes.".into());
    }
    if body.len() > 65536
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        return Err("Body must be plain text, at most 64 KiB.".into());
    }
    Ok(())
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Document>> {
    let mut q=c.prepare("SELECT id,revision,kind,title,body FROM local_documents WHERE bot_id=? ORDER BY id DESC LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            let d = Document {
                id: r.get(0)?,
                bot,
                revision: r.get(1)?,
                kind: match r.get::<_, String>(2)?.as_str() {
                    "document" => Kind::Document,
                    "report" => Kind::Report,
                    "outline" => Kind::SlideOutline,
                    _ => return Err(invalid()),
                },
                title: r.get(3)?,
                body: r.get(4)?,
            };
            if d.id <= 0 || d.revision <= 0 || validate(&d.title, &d.body).is_err() {
                return Err(invalid());
            }
            Ok(d)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    Ok(rows)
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
/// SHA-256 of a versioned, length-prefixed encoding of exact UTF-8 fields.
/// No trimming, line-ending normalization, or ambiguous field concatenation.
pub fn digest(d: &Document) -> String {
    let mut bytes = b"tara/plain-document/v1\0".to_vec();
    for value in [d.kind.key(), d.title.as_str(), d.body.as_str()] {
        bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
        bytes.extend_from_slice(value.as_bytes());
    }
    crate::library::digest(&bytes)
}
fn capture(tx: &Transaction<'_>, d: &Document) -> rusqlite::Result<()> {
    validate(&d.title, &d.body).map_err(|_| invalid())?;
    let (count, bytes): (i64,i64) = tx.query_row("SELECT count(*),COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(body AS BLOB))+length(kind)),0) FROM local_document_versions",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let (per, per_bytes): (i64,i64) = tx.query_row("SELECT count(*),COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(body AS BLOB))+length(kind)),0) FROM local_document_versions WHERE document_id=?",[d.id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let size = (d.title.len() + d.body.len() + d.kind.key().len()) as i64;
    if d.id <= 0
        || d.revision <= 0
        || per >= HISTORY_LIMIT as i64
        || count >= HISTORY_GLOBAL_COUNT
        || bytes
            .checked_add(size)
            .is_none_or(|n| n > HISTORY_GLOBAL_BYTES)
        || per_bytes
            .checked_add(size)
            .is_none_or(|n| n > HISTORY_RECORD_BYTES)
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO local_document_versions VALUES(?,?,?,?,?,?,?)",
        params![
            d.id,
            d.bot,
            d.revision,
            d.kind.key(),
            d.title,
            d.body,
            digest(d)
        ],
    )?;
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub document: Document,
    pub digest: String,
}
fn versions(c: &Connection, current: &Document) -> rusqlite::Result<Vec<Version>> {
    let baseline: i64 = c.query_row(
        "SELECT baseline FROM local_document_heads WHERE document_id=? AND bot_id=?",
        params![current.id, current.bot],
        |r| r.get(0),
    )?;
    let mut q = c.prepare("SELECT bot_id,revision,kind,title,body,digest FROM local_document_versions WHERE document_id=? ORDER BY revision DESC LIMIT 33")?;
    let rows = q
        .query_map([current.id], |r| {
            let kind = match r.get::<_, String>(2)?.as_str() {
                "document" => Kind::Document,
                "report" => Kind::Report,
                "outline" => Kind::SlideOutline,
                _ => return Err(invalid()),
            };
            Ok(Version {
                document: Document {
                    id: current.id,
                    bot: r.get(0)?,
                    revision: r.get(1)?,
                    kind,
                    title: r.get(3)?,
                    body: r.get(4)?,
                },
                digest: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty()
        || rows.len() > HISTORY_LIMIT
        || baseline <= 0
        || current
            .revision
            .checked_sub(baseline)
            .and_then(|n| n.checked_add(1))
            != Some(rows.len() as i64)
        || rows[0].document != *current
    {
        return Err(invalid());
    }
    let mut bytes = 0i64;
    for (index, v) in rows.iter().enumerate() {
        let d = &v.document;
        if d.bot != current.bot
            || d.kind != current.kind
            || d.revision != current.revision - index as i64
            || validate(&d.title, &d.body).is_err()
            || v.digest != digest(d)
        {
            return Err(invalid());
        }
        bytes += (d.title.len() + d.body.len() + d.kind.key().len()) as i64;
    }
    if bytes > HISTORY_RECORD_BYTES {
        return Err(invalid());
    }
    Ok(rows)
}
/// Lead native hooks (src/app.rs and existing text cards in src/ui/product.rs):
/// - State.document_history: Option<(i64, Document, Vec<Version>)> (chat first).
/// - State.document_restore_review: Option<RestoreReview>.
/// - inspect_document_history(&Document): check live_allowed, Section::Spaces,
///   active_bot_id/current chat, checkpoint and reject dirty/storage_blocked;
///   call history(store.connection(), bot, chat, snapshot), retain exact result.
/// - review_document_restore(&Document, revision, digest): require the displayed
///   chat/current snapshot, clear old review, generate native nonce and preview.
/// - confirm_document_restore(nonce): follow RestoreReview's checkpoint contract.
/// - clear_document_history(): clear both fields on every context/edit change.
/// Existing card keys: document-history-{id}, document-restore-review-{id}-{rev},
/// document-restore-confirm-{nonce}, document-history-close-{id}. Capture exact
/// snapshots/revision/digest/nonce in callbacks, never a filtered-list index.
/// Render complete current and selected title/body/kind/digest with wrapping,
/// new revision number, five-minute expiry and local-only/no-authority notice.
/// No new workspace, file dialog, export approval or provider call is involved.
pub fn history(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Document,
) -> rusqlite::Result<Vec<Version>> {
    scope(c, bot, chat)?;
    if current.bot != bot || !list(c, bot)?.contains(current) {
        return Err(invalid());
    }
    versions(c, current)
}
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Document>,
    kind: Kind,
    title: &str,
    body: &str,
) -> rusqlite::Result<()> {
    atomic(tx, || {
        save_inner(tx, bot, chat, expected, kind, title, body)
    })
}
fn save_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Document>,
    kind: Kind,
    title: &str,
    body: &str,
) -> rusqlite::Result<()> {
    scope(tx, bot, chat)?;
    validate(title, body).map_err(|_| invalid())?;
    let rows = list(tx, bot)?;
    let next = if let Some(old) = expected {
        if old.bot != bot || old.kind != kind || !rows.contains(old) {
            return Err(invalid());
        }
        versions(tx, old)?;
        let next = Document {
            revision: old.revision.checked_add(1).ok_or_else(invalid)?,
            title: title.into(),
            body: body.into(),
            ..old.clone()
        };
        capture(tx, &next)?;
        if tx.execute("UPDATE local_documents SET revision=?,title=?,body=? WHERE id=? AND bot_id=? AND revision=?",params![next.revision,title,body,old.id,bot,old.revision])? != 1 { return Err(invalid()); }
        next
    } else {
        let count: i64 = tx.query_row("SELECT count(*) FROM local_documents", [], |r| r.get(0))?;
        if rows.len() >= 32 || count >= 256 {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_documents(bot_id,revision,kind,title,body) VALUES(?,1,?,?,?)",
            params![bot, kind.key(), title, body],
        )?;
        let d = Document {
            id: tx.last_insert_rowid(),
            bot,
            revision: 1,
            kind,
            title: title.into(),
            body: body.into(),
        };
        tx.execute(
            "INSERT INTO local_document_heads VALUES(?,?,1)",
            params![d.id, bot],
        )?;
        capture(tx, &d)?;
        d
    };
    versions(tx, &next)?;
    Ok(())
}
/// Session-local review: do not serialize/recover an approval across restart.
/// State hook: keep Option<RestoreReview> with (chat,current,versions); clear on
/// chat/agent/section/editor change, save/remove, checkpoint failure and close.
/// Confirm must compare the clicked nonce, take() the review, checkpoint, recheck
/// live_allowed/Spaces/current owner/chat, then intelligence_write(|tx| restore(...)).
/// Review hook: generate native_session_auth::nonce(), call preview_restore with
/// the selected revision/digest and current snapshot, then render both complete
/// snapshots and their digests. Use nonce() on the confirm callback, not row index.
/// Refresh documents afterward; never call export or a provider/tool path.
/// Logical deletion removes owned snapshots/receipts, not guaranteed disk erasure.
#[derive(Clone, Debug)]
pub struct RestoreReview {
    chat: i64,
    current: Document,
    version: Version,
    nonce: String,
    until: std::time::Instant,
}
impl RestoreReview {
    pub fn current(&self) -> &Document {
        &self.current
    }
    pub fn version(&self) -> &Version {
        &self.version
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    pub fn chat(&self) -> i64 {
        self.chat
    }
}
pub fn preview_restore(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Document,
    revision: i64,
    digest: &str,
    nonce: &str,
) -> rusqlite::Result<RestoreReview> {
    if nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_document_restores WHERE nonce=?)",
            [nonce],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let version = history(c, bot, chat, current)?
        .into_iter()
        .find(|v| {
            v.document.revision == revision && revision < current.revision && v.digest == digest
        })
        .ok_or_else(invalid)?;
    Ok(RestoreReview {
        chat,
        current: current.clone(),
        version,
        nonce: nonce.into(),
        until: std::time::Instant::now() + std::time::Duration::from_secs(300),
    })
}
pub fn restore(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &RestoreReview,
) -> rusqlite::Result<()> {
    atomic(tx, || {
        if review.chat != chat
            || review.current.bot != bot
            || std::time::Instant::now() >= review.until
        {
            return Err(invalid());
        }
        let fresh = preview_restore(
            tx,
            bot,
            chat,
            &review.current,
            review.version.document.revision,
            &review.version.digest,
            &review.nonce,
        )?;
        if fresh.version != review.version {
            return Err(invalid());
        }
        let d = &review.version.document;
        save_inner(
            tx,
            bot,
            chat,
            Some(&review.current),
            d.kind,
            &d.title,
            &d.body,
        )?;
        tx.execute(
            "INSERT INTO local_document_restores VALUES(?,?,?,?,?,?,?)",
            params![
                d.id,
                bot,
                chat,
                review.current.revision.checked_add(1).ok_or_else(invalid)?,
                d.revision,
                review.version.digest,
                review.nonce
            ],
        )?;
        Ok(())
    })
}
pub fn remove(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Document,
) -> rusqlite::Result<()> {
    scope(tx, bot, chat)?;
    if expected.bot != bot || !list(tx, bot)?.contains(expected) {
        return Err(invalid());
    }
    if tx.execute(
        "DELETE FROM local_documents WHERE id=? AND bot_id=? AND revision=?",
        params![expected.id, bot, expected.revision],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn export(d: &Document) -> Result<String, String> {
    validate(&d.title, &d.body)?;
    Ok(format!("{}\n\n{}", d.title, d.body))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_scope_and_stale_document_rejection() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        save(
            &tx,
            0,
            10,
            None,
            Kind::Report,
            "Synthetic",
            "Findings\nNone recorded.",
        )
        .unwrap();
        let d = list(&tx, 0).unwrap().remove(0);
        assert!(list(&tx, 1).unwrap().is_empty());
        assert!(save(&tx, 1, 11, Some(&d), d.kind, "Copy", "Other").is_err());
        assert!(save(&tx, 0, 10, Some(&d), Kind::Document, "Changed kind", "").is_err());
        save(&tx, 0, 10, Some(&d), d.kind, "Updated", "Reviewed.").unwrap();
        assert!(remove(&tx, 0, 10, &d).is_err());
        let next = list(&tx, 0).unwrap().remove(0);
        assert_eq!(next.revision, 2);
        assert_eq!(export(&next).unwrap(), "Updated\n\nReviewed.");
        assert!(save(&tx, 0, 10, Some(&next), next.kind, "Invalid", "\0").is_err());
        remove(&tx, 0, 10, &next).unwrap();
        assert!(list(&tx, 0).unwrap().is_empty());
    }
    fn setup() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1),(12,0);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        c
    }
    fn write(
        c: &mut Connection,
        old: Option<&Document>,
        kind: Kind,
        title: &str,
        body: &str,
    ) -> Document {
        let tx = c.transaction().unwrap();
        save(&tx, 0, 10, old, kind, title, body).unwrap();
        tx.commit().unwrap();
        list(c, 0).unwrap().remove(0)
    }
    fn review(c: &Connection, d: &Document) -> RestoreReview {
        let v = history(c, 0, 10, d).unwrap().pop().unwrap();
        preview_restore(c, 0, 10, d, v.document.revision, &v.digest, &"a".repeat(32)).unwrap()
    }
    #[test]
    fn all_kinds_exact_restore_scope_expiry_stale_and_replay() {
        for kind in Kind::ALL {
            let mut c = setup();
            let first = write(&mut c, None, kind, "Résumé", "line\r\nline\t終\n");
            let current = write(&mut c, Some(&first), kind, "Renamed", "edited");
            let r = review(&c, &current);
            assert_eq!(r.version.document, first);
            assert_eq!(r.version.digest, digest(&first));
            let mut changed = first.clone();
            changed.body = changed.body.replace("\r\n", "\n");
            assert_ne!(digest(&first), digest(&changed));
            assert!(history(&c, 0, 10, &first).is_err());
            assert!(history(&c, 1, 11, &current).is_err());
            assert!(history(&c, 0, 11, &current).is_err());
            assert!(
                preview_restore(&c, 0, 10, &current, 1, &"0".repeat(64), &"b".repeat(32)).is_err()
            );
            let mut expired = r.clone();
            expired.until = std::time::Instant::now();
            let tx = c.transaction().unwrap();
            assert!(restore(&tx, 0, 10, &expired).is_err());
            assert!(restore(&tx, 1, 11, &r).is_err());
            assert!(restore(&tx, 0, 12, &r).is_err());
            tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
                .unwrap();
            assert!(restore(&tx, 0, 10, &r).is_err());
            assert!(remove(&tx, 0, 10, &current).is_err());
            assert!(save(&tx, 0, 10, Some(&current), kind, "No", "No").is_err());
            tx.execute("DELETE FROM archived_conversations", [])
                .unwrap();
            restore(&tx, 0, 10, &r).unwrap();
            assert!(restore(&tx, 0, 10, &r).is_err());
            tx.commit().unwrap();
            let restored = list(&c, 0).unwrap().remove(0);
            assert_eq!(
                (restored.id, restored.bot, restored.kind),
                (first.id, first.bot, first.kind)
            );
            assert_eq!(
                (&restored.title, &restored.body),
                (&first.title, &first.body)
            );
            assert_eq!(restored.revision, 3);
            assert_eq!(history(&c, 0, 10, &restored).unwrap().len(), 3);
            assert!(preview_restore(&c, 0, 10, &restored, 1, &digest(&first), r.nonce()).is_err());
            let v = history(&c, 0, 10, &restored).unwrap().remove(1);
            let stale =
                preview_restore(&c, 0, 10, &restored, 2, &v.digest, &"b".repeat(32)).unwrap();
            write(&mut c, Some(&restored), kind, "next", "next");
            let tx = c.transaction().unwrap();
            assert!(restore(&tx, 0, 10, &stale).is_err());
            tx.commit().unwrap();
        }
    }
    #[test]
    fn failed_save_and_restore_rollback_even_if_caller_commits() {
        let mut c = setup();
        let first = write(&mut c, None, Kind::Report, "First", "body");
        let current = write(&mut c, Some(&first), first.kind, "Second", "edit");
        let r = review(&c, &current);
        c.execute_batch("CREATE TRIGGER reject_document_update BEFORE UPDATE ON local_documents BEGIN SELECT RAISE(ABORT,'fixture update failure'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(save(&tx, 0, 10, Some(&current), current.kind, "Third", "x").is_err());
        tx.commit().unwrap();
        assert_eq!(history(&c, 0, 10, &current).unwrap().len(), 2);
        c.execute_batch("DROP TRIGGER reject_document_update;CREATE TRIGGER reject_document_receipt BEFORE INSERT ON local_document_restores BEGIN SELECT RAISE(ABORT,'fixture receipt failure'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![current.clone()]);
        assert_eq!(history(&c, 0, 10, &current).unwrap().len(), 2);
        c.execute_batch("DROP TRIGGER reject_document_receipt;CREATE TRIGGER reject_document_capture BEFORE INSERT ON local_document_versions BEGIN SELECT RAISE(ABORT,'fixture capture failure'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(save(&tx, 0, 10, None, Kind::Document, "New", "x").is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![current]);
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_document_heads", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn immutable_tampered_missing_and_wrong_owner_snapshots_fail_closed() {
        let mut c = setup();
        let first = write(&mut c, None, Kind::Document, "First", "body");
        let current = write(&mut c, Some(&first), first.kind, "Second", "edit");
        assert!(
            c.execute("UPDATE local_document_versions SET body='tamper'", [])
                .is_err()
        );
        assert!(
            c.execute("DELETE FROM local_document_versions", [])
                .is_err()
        );
        c.execute_batch("DROP TRIGGER document_versions_immutable")
            .unwrap();
        assert!(!history_ready(&c).unwrap());
        c.execute(
            "UPDATE local_document_versions SET bot_id=1 WHERE revision=1",
            [],
        )
        .unwrap();
        assert!(history(&c, 0, 10, &current).is_err());
        c.execute(
            "UPDATE local_document_versions SET bot_id=0,body='tamper' WHERE revision=1",
            [],
        )
        .unwrap();
        assert!(history(&c, 0, 10, &current).is_err());
        c.execute(
            "UPDATE local_document_versions SET body='body' WHERE revision=1",
            [],
        )
        .unwrap();
        c.execute_batch("DROP TRIGGER document_versions_no_delete;DELETE FROM local_document_versions WHERE revision=1").unwrap();
        assert!(history(&c, 0, 10, &current).is_err());
        let tx = c.transaction().unwrap();
        assert!(save(&tx, 0, 10, Some(&current), current.kind, "No", "No").is_err());
        // Corrupt history must not trap content against the existing deletion path.
        remove(&tx, 0, 10, &current).unwrap();
        tx.commit().unwrap();
        for table in [
            "local_document_versions",
            "local_document_heads",
            "local_document_restores",
        ] {
            assert_eq!(
                c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
    }
    #[test]
    fn count_and_byte_capacity_preserve_current_and_allow_deletion() {
        for large in [false, true] {
            let mut c = setup();
            let body = if large { "x".repeat(65536) } else { "x".into() };
            let mut current = write(&mut c, None, Kind::SlideOutline, "Title", &body);
            for _ in 1..31 {
                current = write(&mut c, Some(&current), current.kind, "Title", &body);
            }
            if !large {
                current = write(&mut c, Some(&current), current.kind, "Title", &body);
            }
            let before = history(&c, 0, 10, &current).unwrap();
            let r = review(&c, &current);
            let tx = c.transaction().unwrap();
            assert!(save(&tx, 0, 10, Some(&current), current.kind, "Title", &body).is_err());
            assert!(restore(&tx, 0, 10, &r).is_err());
            tx.commit().unwrap();
            assert_eq!(history(&c, 0, 10, &current).unwrap(), before);
            let tx = c.transaction().unwrap();
            remove(&tx, 0, 10, &current).unwrap();
            tx.commit().unwrap();
            assert!(list(&c, 0).unwrap().is_empty());
            assert_eq!(
                c.query_row("SELECT count(*) FROM local_document_versions", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
    }
    #[test]
    fn legacy_current_only_baseline_restart_and_durable_nonce() {
        let path = std::env::temp_dir().join(format!(
            "tara-c118-document-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut c = Connection::open(&path).unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0);INSERT INTO chats VALUES(10,0);CREATE TABLE local_documents(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER,revision INTEGER,kind TEXT,title TEXT,body TEXT);INSERT INTO local_documents VALUES(1,0,7,'report','Legacy','Exact');").unwrap();
        assert!(!history_ready(&c).unwrap());
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(history_ready(&c).unwrap());
        let first = list(&c, 0).unwrap().remove(0);
        assert_eq!(
            history(&c, 0, 10, &first)
                .unwrap()
                .iter()
                .map(|v| v.document.revision)
                .collect::<Vec<_>>(),
            vec![7]
        );
        let current = write(&mut c, Some(&first), first.kind, "Edit", "New");
        let r = review(&c, &current);
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r).unwrap();
        tx.commit().unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        let current = list(&c, 0).unwrap().remove(0);
        assert_eq!(current.revision, 9);
        assert_eq!(current.body, "Exact");
        assert_eq!(history(&c, 0, 10, &current).unwrap().len(), 3);
        assert!(preview_restore(&c, 0, 10, &current, 7, &digest(&first), r.nonce()).is_err());
        let tx = c.transaction().unwrap();
        remove(&tx, 0, 10, &current).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_document_restores", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn global_history_count_and_bytes_reject_creation_atomically() {
        for byte_limit in [false, true] {
            let mut c = setup();
            let current = write(&mut c, None, Kind::Document, "Existing", "body");
            // Direct bounded synthetic rows isolate the global budget from the
            // per-record budget; no production bypass or retention pruning.
            let (count, body) = if byte_limit {
                (1024, "x".repeat(65536))
            } else {
                (8191, "x".into())
            };
            c.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1) INSERT INTO local_document_versions SELECT 1000+(i-1)/32,0,1+(i-1)%32,'document','Fixture',?2,?3 FROM n",params![count,body,"0".repeat(64)]).unwrap();
            let tx = c.transaction().unwrap();
            assert!(save(&tx, 0, 10, None, Kind::Document, "Rejected", "body").is_err());
            assert!(save(&tx, 0, 10, Some(&current), current.kind, "Rejected", "body").is_err());
            tx.commit().unwrap();
            assert_eq!(list(&c, 0).unwrap(), vec![current.clone()]);
            assert_eq!(history(&c, 0, 10, &current).unwrap().len(), 1);
            assert_eq!(
                c.query_row("SELECT count(*) FROM local_document_heads", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                1
            );
            let tx = c.transaction().unwrap();
            remove(&tx, 0, 10, &current).unwrap();
            tx.commit().unwrap();
        }
    }
    #[test]
    fn migration_failure_rolls_back_schema_and_partial_baselines() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE local_documents(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER,revision INTEGER,kind TEXT,title TEXT,body TEXT);INSERT INTO local_documents VALUES(1,0,7,'document','Valid','body'),(2,1,3,'report','Invalid',char(0));").unwrap();
        let tx = c.transaction().unwrap();
        assert!(migrate(&tx).is_err());
        tx.commit().unwrap();
        assert!(!history_ready(&c).unwrap());
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='local_document_versions'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_documents", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
    }
    #[test]
    fn utf8_limits_digest_field_boundaries_and_partial_schema_readiness() {
        assert!(validate(&"é".repeat(80), &"é".repeat(32768)).is_ok());
        assert!(validate(&"é".repeat(81), "").is_err());
        assert!(validate("Title", &"é".repeat(32769)).is_err());
        assert!(validate(" padded", "").is_err());
        let mut c = setup();
        assert!(history_ready(&c).unwrap());
        let d = write(&mut c, None, Kind::Document, "a", "bc");
        let mut other = d.clone();
        other.title = "ab".into();
        other.body = "c".into();
        assert_ne!(digest(&d), digest(&other));
        other = d.clone();
        other.kind = Kind::Report;
        assert_ne!(digest(&d), digest(&other));
        c.execute_batch(
            "ALTER TABLE local_document_restores RENAME COLUMN source_digest TO obsolete_digest",
        )
        .unwrap();
        assert!(!history_ready(&c).unwrap());
    }
}
