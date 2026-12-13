//! Structured local artifacts, separate from legacy text documents.
use crate::{document_block_model as blocks, presentation_slide_model as slides};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub enum Content {
    Document(blocks::Document),
    Presentation(slides::SlideDeck),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureEdit {
    AddBlock(blocks::BlockKind),
    RemoveBlock(i64),
    MoveBlock(i64, bool),
    ChangeBlockKind(i64, blocks::BlockKind),
    AddSlide,
    RemoveSlide(i64),
}
impl Content {
    pub fn title(&self) -> &str {
        match self {
            Self::Document(d) => &d.title,
            Self::Presentation(d) => &d.title,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Document(d) => blocks::validate_document(d),
            Self::Presentation(d) => slides::validate_deck(d),
        }
        .map_err(str::to_owned)
    }
    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.len() > 256 * 1024 {
            return Err("Structured artifact exceeds encoded input limit.".into());
        }
        let d: Self =
            serde_json::from_str(raw).map_err(|e| format!("Invalid structured artifact: {e}"))?;
        d.validate()?;
        Ok(d)
    }
    pub fn encode(&self) -> String {
        serde_json::to_string_pretty(self).expect("bounded typed content")
    }
    pub fn starter(deck: bool) -> Self {
        if deck {
            Self::Presentation(slides::SlideDeck {
                title: "New presentation".into(),
                slides: vec![slides::Slide {
                    id: 1,
                    title: "Title".into(),
                    bullets: vec![],
                    speaker_notes: None,
                }],
            })
        } else {
            Self::Document(blocks::Document {
                title: "New document".into(),
                blocks: vec![blocks::DocumentBlock {
                    id: 1,
                    kind: blocks::BlockKind::Heading,
                    text: "Summary".into(),
                }],
            })
        }
    }
    pub fn edit_structure(&self, edit: StructureEdit) -> Result<Self, String> {
        self.validate()?;
        let mut next = self.clone();
        match (&mut next, edit) {
            (Self::Document(d), StructureEdit::AddBlock(kind)) => {
                let id = d
                    .blocks
                    .iter()
                    .map(|b| b.id)
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or("Block ID exhausted.")?;
                d.blocks.push(blocks::DocumentBlock {
                    id,
                    kind,
                    text: match kind {
                        blocks::BlockKind::Heading => "New heading",
                        blocks::BlockKind::Paragraph => "New paragraph",
                        blocks::BlockKind::Bullet => "New bullet",
                    }
                    .into(),
                });
            }
            (Self::Document(d), StructureEdit::RemoveBlock(id)) => {
                let i = d
                    .blocks
                    .iter()
                    .position(|b| b.id == id)
                    .ok_or("Block missing.")?;
                d.blocks.remove(i);
            }
            (Self::Document(d), StructureEdit::MoveBlock(id, earlier)) => {
                let i = d
                    .blocks
                    .iter()
                    .position(|b| b.id == id)
                    .ok_or("Block missing.")?;
                let j = if earlier {
                    i.checked_sub(1)
                } else {
                    i.checked_add(1).filter(|j| *j < d.blocks.len())
                }
                .ok_or("Block already at edge.")?;
                d.blocks.swap(i, j);
            }
            (Self::Document(d), StructureEdit::ChangeBlockKind(id, kind)) => {
                d.blocks
                    .iter_mut()
                    .find(|b| b.id == id)
                    .ok_or("Block missing.")?
                    .kind = kind;
            }
            (Self::Presentation(d), StructureEdit::AddSlide) => {
                let id = d
                    .slides
                    .iter()
                    .map(|s| s.id)
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or("Slide ID exhausted.")?;
                *d = crate::presentation_slide_edit::edit_deck(
                    d,
                    d,
                    crate::presentation_slide_edit::DeckEdit::Insert {
                        index: d.slides.len(),
                        slide: slides::Slide {
                            id,
                            title: "New slide".into(),
                            bullets: vec![],
                            speaker_notes: None,
                        },
                    },
                )
                .map_err(str::to_owned)?;
            }
            (Self::Presentation(d), StructureEdit::RemoveSlide(id)) => {
                *d = crate::presentation_slide_edit::edit_deck(
                    d,
                    d,
                    crate::presentation_slide_edit::DeckEdit::Remove { id },
                )
                .map_err(str::to_owned)?;
            }
            _ => return Err("Wrong artifact type.".into()),
        }
        next.validate()?;
        Ok(next)
    }
    pub fn move_slide(
        &self,
        index: usize,
        expected: &slides::Slide,
        to: usize,
    ) -> Result<Self, String> {
        let Self::Presentation(d) = self else {
            return Err("Not a presentation.".into());
        };
        crate::presentation_slide_edit::edit_slide(
            d,
            index,
            expected,
            crate::presentation_slide_edit::SlideEdit::MoveTo(to),
        )
        .map(Self::Presentation)
        .map_err(str::to_owned)
    }
    pub fn replace_block(
        &self,
        expected: &blocks::DocumentBlock,
        text: &str,
    ) -> Result<Self, String> {
        let Self::Document(d) = self else {
            return Err("Not a document.".into());
        };
        crate::document_block_edit::replace_block(
            d,
            expected,
            blocks::DocumentBlock {
                text: text.into(),
                ..expected.clone()
            },
        )
        .map(Self::Document)
        .map_err(str::to_owned)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub content: Content,
}
// No history foreign keys: existing reviewed data-rights deletion must remain valid.
// Exact snapshots are retained until artifact deletion; capacity rejects saves, never prunes.
pub const HISTORY_LIMIT: usize = 32;
const HISTORY_BYTES: i64 = 64 * 1024 * 1024;
// Lead integration: include both history tables and all three history triggers in
// Store::migrate_with_timeout readiness; old v11 databases otherwise return early.
// Artifact DELETE automatically removes snapshots/restoration metadata. Broader
// owner/workspace data-rights flows must delete their artifacts in the same review.
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_structured_artifacts(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),content TEXT NOT NULL CHECK(length(content)<=262144)); CREATE TABLE IF NOT EXISTS local_structured_copy_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,source_id INTEGER NOT NULL,source_revision INTEGER NOT NULL CHECK(source_revision>0),source_digest TEXT NOT NULL CHECK(length(source_digest)=64),copy_digest TEXT NOT NULL CHECK(length(copy_digest)=64),nonce TEXT NOT NULL UNIQUE CHECK(length(nonce)=32));
        CREATE TABLE IF NOT EXISTS local_structured_versions(artifact_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),content TEXT NOT NULL CHECK(length(CAST(content AS BLOB))<=262144),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(artifact_id,revision)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS local_structured_restores(artifact_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,revision INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_digest TEXT NOT NULL,nonce TEXT NOT NULL UNIQUE,PRIMARY KEY(artifact_id,revision));
        CREATE TRIGGER IF NOT EXISTS structured_versions_immutable BEFORE UPDATE ON local_structured_versions BEGIN SELECT RAISE(ABORT,'immutable structured revision'); END;
        CREATE TRIGGER IF NOT EXISTS structured_versions_no_delete BEFORE DELETE ON local_structured_versions WHEN EXISTS(SELECT 1 FROM local_structured_artifacts WHERE id=OLD.artifact_id) BEGIN SELECT RAISE(ABORT,'immutable structured revision'); END;
        CREATE TRIGGER IF NOT EXISTS structured_history_delete AFTER DELETE ON local_structured_artifacts BEGIN DELETE FROM local_structured_versions WHERE artifact_id=OLD.id; DELETE FROM local_structured_restores WHERE artifact_id=OLD.id; END;")?;
    // Only the revision actually present in legacy storage can become a baseline.
    let mut q = tx.prepare(
        "SELECT id,bot_id,revision,content FROM local_structured_artifacts ORDER BY id LIMIT 257",
    )?;
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 256 {
        return Err(invalid());
    }
    for (id, bot, revision, raw) in rows {
        capture(tx, id, bot, revision, &raw)?;
    }
    Ok(())
}
fn capture(
    tx: &Transaction<'_>,
    id: i64,
    bot: i64,
    revision: i64,
    raw: &str,
) -> rusqlite::Result<()> {
    Content::parse(raw).map_err(|_| invalid())?;
    if id <= 0 || revision <= 0 {
        return Err(invalid());
    }
    let digest = crate::library::digest(raw.as_bytes());
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_structured_versions WHERE artifact_id=? AND revision=?)",
        params![id, revision],
        |r| r.get(0),
    )?;
    if exists {
        let exact: bool = tx.query_row("SELECT bot_id=? AND content=? AND digest=? FROM local_structured_versions WHERE artifact_id=? AND revision=?",params![bot,raw,digest,id,revision],|r|r.get(0))?;
        return if exact { Ok(()) } else { Err(invalid()) };
    }
    let (count,bytes): (i64,i64) = tx.query_row("SELECT count(*),COALESCE(sum(length(CAST(content AS BLOB))),0) FROM local_structured_versions",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let per: i64 = tx.query_row(
        "SELECT count(*) FROM local_structured_versions WHERE artifact_id=?",
        [id],
        |r| r.get(0),
    )?;
    if per >= HISTORY_LIMIT as i64 || count >= 8192 || bytes + raw.len() as i64 > HISTORY_BYTES {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO local_structured_versions VALUES(?,?,?,?,?)",
        params![id, bot, revision, raw, digest],
    )?;
    Ok(())
}

pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Record>> {
    let mut q=c.prepare("SELECT id,revision,content FROM local_structured_artifacts WHERE bot_id=? ORDER BY id DESC LIMIT 33")?;
    let records = q
        .query_map([bot], |r| {
            let raw: String = r.get(2)?;
            let a = Record {
                id: r.get(0)?,
                bot,
                revision: r.get(1)?,
                content: Content::parse(&raw).map_err(|_| invalid())?,
            };
            if a.id <= 0 || a.revision <= 0 {
                return Err(invalid());
            }
            Ok(a)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if records.len() > 32 {
        return Err(invalid());
    }
    Ok(records)
}
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    old: Option<&Record>,
    content: &Content,
) -> rusqlite::Result<()> {
    tx.execute_batch("SAVEPOINT structured_save")?;
    let result = save_inner(tx, bot, chat, old, content, None);
    match result {
        Ok(()) => tx.execute_batch("RELEASE structured_save"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO structured_save; RELEASE structured_save")?;
            Err(e)
        }
    }
}
fn save_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    old: Option<&Record>,
    content: &Content,
    exact_raw: Option<&str>,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)? || content.validate().is_err() {
        return Err(invalid());
    }
    let raw = match exact_raw {
        Some(raw) if Content::parse(raw).map_err(|_| invalid())? == *content => raw.to_owned(),
        Some(_) => return Err(invalid()),
        None => serde_json::to_string(content).map_err(|_| invalid())?,
    };
    if raw.len() > 262144 {
        return Err(invalid());
    }
    let current = list(tx, bot)?;
    if let Some(old) = old {
        if old.bot != bot
            || !current.contains(old)
            || std::mem::discriminant(&old.content) != std::mem::discriminant(content)
        {
            return Err(invalid());
        }
        let prior: String = tx.query_row(
            "SELECT content FROM local_structured_artifacts WHERE id=? AND bot_id=?",
            params![old.id, bot],
            |r| r.get(0),
        )?;
        capture(tx, old.id, bot, old.revision, &prior)?;
        let next = old.revision.checked_add(1).ok_or_else(invalid)?;
        capture(tx, old.id, bot, next, &raw)?;
        if tx.execute("UPDATE local_structured_artifacts SET revision=?,content=? WHERE id=? AND bot_id=? AND revision=?",params![next,raw,old.id,bot,old.revision])?!=1{return Err(invalid());}
    } else {
        if current.len() >= 32
            || tx.query_row("SELECT count(*) FROM local_structured_artifacts", [], |r| {
                r.get::<_, i64>(0)
            })? >= 256
        {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_structured_artifacts(bot_id,revision,content) VALUES(?,1,?)",
            params![bot, raw],
        )?;
        capture(tx, tx.last_insert_rowid(), bot, 1, &raw)?;
    }
    Ok(())
}
/// Digest covers exact stored JSON bytes, including legacy whitespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub revision: i64,
    pub digest: String,
    pub content: Content,
    raw: String,
}
fn history_scope(c: &Connection, bot: i64, chat: i64, current: &Record) -> rusqlite::Result<()> {
    if current.bot != bot
        || !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || !list(c, bot)?.contains(current)
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn history(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Record,
) -> rusqlite::Result<Vec<Version>> {
    history_scope(c, bot, chat, current)?;
    let mut q = c.prepare("SELECT revision,content,digest FROM local_structured_versions WHERE artifact_id=? AND bot_id=? ORDER BY revision DESC LIMIT 33")?;
    let rows = q
        .query_map(params![current.id, bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty() || rows.len() > HISTORY_LIMIT {
        return Err(invalid());
    }
    let mut out = Vec::new();
    for (revision, raw, digest) in rows {
        let content = Content::parse(&raw).map_err(|_| invalid())?;
        if revision <= 0
            || revision > current.revision
            || !hex(&digest, 64)
            || crate::library::digest(raw.as_bytes()) != digest
            || std::mem::discriminant(&content) != std::mem::discriminant(&current.content)
        {
            return Err(invalid());
        }
        out.push(Version {
            revision,
            digest,
            content,
            raw,
        });
    }
    let raw: String = c.query_row(
        "SELECT content FROM local_structured_artifacts WHERE id=? AND bot_id=?",
        params![current.id, bot],
        |r| r.get(0),
    )?;
    if out[0].revision != current.revision || out[0].raw != raw {
        return Err(invalid());
    }
    Ok(out)
}
#[derive(Clone, Debug)]
pub struct RestoreReview {
    chat: i64,
    current: Record,
    version: Version,
    nonce: String,
    until: std::time::Instant,
}
pub fn preview_restore(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Record,
    revision: i64,
    digest: &str,
    nonce: &str,
) -> rusqlite::Result<RestoreReview> {
    if !hex(nonce, 32)
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_structured_restores WHERE nonce=?)",
            [nonce],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let version = history(c, bot, chat, current)?
        .into_iter()
        .find(|v| v.revision == revision && v.digest == digest && revision < current.revision)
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
    if fresh.version != review.version {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT structured_restore")?;
    let result = (|| {
        save_inner(
            tx,
            bot,
            chat,
            Some(&review.current),
            &review.version.content,
            Some(&review.version.raw),
        )?;
        tx.execute(
            "INSERT INTO local_structured_restores VALUES(?,?,?,?,?,?,?)",
            params![
                review.current.id,
                bot,
                chat,
                review.current.revision + 1,
                review.version.revision,
                review.version.digest,
                review.nonce
            ],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE structured_restore"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO structured_restore; RELEASE structured_restore")?;
            Err(e)
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyReview {
    pub chat: i64,
    pub source: Record,
    pub content: Content,
    pub nonce: String,
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn preview_copy(
    c: &Connection,
    bot: i64,
    chat: i64,
    source: &Record,
    title: &str,
    nonce: &str,
) -> rusqlite::Result<CopyReview> {
    if source.bot != bot
        || !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || !list(c, bot)?.contains(source)
        || !hex(nonce, 32)
        || title.trim() != title
        || title == source.content.title()
        || !crate::intelligence::safe_identity(title)
    {
        return Err(invalid());
    }
    let mut content = source.content.clone();
    match &mut content {
        Content::Document(d) => d.title = title.into(),
        Content::Presentation(d) => d.title = title.into(),
    }
    content.validate().map_err(|_| invalid())?;
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_structured_copy_receipts WHERE nonce=?)",
        [nonce],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid());
    }
    Ok(CopyReview {
        chat,
        source: source.clone(),
        content,
        nonce: nonce.into(),
    })
}
pub fn save_copy(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &CopyReview,
) -> rusqlite::Result<i64> {
    if preview_copy(tx, bot, chat, &r.source, r.content.title(), &r.nonce)? != *r {
        return Err(invalid());
    }
    save(tx, bot, chat, None, &r.content)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_structured_copy_receipts VALUES(?,?,?,?,?,?,?,?)",
        params![
            id,
            bot,
            chat,
            r.source.id,
            r.source.revision,
            crate::library::digest(r.source.content.encode().as_bytes()),
            crate::library::digest(r.content.encode().as_bytes()),
            r.nonce
        ],
    )?;
    Ok(id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyReceipt {
    pub artifact: i64,
    pub source: i64,
    pub revision: i64,
    pub original: bool,
    pub source_current: bool,
}
pub fn copy_receipts(
    c: &Connection,
    bot: i64,
    records: &[Record],
) -> rusqlite::Result<Vec<CopyReceipt>> {
    let mut q=c.prepare("SELECT artifact_id,source_id,source_revision,source_digest,copy_digest FROM local_structured_copy_receipts WHERE bot_id=? ORDER BY artifact_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    rows.into_iter()
        .map(|(artifact, source, revision, src, dst)| {
            if artifact <= source
                || source <= 0
                || revision <= 0
                || !hex(&src, 64)
                || !hex(&dst, 64)
                || !records.iter().any(|r| r.bot == bot && r.id == artifact)
            {
                return Err(invalid());
            }
            let matches = |id, rev, digest: &str| {
                records.iter().any(|r| {
                    r.bot == bot
                        && r.id == id
                        && r.revision == rev
                        && crate::library::digest(r.content.encode().as_bytes()) == digest
                })
            };
            Ok(CopyReceipt {
                artifact,
                source,
                revision,
                original: matches(artifact, 1, &dst),
                source_current: matches(source, revision, &src),
            })
        })
        .collect()
}
#[derive(Default)]
pub struct CopyPanel {
    pub source: Option<(i64, Record)>,
    pub title: rune::TextEdit,
    pub review: Option<(CopyReview, std::time::Instant)>,
    pub receipts: Vec<CopyReceipt>,
    pub history: Option<(i64, Record, Vec<Version>)>,
    pub restore_review: Option<RestoreReview>,
}
impl CopyPanel {
    pub fn clear(&mut self) {
        self.history = None;
        self.restore_review = None;
        self.source = None;
        self.review = None;
        self.title.replace_text("");
    }
}
impl crate::app::State {
    pub fn inspect_structured_history(&mut self, current: &Record) {
        self.structured_copy.clear();
        if !self.structured_history_allowed() {
            return;
        }
        let chat = self.current().id;
        match history(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            chat,
            current,
        ) {
            Ok(rows) => self.structured_copy.history = Some((chat, current.clone(), rows)),
            Err(_) => {
                self.table_notice =
                    Some("History unavailable: stale source or invalid snapshot digest.".into())
            }
        }
    }
    fn structured_history_allowed(&self) -> bool {
        self.section == Some(crate::workspace::Section::Spaces)
            && self.live_allowed()
            && !self.current().archived
            && self.structured_edit.is_none()
    }
    pub fn review_structured_restore(
        &mut self,
        expected_chat: i64,
        expected: &Record,
        revision: i64,
        digest: &str,
    ) {
        if !self.structured_history_allowed() {
            return;
        }
        let Some((chat, current, _)) = self.structured_copy.history.as_ref() else {
            return;
        };
        if *chat != self.current().id || *chat != expected_chat || current != expected {
            return;
        }
        self.structured_copy.restore_review = None;
        let Ok(nonce) = crate::native_session_auth::nonce() else {
            return;
        };
        match preview_restore(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            *chat,
            current,
            revision,
            digest,
            &nonce,
        ) {
            Ok(review) => self.structured_copy.restore_review = Some(review),
            Err(_) => {
                self.table_notice =
                    Some("Restore source changed or review invalid; inspect again.".into())
            }
        }
    }
    pub fn confirm_structured_restore(&mut self, nonce: &str) {
        if !self
            .structured_copy
            .restore_review
            .as_ref()
            .is_some_and(|r| r.nonce == nonce)
        {
            return;
        }
        let Some(review) = self.structured_copy.restore_review.take() else {
            return;
        };
        if !self.structured_history_allowed()
            || self.current().id != review.chat
            || self.active_bot_id() != review.current.bot
            || !self
                .structured_copy
                .history
                .as_ref()
                .is_some_and(|(chat, r, _)| *chat == review.chat && *r == review.current)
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
            .intelligence_write(|tx| restore(tx, review.current.bot, review.chat, &review))
            .is_ok();
        self.structured_copy.clear();
        self.refresh_tables();
        self.table_notice = Some(if ok {"Historical content saved as a NEW revision. Copy/report receipts unchanged; restored content is edited, not re-attested."} else {"Restore rejected: stale review, invalid digest or history capacity. Nothing saved."}.into());
    }
    pub fn select_structured_copy(&mut self, r: &Record) {
        self.structured_copy.clear();
        if self.section != Some(crate::workspace::Section::Spaces)
            || !self.live_allowed()
            || self.current().archived
            || self.structured_edit.is_some()
            || r.bot != self.active_bot_id()
            || !self.structured_artifacts.contains(r)
        {
            return;
        }
        self.structured_copy.source = Some((self.current().id, r.clone()));
        self.structured_copy.title.replace_text("Local copy");
    }
    pub fn review_structured_copy(&mut self) {
        self.structured_copy.review = None;
        let Some((chat, r)) = self.structured_copy.source.clone() else {
            return;
        };
        if self.section != Some(crate::workspace::Section::Spaces)
            || !self.live_allowed()
            || self.current().archived
            || self.current().id != chat
            || self.structured_edit.is_some()
            || self.active_bot_id() != r.bot
        {
            return;
        }
        let Ok(nonce) = crate::native_session_auth::nonce() else {
            return;
        };
        match preview_copy(
            self.store.as_ref().unwrap().connection(),
            r.bot,
            chat,
            &r,
            self.structured_copy.title.text.trim(),
            &nonce,
        ) {
            Ok(v) => {
                self.structured_copy.review = Some((
                    v,
                    std::time::Instant::now() + std::time::Duration::from_secs(300),
                ))
            }
            Err(_) => {
                self.table_notice = Some("Copy source or title invalid; nothing saved.".into())
            }
        }
    }
    pub fn confirm_structured_copy(&mut self, nonce: &str) {
        if !self
            .structured_copy
            .review
            .as_ref()
            .is_some_and(|(r, _)| r.nonce == nonce)
        {
            return;
        }
        let Some((r, until)) = self.structured_copy.review.take() else {
            return;
        };
        if self.section != Some(crate::workspace::Section::Spaces)
            || !self.live_allowed()
            || self.current().archived
            || self.current().id != r.chat
            || self.active_bot_id() != r.source.bot
            || self.structured_edit.is_some()
            || self.structured_copy.source.as_ref() != Some(&(r.chat, r.source.clone()))
            || self.structured_copy.title.text.trim() != r.content.title()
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
            .intelligence_write(|tx| save_copy(tx, r.source.bot, r.chat, &r))
            .is_ok();
        if ok {
            self.structured_copy.clear();
        }
        self.refresh_tables();
        self.table_notice = Some(
            if ok {
                "Reviewed separate local copy saved; source unchanged."
            } else {
                "Copy source changed or capacity reached; review again."
            }
            .into(),
        );
    }
}
/// Lead hook: append this card inside the saved structured artifact loop in Spaces.
/// Existing CopyPanel::clear navigation/editor hooks also invalidate history reviews.
pub fn history_card(state: &crate::app::State, current: &Record, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant};
    let snapshot = current.clone();
    let mut card = rune::col().gap(8.0).child(
        Button::new("Inspect immutable revision history")
            .disabled(!state.structured_history_allowed())
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut crate::app::State| s.inspect_structured_history(&snapshot))
            .build(k)
            .key(format!("structured-history-{}", current.id)),
    );
    if let Some((chat, selected, rows)) = &state.structured_copy.history {
        if *chat == state.current().id && selected == current {
            card = card.child(rune::text("Exact saved snapshots · maximum 32 revisions per artifact, 64 MiB workspace. Capacity rejects further saves; no automatic pruning. Deleting an artifact deletes its history.").color(k.c.text_muted).wrap());
            for v in rows {
                card = card.child(
                    rune::text(format!(
                        "Revision {} · SHA-256 {}\n{}",
                        v.revision, v.digest, v.raw
                    ))
                    .color(k.c.text_base)
                    .wrap(),
                );
                if v.revision < current.revision {
                    let revision = v.revision;
                    let digest = v.digest.clone();
                    let expected = current.clone();
                    let expected_chat = *chat;
                    card = card.child(
                        Button::new("Review restore to new revision")
                            .on_press(move |s: &mut crate::app::State| {
                                s.review_structured_restore(
                                    expected_chat,
                                    &expected,
                                    revision,
                                    &digest,
                                )
                            })
                            .build(k)
                            .key(format!(
                                "structured-restore-review-{}-{}",
                                current.id, revision
                            )),
                    );
                }
            }
            if let Some(r) = &state.structured_copy.restore_review {
                if r.current == *current && r.chat == *chat {
                    let nonce = r.nonce.clone();
                    card = card.child(rune::text(format!("Restore #{} r{} SHA-256 {} over current r{} as NEW r{}. Five-minute one-use review. Copy and report receipts remain historical; no renewed source attestation.",current.id,r.version.revision,r.version.digest,current.revision,current.revision.saturating_add(1))).color(k.c.text_muted).wrap())
                        .child(Button::new("Confirm reviewed new revision").variant(ButtonVariant::Submit).on_press(move |s: &mut crate::app::State|s.confirm_structured_restore(&nonce)).build(k).key("structured-restore-confirm"));
                }
            }
            card = card.child(
                Button::new("Close history")
                    .on_press(|s: &mut crate::app::State| s.structured_copy.clear())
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
    fn edited(c: &Content) -> Content {
        match c {
            Content::Document(d) => c.replace_block(&d.blocks[0], "Exact edited text").unwrap(),
            Content::Presentation(d) => {
                let mut d = d.clone();
                d.slides[0].speaker_notes = Some("Exact edited notes".into());
                Content::Presentation(d)
            }
        }
    }
    #[test]
    fn legacy_baseline_is_current_only_and_exact() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0); INSERT INTO chats VALUES(10,0); CREATE TABLE local_structured_artifacts(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER,revision INTEGER,content TEXT);").unwrap();
        let raw = Content::starter(false).encode();
        c.execute(
            "INSERT INTO local_structured_artifacts VALUES(1,0,7,?)",
            [&raw],
        )
        .unwrap();
        for _ in 0..2 {
            let tx = c.transaction().unwrap();
            migrate(&tx).unwrap();
            tx.commit().unwrap();
        }
        let current = list(&c, 0).unwrap().remove(0);
        let versions = history(&c, 0, 10, &current).unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].revision, 7);
        assert_eq!(versions[0].raw, raw);
        assert_eq!(versions[0].digest, crate::library::digest(raw.as_bytes()));
        assert!(
            preview_restore(&c, 0, 10, &current, 1, &versions[0].digest, &"a".repeat(32)).is_err()
        );
        let tx = c.transaction().unwrap();
        save(&tx, 0, 10, Some(&current), &edited(&current.content)).unwrap();
        tx.commit().unwrap();
        let current = list(&c, 0).unwrap().remove(0);
        let r =
            preview_restore(&c, 0, 10, &current, 7, &versions[0].digest, &"b".repeat(32)).unwrap();
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r).unwrap();
        tx.commit().unwrap();
        let current = list(&c, 0).unwrap().remove(0);
        let versions = history(&c, 0, 10, &current).unwrap();
        assert_eq!(current.revision, 9);
        assert_eq!(versions[0].raw, raw);
        assert_eq!(
            versions.iter().map(|v| v.revision).collect::<Vec<_>>(),
            vec![9, 8, 7]
        );
    }
    #[test]
    fn restore_exact_history_scope_expiry_stale_and_replay() {
        for deck in [false, true] {
            let mut c = fixture();
            let tx = c.transaction().unwrap();
            save(&tx, 0, 10, None, &Content::starter(deck)).unwrap();
            tx.commit().unwrap();
            let first = list(&c, 0).unwrap().remove(0);
            let prior = history(&c, 0, 10, &first).unwrap().remove(0);
            let tx = c.transaction().unwrap();
            save(&tx, 0, 10, Some(&first), &edited(&first.content)).unwrap();
            tx.commit().unwrap();
            let current = list(&c, 0).unwrap().remove(0);
            assert!(history(&c, 0, 10, &first).is_err());
            assert!(history(&c, 1, 11, &current).is_err());
            assert!(history(&c, 0, 11, &current).is_err());
            assert!(
                preview_restore(&c, 0, 10, &current, 1, &"0".repeat(64), &"a".repeat(32)).is_err()
            );
            let review =
                preview_restore(&c, 0, 10, &current, 1, &prior.digest, &"a".repeat(32)).unwrap();
            let mut expired = review.clone();
            expired.until = std::time::Instant::now();
            let tx = c.transaction().unwrap();
            assert!(restore(&tx, 0, 10, &expired).is_err());
            assert!(restore(&tx, 1, 11, &review).is_err());
            assert!(restore(&tx, 0, 12, &review).is_err());
            tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
                .unwrap();
            assert!(restore(&tx, 0, 10, &review).is_err());
            tx.execute("DELETE FROM archived_conversations", [])
                .unwrap();
            restore(&tx, 0, 10, &review).unwrap();
            assert!(restore(&tx, 0, 10, &review).is_err());
            tx.commit().unwrap();
            let restored = list(&c, 0).unwrap().remove(0);
            assert_eq!(restored.revision, 3);
            assert_eq!(restored.content, first.content);
            let rows = history(&c, 0, 10, &restored).unwrap();
            assert_eq!(rows[0].raw, prior.raw);
            assert_eq!(rows[1].content, current.content);
            assert!(
                preview_restore(&c, 0, 10, &restored, 1, &prior.digest, &review.nonce).is_err()
            );
            let stale =
                preview_restore(&c, 0, 10, &restored, 2, &rows[1].digest, &"b".repeat(32)).unwrap();
            let tx = c.transaction().unwrap();
            save(&tx, 0, 10, Some(&restored), &current.content).unwrap();
            assert!(restore(&tx, 0, 10, &stale).is_err());
            tx.commit().unwrap();
            c.execute(
                "DELETE FROM local_structured_artifacts WHERE id=?",
                [current.id],
            )
            .unwrap();
            assert_eq!(
                c.query_row("SELECT count(*) FROM local_structured_versions", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap(),
                0
            );
            assert_eq!(
                c.query_row("SELECT count(*) FROM local_structured_restores", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap(),
                0
            );
        }
    }
    #[test]
    fn immutable_digest_tampering_and_deleted_content_cleanup() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        save(&tx, 0, 10, None, &Content::starter(false)).unwrap();
        tx.commit().unwrap();
        let current = list(&c, 0).unwrap().remove(0);
        assert!(
            c.execute(
                "UPDATE local_structured_versions SET digest=?",
                ["0".repeat(64)]
            )
            .is_err()
        );
        assert!(
            c.execute("DELETE FROM local_structured_versions", [])
                .is_err()
        );
        // Simulate out-of-band corruption, outside supported service commands.
        c.execute_batch("DROP TRIGGER structured_versions_immutable")
            .unwrap();
        c.execute(
            "UPDATE local_structured_versions SET digest=?",
            ["0".repeat(64)],
        )
        .unwrap();
        assert!(history(&c, 0, 10, &current).is_err());
        c.execute(
            "DELETE FROM local_structured_artifacts WHERE id=?",
            [current.id],
        )
        .unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_structured_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_structured_restores", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
    }
    #[test]
    fn bounded_history_rejects_atomically_without_blocking_deletion() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        save(&tx, 0, 10, None, &Content::starter(false)).unwrap();
        tx.commit().unwrap();
        for _ in 1..HISTORY_LIMIT {
            let current = list(&c, 0).unwrap().remove(0);
            let tx = c.transaction().unwrap();
            save(&tx, 0, 10, Some(&current), &current.content).unwrap();
            tx.commit().unwrap();
        }
        let current = list(&c, 0).unwrap().remove(0);
        let rows = history(&c, 0, 10, &current).unwrap();
        assert_eq!(rows.len(), HISTORY_LIMIT);
        let review = preview_restore(
            &c,
            0,
            10,
            &current,
            1,
            &rows.last().unwrap().digest,
            &"a".repeat(32),
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        assert!(save(&tx, 0, 10, Some(&current), &edited(&current.content)).is_err());
        assert!(restore(&tx, 0, 10, &review).is_err());
        tx.commit().unwrap(); // Even a caller committing after failure cannot leave partial writes.
        assert_eq!(list(&c, 0).unwrap()[0], current);
        assert_eq!(history(&c, 0, 10, &current).unwrap(), rows);
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_structured_restores", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
        c.execute(
            "DELETE FROM local_structured_artifacts WHERE id=?",
            [current.id],
        )
        .unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_structured_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
    }
    #[test]
    fn workspace_byte_capacity_rolls_back_initial_save_and_deletion_frees_capacity() {
        let mut c = fixture();
        let content = Content::starter(false);
        let mut raw = content.encode();
        raw.push_str(&" ".repeat(262144 - raw.len()));
        let digest = crate::library::digest(raw.as_bytes());
        let tx = c.transaction().unwrap();
        // Eight artifacts with 32 maximum-size exact snapshots fill 64 MiB.
        for id in 1..=8 {
            tx.execute("INSERT INTO local_structured_artifacts(id,bot_id,revision,content) VALUES(?,0,32,?)",params![id,raw]).unwrap();
            for revision in 1..=32 {
                tx.execute(
                    "INSERT INTO local_structured_versions VALUES(?,0,?,?,?)",
                    params![id, revision, raw, digest],
                )
                .unwrap();
            }
        }
        assert!(save(&tx, 0, 10, None, &content).is_err());
        assert_eq!(list(&tx, 0).unwrap().len(), 8);
        assert_eq!(
            tx.query_row("SELECT count(*) FROM local_structured_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            256
        );
        tx.execute("DELETE FROM local_structured_artifacts WHERE id=1", [])
            .unwrap();
        save(&tx, 0, 10, None, &content).unwrap();
        assert_eq!(list(&tx, 0).unwrap().len(), 8);
        tx.commit().unwrap();
    }
    #[test]
    fn restored_report_remains_edited_and_shortlist_removal_cleans_history() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        crate::reviewed_local_report::migrate(&tx).unwrap();
        crate::job_shortlist::migrate(&tx).unwrap();
        crate::content_plan::migrate(&tx).unwrap();
        crate::prospect_plan::migrate(&tx).unwrap();
        save(&tx, 0, 10, None, &Content::starter(false)).unwrap();
        let source = list(&tx, 0).unwrap().remove(0);
        let digest = crate::library::digest(source.content.encode().as_bytes());
        tx.execute(
            "INSERT INTO local_reviewed_report_receipts VALUES(?,0,10,'meeting',?,?,'[]',0)",
            params![source.id, digest, digest],
        )
        .unwrap();
        assert!(
            crate::reviewed_local_report::receipts(&tx, 0, &list(&tx, 0).unwrap()).unwrap()[0]
                .original
        );
        save(&tx, 0, 10, Some(&source), &edited(&source.content)).unwrap();
        let current = list(&tx, 0).unwrap().remove(0);
        let version = history(&tx, 0, 10, &current).unwrap().remove(1);
        let review =
            preview_restore(&tx, 0, 10, &current, 1, &version.digest, &"a".repeat(32)).unwrap();
        restore(&tx, 0, 10, &review).unwrap();
        assert!(
            !crate::reviewed_local_report::receipts(&tx, 0, &list(&tx, 0).unwrap()).unwrap()[0]
                .original
        );
        save(&tx, 0, 10, None, &Content::starter(false)).unwrap();
        let shortlist = list(&tx, 0).unwrap().remove(0);
        let digest = crate::library::digest(shortlist.content.encode().as_bytes());
        tx.execute(
            "INSERT INTO local_job_shortlist_receipts VALUES(?,0,10,1,?,'[[1,1,0],[2,1,0]]')",
            params![shortlist.id, digest],
        )
        .unwrap();
        let removal = crate::job_shortlist::removal(&tx, 0, 10, &shortlist).unwrap();
        crate::job_shortlist::remove(&tx, 0, 10, &removal).unwrap();
        assert_eq!(
            tx.query_row(
                "SELECT count(*) FROM local_structured_versions WHERE artifact_id=?",
                [shortlist.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        assert_eq!(list(&tx, 0).unwrap().len(), 1);
        tx.commit().unwrap();
    }
    #[test]
    fn structured_copy_exact_source_replay_and_independent_revision() {
        use crate::{app::State, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-structured-copy-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = state.active_bot_id();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        for deck in [false, true] {
            store
                .save_structured(bot, chat, None, &Content::starter(deck))
                .unwrap();
            let source = store.structured_artifacts(bot).unwrap().remove(0);
            let nonce = crate::native_session_auth::nonce().unwrap();
            let r = preview_copy(
                store.connection(),
                bot,
                chat,
                &source,
                "Reviewed copy",
                &nonce,
            )
            .unwrap();
            assert!(
                preview_copy(store.connection(), bot, chat + 1, &source, "Other", &nonce).is_err()
            );
            assert!(
                preview_copy(
                    store.connection(),
                    bot,
                    chat,
                    &source,
                    source.content.title(),
                    &nonce
                )
                .is_err()
            );
            let id = store
                .intelligence_write(|tx| save_copy(tx, bot, chat, &r))
                .unwrap();
            assert!(
                store
                    .intelligence_write(|tx| save_copy(tx, bot, chat, &r))
                    .is_err()
            );
            let rows = store.structured_artifacts(bot).unwrap();
            assert!(rows.contains(&source));
            let copy = rows.iter().find(|v| v.id == id).unwrap();
            assert_eq!(copy.content, r.content);
            assert_eq!(copy.revision, 1);
            let pending = preview_copy(
                store.connection(),
                bot,
                chat,
                &source,
                "Pending",
                &crate::native_session_auth::nonce().unwrap(),
            )
            .unwrap();
            store
                .save_structured(bot, chat, Some(&source), &source.content)
                .unwrap();
            assert!(
                store
                    .intelligence_write(|tx| save_copy(tx, bot, chat, &pending))
                    .is_err()
            );
            let rows = store.structured_artifacts(bot).unwrap();
            let receipts = copy_receipts(store.connection(), bot, &rows).unwrap();
            let proof = receipts.iter().find(|v| v.artifact == id).unwrap();
            assert!(proof.original && !proof.source_current);
            store
                .save_structured(bot, chat, Some(copy), &copy.content)
                .unwrap();
            let rows = store.structured_artifacts(bot).unwrap();
            let current_copy = rows.iter().find(|v| v.id == id).unwrap();
            let versions = history(store.connection(), bot, chat, current_copy).unwrap();
            assert_eq!(versions.len(), 2);
            assert_eq!(versions[1].content, r.content);
            let review = preview_restore(
                store.connection(),
                bot,
                chat,
                current_copy,
                1,
                &versions[1].digest,
                &crate::native_session_auth::nonce().unwrap(),
            )
            .unwrap();
            store
                .intelligence_write(|tx| restore(tx, bot, chat, &review))
                .unwrap();
            let rows = store.structured_artifacts(bot).unwrap();
            assert_eq!(rows.iter().find(|v| v.id == source.id).unwrap().revision, 2);
            assert_eq!(rows.iter().find(|v| v.id == id).unwrap().revision, 3);
            assert!(
                !copy_receipts(store.connection(), bot, &rows)
                    .unwrap()
                    .iter()
                    .find(|v| v.artifact == id)
                    .unwrap()
                    .original
            );
        }
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(
            copy_receipts(
                store.connection(),
                bot,
                &store.structured_artifacts(bot).unwrap()
            )
            .unwrap()
            .len(),
            2
        );
        for current in store.structured_artifacts(bot).unwrap() {
            let versions = history(store.connection(), bot, chat, &current).unwrap();
            assert_eq!(versions.len() as i64, current.revision);
            assert_eq!(versions[0].content, current.content);
        }
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn native_structure_edits_validate_and_preserve_unrelated_content() {
        let d = Content::starter(false);
        let next = d
            .edit_structure(StructureEdit::AddBlock(blocks::BlockKind::Paragraph))
            .unwrap();
        let moved = next
            .edit_structure(StructureEdit::MoveBlock(2, true))
            .unwrap();
        let Content::Document(doc) = &moved else {
            panic!()
        };
        assert_eq!(doc.blocks[0].id, 2);
        assert_eq!(doc.blocks[1].id, 1);
        assert_eq!(
            moved.edit_structure(StructureEdit::RemoveBlock(2)).unwrap(),
            d
        );
        let deck = Content::starter(true);
        assert!(deck.edit_structure(StructureEdit::RemoveSlide(1)).is_err());
        let added = deck.edit_structure(StructureEdit::AddSlide).unwrap();
        assert_eq!(
            added.edit_structure(StructureEdit::RemoveSlide(2)).unwrap(),
            deck
        );
    }
    #[test]
    fn structured_revision_and_scope() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let d = Content::starter(false);
        assert_eq!(Content::parse(&d.encode()).unwrap(), d);
        save(&tx, 0, 10, None, &d).unwrap();
        let old = list(&tx, 0).unwrap().remove(0);
        assert!(list(&tx, 1).unwrap().is_empty());
        assert!(save(&tx, 1, 11, Some(&old), &d).is_err());
        let Content::Document(doc) = &d else { panic!() };
        let next = d.replace_block(&doc.blocks[0], "Revised").unwrap();
        save(&tx, 0, 10, Some(&old), &next).unwrap();
        assert!(save(&tx, 0, 10, Some(&old), &d).is_err());
        assert!(
            save(
                &tx,
                0,
                10,
                Some(&list(&tx, 0).unwrap()[0]),
                &Content::starter(true)
            )
            .is_err()
        );
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0].content, next);
    }
}
