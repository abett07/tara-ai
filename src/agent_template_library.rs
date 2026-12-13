//! Agent-owned immutable reviewed template revisions. Data, never authority.
use crate::agent_builder::Draft;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub id: i64,
    pub owner: i64,
    pub revision: i64,
    pub draft: Draft,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_agent_templates(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0)); CREATE TABLE IF NOT EXISTS local_agent_template_versions(template_id INTEGER NOT NULL REFERENCES local_agent_templates(id),revision INTEGER NOT NULL CHECK(revision>0),body TEXT NOT NULL CHECK(length(body)<=32768),PRIMARY KEY(template_id,revision)); CREATE TABLE IF NOT EXISTS local_agent_template_shares(copy_id INTEGER PRIMARY KEY REFERENCES local_agent_templates(id),source_id INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_owner INTEGER NOT NULL,source_chat INTEGER NOT NULL,recipient_owner INTEGER NOT NULL,recipient_chat INTEGER NOT NULL,digest TEXT NOT NULL CHECK(length(digest)=64),UNIQUE(source_id,source_revision,recipient_owner));")?;
    migrate_restoration(tx)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_agent_template_share_retirements(copy_id INTEGER PRIMARY KEY REFERENCES local_agent_template_shares(copy_id),source_owner INTEGER NOT NULL,review_chat INTEGER NOT NULL,nonce TEXT NOT NULL UNIQUE,issued INTEGER NOT NULL,recorded INTEGER NOT NULL,evidence TEXT NOT NULL CHECK(length(evidence)<=8192),digest TEXT NOT NULL CHECK(length(digest)=64));
    CREATE TRIGGER IF NOT EXISTS template_share_retirement_no_update BEFORE UPDATE ON local_agent_template_share_retirements BEGIN SELECT RAISE(ABORT,'immutable provenance retirement'); END;
    CREATE TRIGGER IF NOT EXISTS template_share_retirement_no_delete BEFORE DELETE ON local_agent_template_share_retirements BEGIN SELECT RAISE(ABORT,'immutable provenance retirement'); END;")
}
// A complete bounded chain is required, including the declared head and
// every earlier revision. Stored bodies must be canonical portable drafts.
fn chain(c: &Connection, owner: i64, id: i64) -> rusqlite::Result<Vec<Revision>> {
    let head: i64 = c.query_row(
        "SELECT revision FROM local_agent_templates WHERE id=? AND bot_id=?",
        params![id, owner],
        |r| r.get(0),
    )?;
    if id <= 0 || owner < 0 || !(1..=256).contains(&head) {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT revision,body FROM local_agent_template_versions WHERE template_id=? ORDER BY revision DESC LIMIT 257")?;
    let rows = q
        .query_map([id], |r| {
            let revision = r.get(0)?;
            let body: String = r.get(1)?;
            let draft = Draft::decode(body.as_bytes()).map_err(|_| invalid())?;
            if draft.encode().map_err(|_| invalid())? != body {
                return Err(invalid());
            }
            Ok(Revision {
                id,
                owner,
                revision,
                draft,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() != head as usize
        || rows
            .iter()
            .enumerate()
            .any(|(i, r)| r.revision != head - i as i64)
        || rows.windows(2).any(|w| w[0].draft == w[1].draft)
    {
        return Err(invalid());
    }
    Ok(rows)
}
fn raw_versions(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Revision>> {
    if owner < 0 {
        return Err(invalid());
    }
    let mut q =
        c.prepare("SELECT id FROM local_agent_templates WHERE bot_id=? ORDER BY id DESC LIMIT 33")?;
    let ids = q
        .query_map([owner], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > 32 {
        return Err(invalid());
    }
    let mut rows = Vec::new();
    for id in ids {
        rows.extend(chain(c, owner, id)?);
        if rows.len() > 256 {
            return Err(invalid());
        }
    }
    Ok(rows)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Origin {
    copy: i64,
    source: i64,
    revision: i64,
    owner: i64,
    source_chat: i64,
    recipient: i64,
    recipient_chat: i64,
    digest: String,
}
fn origin(c: &Connection, id: i64) -> rusqlite::Result<Option<Origin>> {
    use rusqlite::OptionalExtension;
    c.query_row("SELECT copy_id,source_id,source_revision,source_owner,source_chat,recipient_owner,recipient_chat,digest FROM local_agent_template_shares WHERE copy_id=?",[id],|r|Ok(Origin{copy:r.get(0)?,source:r.get(1)?,revision:r.get(2)?,owner:r.get(3)?,source_chat:r.get(4)?,recipient:r.get(5)?,recipient_chat:r.get(6)?,digest:r.get(7)?})).optional()
}
fn historical_chat(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    // Archive is not deletion; preserve valid historical ownership.
    crate::runs::owner_exists(c, bot, chat)
}
fn validate_origin(
    c: &Connection,
    mut owner: i64,
    mut id: i64,
    mut first: Draft,
) -> rusqlite::Result<Option<Origin>> {
    let mut direct = None;
    for _ in 0..=32 {
        let Some(o) = origin(c, id)? else {
            return Ok(direct);
        };
        if o.copy != id
            || o.recipient != owner
            || o.owner == owner
            || o.source <= 0
            || o.source >= id
            || o.revision <= 0
            || !historical_chat(c, o.owner, o.source_chat)?
            || !historical_chat(c, o.recipient, o.recipient_chat)?
        {
            return Err(invalid());
        }
        let source = chain(c, o.owner, o.source)?;
        let exact = source
            .iter()
            .find(|v| v.revision == o.revision)
            .ok_or_else(invalid)?;
        if exact.draft != first
            || crate::library::digest(exact.draft.encode().map_err(|_| invalid())?.as_bytes())
                != o.digest
        {
            return Err(invalid());
        }
        if direct.is_none() {
            direct = Some(o.clone());
        }
        owner = o.owner;
        id = o.source;
        first = source.last().ok_or_else(invalid)?.draft.clone();
    }
    Err(invalid())
}
fn checked_inventory(
    c: &Connection,
    owner: i64,
) -> rusqlite::Result<(Vec<Revision>, Vec<Provenance>)> {
    let rows = raw_versions(c, owner)?;
    let mut q = c.prepare(
        "SELECT copy_id FROM local_agent_template_shares WHERE recipient_owner=? LIMIT 33",
    )?;
    let ids = q
        .query_map([owner], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > 32
        || ids
            .iter()
            .any(|id| !rows.iter().any(|v| v.id == *id && v.revision == 1))
    {
        return Err(invalid());
    }
    let mut provenance = Vec::new();
    for v in rows.iter().filter(|r| r.revision == 1) {
        if let Some(o) = validate_origin(c, owner, v.id, v.draft.clone())? {
            provenance.push(Provenance {
                copy: v.id,
                source: o.source,
                revision: o.revision,
                owner: o.owner,
                original: true,
            });
        }
    }
    Ok((rows, provenance))
}
pub fn versions(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Revision>> {
    Ok(checked_inventory(c, owner)?.0)
}
pub fn save(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: Option<&Revision>,
    draft: &Draft,
) -> rusqlite::Result<Revision> {
    if !crate::runs::owner_exists(tx, owner, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let raw = draft.encode().map_err(|_| invalid())?;
    let rows = versions(tx, owner)?;
    if rows.len() >= 256 {
        return Err(invalid());
    }
    let (id, revision) = if let Some(old) = expected {
        if old.owner != owner
            || !rows.contains(old)
            || rows
                .iter()
                .any(|r| r.id == old.id && r.revision > old.revision)
        {
            return Err(invalid());
        }
        if old.draft == *draft {
            return Err(invalid());
        }
        let next = old.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute(
            "UPDATE local_agent_templates SET revision=? WHERE id=? AND bot_id=? AND revision=?",
            params![next, old.id, owner, old.revision],
        )? != 1
        {
            return Err(invalid());
        }
        (old.id, next)
    } else {
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM local_agent_templates WHERE bot_id=?",
            [owner],
            |r| r.get(0),
        )?;
        if count >= 32 {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_agent_templates(bot_id,revision) VALUES(?,1)",
            [owner],
        )?;
        (tx.last_insert_rowid(), 1)
    };
    tx.execute(
        "INSERT INTO local_agent_template_versions VALUES(?,?,?)",
        params![id, revision, raw],
    )?;
    Ok(Revision {
        id,
        owner,
        revision,
        draft: draft.clone(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub source: Revision,
    pub source_chat: i64,
    pub recipient: i64,
    pub recipient_chat: i64,
    pub digest: String,
}
fn eligible_chat(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
pub fn preview_share(
    c: &Connection,
    owner: i64,
    chat: i64,
    source: &Revision,
    recipient: i64,
    recipient_chat: i64,
) -> rusqlite::Result<Share> {
    if owner != source.owner
        || owner == recipient
        || !eligible_chat(c, owner, chat)?
        || !eligible_chat(c, recipient, recipient_chat)?
        || !versions(c, owner)?.contains(source)
    {
        return Err(invalid());
    }
    if c.query_row("SELECT EXISTS(SELECT 1 FROM local_agent_template_shares WHERE source_id=? AND source_revision=? AND recipient_owner=?)",params![source.id,source.revision,recipient],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    Ok(Share {
        source: source.clone(),
        source_chat: chat,
        recipient,
        recipient_chat,
        digest: crate::library::digest(source.draft.encode().map_err(|_| invalid())?.as_bytes()),
    })
}
pub fn share(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: &Share,
) -> rusqlite::Result<Revision> {
    if preview_share(
        tx,
        owner,
        chat,
        &expected.source,
        expected.recipient,
        expected.recipient_chat,
    )? != *expected
    {
        return Err(invalid());
    }
    // Validate resulting ancestry after insertion within this transaction.
    let copy = save(
        tx,
        expected.recipient,
        expected.recipient_chat,
        None,
        &expected.source.draft,
    )?;
    tx.execute(
        "INSERT INTO local_agent_template_shares VALUES(?,?,?,?,?,?,?,?)",
        params![
            copy.id,
            expected.source.id,
            expected.source.revision,
            owner,
            chat,
            expected.recipient,
            expected.recipient_chat,
            expected.digest
        ],
    )?;
    if !versions(tx, copy.owner)?.contains(&copy) {
        return Err(invalid());
    }
    Ok(copy)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provenance {
    pub copy: i64,
    pub source: i64,
    pub revision: i64,
    pub owner: i64,
    pub original: bool,
}
pub fn provenance(
    c: &Connection,
    owner: i64,
    rows: &[Revision],
) -> rusqlite::Result<Vec<Provenance>> {
    let (current, provenance) = checked_inventory(c, owner)?;
    if current != rows {
        return Err(invalid());
    }
    Ok(provenance)
}

/// Source-side archival label only. A completed copy is not an outstanding grant.
pub fn retirement_ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.prepare("SELECT copy_id,source_owner,review_chat,nonce,issued,recorded,evidence,digest FROM local_agent_template_share_retirements LIMIT 0").is_ok()&&c.query_row("SELECT count(*)=2 FROM sqlite_master WHERE type='trigger' AND name IN ('template_share_retirement_no_update','template_share_retirement_no_delete')",[],|r|r.get::<_,bool>(0))?)
}
const RETIRE_OWNER_CAP: usize = 128;
const RETIRE_GLOBAL_CAP: usize = 16384;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareRetirementEvidence {
    pub copy: i64,
    pub source: i64,
    pub source_revision: i64,
    pub owner: i64,
    pub source_chat: i64,
    pub recipient: i64,
    pub recipient_chat: i64,
    pub share_digest: String,
    pub source_head: i64,
    pub copy_revision: i64,
    pub source_chain_digest: String,
    pub original_copy_digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRetirementReceipt {
    pub evidence: ShareRetirementEvidence,
    pub review_chat: i64,
    pub recorded: u64,
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingShare {
    pub evidence: ShareRetirementEvidence,
    pub retirement: Option<ShareRetirementReceipt>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRetirementReview {
    pub evidence: ShareRetirementEvidence,
    pub chat: i64,
    pub nonce: String,
    issued: u64,
    expires: u64,
}
fn encoded_digest<T: Serialize>(v: &T) -> rusqlite::Result<String> {
    Ok(crate::library::digest(
        &serde_json::to_vec(v).map_err(|_| invalid())?,
    ))
}
fn outgoing_evidence(
    c: &Connection,
    owner: i64,
    copy: i64,
) -> rusqlite::Result<ShareRetirementEvidence> {
    let o = origin(c, copy)?.ok_or_else(invalid)?;
    if o.owner != owner {
        return Err(invalid());
    }
    let source = chain(c, owner, o.source)?;
    let recipient = chain(c, o.recipient, o.copy)?;
    let first = recipient.last().ok_or_else(invalid)?;
    if validate_origin(c, o.recipient, o.copy, first.draft.clone())? != Some(o.clone()) {
        return Err(invalid());
    }
    // Also validate the source's own provenance chain. Never render recipient-private draft content.
    validate_origin(
        c,
        owner,
        o.source,
        source.last().ok_or_else(invalid)?.draft.clone(),
    )?;
    Ok(ShareRetirementEvidence {
        copy: o.copy,
        source: o.source,
        source_revision: o.revision,
        owner: o.owner,
        source_chat: o.source_chat,
        recipient: o.recipient,
        recipient_chat: o.recipient_chat,
        share_digest: o.digest,
        source_head: source.first().ok_or_else(invalid)?.revision,
        copy_revision: first.revision,
        source_chain_digest: encoded_digest(&source)?,
        original_copy_digest: encoded_digest(first)?,
    })
}
fn digest_valid(d: &str) -> bool {
    d.len() == 64
        && d.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn recorded_retirement(
    c: &Connection,
    owner: i64,
    copy: i64,
    current: &ShareRetirementEvidence,
) -> rusqlite::Result<Option<ShareRetirementReceipt>> {
    use rusqlite::OptionalExtension;
    let row:Option<(i64,u64,u64,String,String,String)>=c.query_row("SELECT review_chat,issued,recorded,evidence,digest,nonce FROM local_agent_template_share_retirements WHERE copy_id=? AND source_owner=?",params![copy,owner],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
    let Some((chat, issued, recorded, raw, digest, nonce)) = row else {
        return Ok(None);
    };
    if recorded < issued
        || recorded - issued >= 300
        || nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || raw.len() > 8192
        || crate::library::digest(raw.as_bytes()) != digest
        || !historical_chat(c, owner, chat)?
    {
        return Err(invalid());
    }
    let e: ShareRetirementEvidence = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if e.copy != current.copy
        || e.source != current.source
        || e.source_revision != current.source_revision
        || e.owner != current.owner
        || e.source_chat != current.source_chat
        || e.recipient != current.recipient
        || e.recipient_chat != current.recipient_chat
        || e.share_digest != current.share_digest
        || e.source_head < e.source_revision
        || e.source_head > current.source_head
        || e.copy_revision != 1
        || current.copy_revision != 1
        || !digest_valid(&e.source_chain_digest)
        || !digest_valid(&e.original_copy_digest)
    {
        return Err(invalid());
    }
    // Recompute the exact historical prefixes, so later append-only edits preserve the recorded label.
    let source = chain(c, owner, e.source)?
        .into_iter()
        .filter(|r| r.revision <= e.source_head)
        .collect::<Vec<_>>();
    let recipient = chain(c, e.recipient, e.copy)?;
    if encoded_digest(&source)? != e.source_chain_digest
        || encoded_digest(recipient.last().ok_or_else(invalid)?)? != e.original_copy_digest
    {
        return Err(invalid());
    }
    Ok(Some(ShareRetirementReceipt {
        evidence: e,
        review_chat: chat,
        recorded,
        digest,
    }))
}
pub fn outgoing_shares(
    c: &Connection,
    owner: i64,
    chat: i64,
) -> rusqlite::Result<Vec<OutgoingShare>> {
    if !eligible_chat(c, owner, chat)? || !retirement_ready(c)? {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT copy_id FROM local_agent_template_shares WHERE source_owner=? ORDER BY copy_id DESC LIMIT 129")?;
    let ids = q
        .query_map([owner], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > RETIRE_OWNER_CAP {
        return Err(invalid());
    }
    let mut out = vec![];
    for copy in ids {
        let e = outgoing_evidence(c, owner, copy)?;
        let retirement = recorded_retirement(c, owner, copy, &e)?;
        out.push(OutgoingShare {
            evidence: e,
            retirement,
        });
    }
    Ok(out)
}
pub fn preview_retire_share(
    c: &Connection,
    owner: i64,
    chat: i64,
    expected: &OutgoingShare,
    now: u64,
) -> rusqlite::Result<ShareRetirementReview> {
    if !eligible_chat(c, owner, chat)?
        || !retirement_ready(c)?
        || expected.retirement.is_some()
        || expected.evidence.owner != owner
    {
        return Err(invalid());
    }
    let fresh = outgoing_evidence(c, owner, expected.evidence.copy)?;
    if fresh != expected.evidence
        || recorded_retirement(c, owner, fresh.copy, &fresh)?.is_some()
        || c.query_row(
            "SELECT count(*) FROM local_agent_template_share_retirements WHERE source_owner=?",
            [owner],
            |r| r.get::<_, usize>(0),
        )? >= RETIRE_OWNER_CAP
        || c.query_row(
            "SELECT count(*) FROM local_agent_template_share_retirements",
            [],
            |r| r.get::<_, usize>(0),
        )? >= RETIRE_GLOBAL_CAP
    {
        return Err(invalid());
    }
    Ok(ShareRetirementReview {
        evidence: fresh,
        chat,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: now,
        expires: now.checked_add(300).ok_or_else(invalid)?,
    })
}
pub fn confirm_retire_share(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &ShareRetirementReview,
    nonce: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if r.chat != chat
        || r.evidence.owner != owner
        || r.nonce != nonce
        || now < r.issued
        || now >= r.expires
        || r.expires - r.issued != 300
    {
        return Err(invalid());
    }
    let fresh = preview_retire_share(
        tx,
        owner,
        chat,
        &OutgoingShare {
            evidence: r.evidence.clone(),
            retirement: None,
        },
        r.issued,
    )?;
    if fresh.evidence != r.evidence {
        return Err(invalid());
    }
    let raw = serde_json::to_string(&r.evidence).map_err(|_| invalid())?;
    if raw.len() > 8192 {
        return Err(invalid());
    }
    // No source, recipient, version, share or grant write. This is a single immutable annotation.
    if tx.execute(
        "INSERT INTO local_agent_template_share_retirements VALUES(?,?,?,?,?,?,?,?)",
        params![
            r.evidence.copy,
            owner,
            chat,
            nonce,
            r.issued,
            now,
            raw,
            crate::library::digest(raw.as_bytes())
        ],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
// C110-E / SR-023/031/087/234/247. Lead integration contract:
// - Include restoration_ready(connection) in Store's migration fast-path gate.
//   migrate() adds empty tables only: existing revisions are never backfilled.
// - Panel holds Option<(RestoreReview, Instant)> and the builder instance. In the
//   existing library history, select an exact Revision, checkpoint, and call
//   review_restore in intelligence_write. Render selected/current portable JSON,
//   digests, owner/chat, ancestry and the inert-data notice before confirmation.
// - Take the review once; check dialog, instance, active owner/current chat,
//   unchanged selection and a foreground 300-second monotonic deadline. Then
//   checkpoint, require backend_snapshot_ready, and call restore in
//   intelligence_write. Clear review on edit/navigation/close/error; refresh the
//   library on success. Never route this through import, creation or sharing.
// - restore_history supplies durable contextual lineage. Reopen may inspect
//   receipts, but must not automatically resume a foreground confirmation.
//   Load it alongside versions/provenance on library refresh and clear all
//   displayed verified history if either read fails. No synthetic backfill.
const RESTORE_LIMIT: i64 = 1024;
const REVIEW_BYTES: usize = 131_072;

fn migrate_restoration(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS local_agent_template_restore_reviews(
          nonce TEXT PRIMARY KEY CHECK(length(nonce)=32),
          owner INTEGER NOT NULL, chat INTEGER NOT NULL,
          record TEXT NOT NULL CHECK(length(CAST(record AS BLOB))<=131072),
          digest TEXT NOT NULL CHECK(length(digest)=64),
          issued INTEGER NOT NULL, expires INTEGER NOT NULL CHECK(expires=issued+300),
          used INTEGER NOT NULL DEFAULT 0 CHECK(used IN (0,1)));
         CREATE TABLE IF NOT EXISTS local_agent_template_restores(
          template_id INTEGER NOT NULL, revision INTEGER NOT NULL,
          owner INTEGER NOT NULL, chat INTEGER NOT NULL,
          selected_revision INTEGER NOT NULL, replaced_revision INTEGER NOT NULL,
          nonce TEXT NOT NULL UNIQUE REFERENCES local_agent_template_restore_reviews(nonce),
          confirmed INTEGER NOT NULL,
          PRIMARY KEY(template_id,revision),
          UNIQUE(template_id,selected_revision,replaced_revision),
          CHECK(selected_revision>0 AND selected_revision<replaced_revision),
          CHECK(revision=replaced_revision+1),
          FOREIGN KEY(template_id,revision) REFERENCES local_agent_template_versions(template_id,revision));
         CREATE TRIGGER IF NOT EXISTS template_restore_reviews_immutable
          BEFORE UPDATE OF nonce,owner,chat,record,digest,issued,expires ON local_agent_template_restore_reviews
          BEGIN SELECT RAISE(ABORT,'immutable template review'); END;
         CREATE TRIGGER IF NOT EXISTS template_restore_reviews_one_use
          BEFORE UPDATE OF used ON local_agent_template_restore_reviews
          WHEN OLD.used<>0 OR NEW.used<>1
          BEGIN SELECT RAISE(ABORT,'consumed template review'); END;
         CREATE TRIGGER IF NOT EXISTS template_restore_reviews_no_delete
          BEFORE DELETE ON local_agent_template_restore_reviews
          BEGIN SELECT RAISE(ABORT,'retained template review'); END;
         CREATE TRIGGER IF NOT EXISTS template_restores_immutable
          BEFORE UPDATE ON local_agent_template_restores
          BEGIN SELECT RAISE(ABORT,'immutable template restoration'); END;
         CREATE TRIGGER IF NOT EXISTS template_restores_no_delete
          BEFORE DELETE ON local_agent_template_restores
          BEGIN SELECT RAISE(ABORT,'retained template restoration'); END;",
    )
}

/// Add to the lead-owned Store readiness gate, including existing v11 stores.
/// Table presence alone cannot establish readiness of an additive migration.
pub fn restoration_ready(c: &Connection) -> bool {
    [
        "SELECT nonce,owner,chat,record,digest,issued,expires,used FROM local_agent_template_restore_reviews LIMIT 0",
        "SELECT template_id,revision,owner,chat,selected_revision,replaced_revision,nonce,confirmed FROM local_agent_template_restores LIMIT 0",
    ].iter().all(|sql| c.prepare(sql).is_ok())
        && c.query_row("SELECT count(*)=5 FROM sqlite_master WHERE type='trigger' AND name IN ('template_restore_reviews_immutable','template_restore_reviews_one_use','template_restore_reviews_no_delete','template_restores_immutable','template_restores_no_delete')", [], |r| r.get::<_,bool>(0)).unwrap_or(false)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OriginBinding {
    origin: Origin,
    // Includes the ancestor's head and every canonical historical body. Even
    // a legitimate source edit after review requires a new review.
    chain_digest: String,
    head: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreReview {
    pub selected: Revision,
    pub current: Revision,
    pub selected_portable: String,
    pub current_portable: String,
    pub selected_digest: String,
    pub current_digest: String,
    pub chat: i64,
    pub nonce: String,
    pub issued: i64,
    pub expires: i64,
    chain_digest: String,
    origins: Vec<OriginBinding>,
}
impl RestoreReview {
    /// Exact bound review, including receipt chat IDs/digests and ancestor heads,
    /// for an expandable native history detail. Display with character wrapping.
    pub fn exact_review_json(&self) -> rusqlite::Result<String> {
        encoded(self)
    }
    /// Exact local share receipts, nearest source first. Original copy origin
    /// remains revision one even when restoring a later edited descendant.
    pub fn sharing_provenance(&self) -> Vec<Provenance> {
        self.origins
            .iter()
            .enumerate()
            .map(|(i, b)| Provenance {
                copy: b.origin.copy,
                source: b.origin.source,
                revision: b.origin.revision,
                owner: b.origin.owner,
                original: if i == 0 {
                    self.selected.revision == 1
                } else {
                    self.origins[i - 1].origin.revision == 1
                },
            })
            .collect()
    }
}

fn encoded<T: Serialize>(value: &T) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|_| invalid())
}
fn chain_digest(rows: &[Revision]) -> rusqlite::Result<String> {
    Ok(crate::library::digest(encoded(&rows)?.as_bytes()))
}
fn restore_snapshot(
    c: &Connection,
    owner: i64,
    chat: i64,
    selected: &Revision,
) -> rusqlite::Result<RestoreReview> {
    if owner != selected.owner || !eligible_chat(c, owner, chat)? {
        return Err(invalid());
    }
    let inventory = versions(c, owner)?;
    if inventory.len() >= 256 || !inventory.contains(selected) {
        return Err(invalid());
    }
    let rows = chain(c, owner, selected.id)?;
    let current = rows.first().ok_or_else(invalid)?.clone();
    if selected.revision >= current.revision || selected.draft == current.draft {
        return Err(invalid());
    }
    let mut origins = Vec::new();
    let mut id = selected.id;
    while let Some(o) = origin(c, id)? {
        if origins.len() >= 32 {
            return Err(invalid());
        }
        let source = chain(c, o.owner, o.source)?;
        id = o.source;
        let head = source.first().ok_or_else(invalid)?.revision;
        origins.push(OriginBinding {
            origin: o,
            chain_digest: chain_digest(&source)?,
            head,
        });
    }
    let selected_portable = selected.draft.encode().map_err(|_| invalid())?;
    let current_portable = current.draft.encode().map_err(|_| invalid())?;
    Ok(RestoreReview {
        selected: selected.clone(),
        current,
        chat,
        selected_digest: crate::library::digest(selected_portable.as_bytes()),
        current_digest: crate::library::digest(current_portable.as_bytes()),
        selected_portable,
        current_portable,
        nonce: String::new(),
        issued: 0,
        expires: 0,
        chain_digest: chain_digest(&rows)?,
        origins,
    })
}

/// Persist an exact review only; no version or authority changes. Bounded,
/// retained reviews fail closed at capacity, with no silent evidence pruning.
pub fn review_restore(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    selected: &Revision,
) -> rusqlite::Result<RestoreReview> {
    if !restoration_ready(tx) {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM local_agent_template_restore_reviews WHERE owner=?",
        [owner],
        |r| r.get(0),
    )?;
    if count >= RESTORE_LIMIT {
        return Err(invalid());
    }
    // Validate existing durable lineage before offering another transition.
    restore_history(tx, owner)?;
    let mut review = restore_snapshot(tx, owner, chat, selected)?;
    review.nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    review.issued = crate::runs::unix_now() as i64;
    review.expires = review.issued.checked_add(300).ok_or_else(invalid)?;
    let raw = encoded(&review)?;
    if raw.len() > REVIEW_BYTES {
        return Err(invalid());
    }
    if tx.execute("INSERT INTO local_agent_template_restore_reviews(nonce,owner,chat,record,digest,issued,expires) VALUES(?,?,?,?,?,?,?)",
        params![review.nonce,owner,chat,raw,crate::library::digest(raw.as_bytes()),review.issued,review.expires])? != 1 {
        return Err(invalid());
    }
    Ok(review)
}

/// Exact confirmation appends selected data under current+1 on the SAME
/// template. Its savepoint prevents a caller that catches Err and commits its
/// outer transaction from retaining a head change or consumed nonce alone.
pub fn restore(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &RestoreReview,
) -> rusqlite::Result<Revision> {
    restore_at(tx, owner, chat, review, crate::runs::unix_now() as i64)
}
fn restore_at(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &RestoreReview,
    now: i64,
) -> rusqlite::Result<Revision> {
    if !restoration_ready(tx)
        || review.chat != chat
        || review.selected.owner != owner
        || now < review.issued
        || now >= review.expires
        || review.expires.checked_sub(review.issued) != Some(300)
    {
        return Err(invalid());
    }
    let raw = encoded(review)?;
    if raw.len() > REVIEW_BYTES {
        return Err(invalid());
    }
    let matches: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM local_agent_template_restore_reviews WHERE nonce=? AND owner=? AND chat=? AND record=? AND digest=? AND issued=? AND expires=? AND used=0)",
        params![review.nonce,owner,chat,raw,crate::library::digest(raw.as_bytes()),review.issued,review.expires], |r|r.get(0))?;
    if !matches {
        return Err(invalid());
    }
    restore_history(tx, owner)?;
    let mut fresh = restore_snapshot(tx, owner, chat, &review.selected)?;
    fresh.nonce.clone_from(&review.nonce);
    fresh.issued = review.issued;
    fresh.expires = review.expires;
    if fresh != *review {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT exact_template_restore")?;
    let result = (|| {
        let saved = save(
            tx,
            owner,
            chat,
            Some(&review.current),
            &review.selected.draft,
        )?;
        if tx.execute(
            "UPDATE local_agent_template_restore_reviews SET used=1 WHERE nonce=? AND used=0",
            [&review.nonce],
        )? != 1
        {
            return Err(invalid());
        }
        if tx.execute(
            "INSERT INTO local_agent_template_restores VALUES(?,?,?,?,?,?,?,?)",
            params![
                saved.id,
                saved.revision,
                owner,
                chat,
                review.selected.revision,
                review.current.revision,
                review.nonce,
                now
            ],
        )? != 1
        {
            return Err(invalid());
        }
        if !restore_history(tx, owner)?
            .iter()
            .any(|r| r.restored == saved && r.review == *review)
        {
            return Err(invalid());
        }
        Ok(saved)
    })();
    match result {
        Ok(saved) => {
            tx.execute_batch("RELEASE exact_template_restore")?;
            Ok(saved)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO exact_template_restore; RELEASE exact_template_restore")?;
            Err(e)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restoration {
    pub review: RestoreReview,
    pub restored: Revision,
    pub confirmed: i64,
}

/// Validated historical evidence, never an authorization to repeat a restore.
/// Later source edits do not rewrite the recorded review; normal inventory
/// provenance validation still requires intact original source/copy evidence.
pub fn restore_history(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Restoration>> {
    if !restoration_ready(c) {
        return Err(invalid());
    }
    let inventory = versions(c, owner)?;
    let mut q = c.prepare("SELECT s.template_id,s.revision,s.chat,s.selected_revision,s.replaced_revision,s.nonce,s.confirmed,r.record,r.digest,r.used,r.owner,r.chat,r.issued,r.expires FROM local_agent_template_restores s JOIN local_agent_template_restore_reviews r ON r.nonce=s.nonce WHERE s.owner=? ORDER BY s.template_id DESC,s.revision DESC LIMIT 257")?;
    let rows = q
        .query_map([owner], |r| {
            let raw: String = r.get(7)?;
            if raw.len() > REVIEW_BYTES {
                return Err(invalid());
            }
            let review: RestoreReview = serde_json::from_str(&raw).map_err(|_| invalid())?;
            let id: i64 = r.get(0)?;
            let revision: i64 = r.get(1)?;
            let confirmed: i64 = r.get(6)?;
            let restored = inventory
                .iter()
                .find(|v| v.id == id && v.revision == revision)
                .ok_or_else(invalid)?
                .clone();
            let prefix = inventory
                .iter()
                .filter(|v| v.id == id && v.revision <= review.current.revision)
                .cloned()
                .collect::<Vec<_>>();
            if encoded(&review)? != raw
                || crate::library::digest(raw.as_bytes()) != r.get::<_, String>(8)?
                || r.get::<_, i64>(9)? != 1
                || r.get::<_, i64>(10)? != owner
                || review.chat != r.get::<_, i64>(11)?
                || review.chat != r.get::<_, i64>(2)?
                || !historical_chat(c, owner, review.chat)?
                || review.issued != r.get::<_, i64>(12)?
                || review.expires != r.get::<_, i64>(13)?
                || review.expires.checked_sub(review.issued) != Some(300)
                || confirmed < review.issued
                || confirmed >= review.expires
                || review.nonce != r.get::<_, String>(5)?
                || review.nonce.len() != 32
                || !review
                    .nonce
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || review.selected.owner != owner
                || review.current.owner != owner
                || review.selected.id != id
                || review.current.id != id
                || review.selected.revision != r.get::<_, i64>(3)?
                || review.current.revision != r.get::<_, i64>(4)?
                || review.selected.revision >= review.current.revision
                || review.current.revision.checked_add(1) != Some(revision)
                || !inventory.contains(&review.selected)
                || !inventory.contains(&review.current)
                || restored.draft != review.selected.draft
                || restored.draft == review.current.draft
                || review.selected.draft.encode().map_err(|_| invalid())?
                    != review.selected_portable
                || review.current.draft.encode().map_err(|_| invalid())? != review.current_portable
                || crate::library::digest(review.selected_portable.as_bytes())
                    != review.selected_digest
                || crate::library::digest(review.current_portable.as_bytes())
                    != review.current_digest
                || chain_digest(&prefix)? != review.chain_digest
            {
                return Err(invalid());
            }
            let mut ancestor = id;
            if review.origins.len() > 32 {
                return Err(invalid());
            }
            for binding in &review.origins {
                if origin(c, ancestor)?.as_ref() != Some(&binding.origin) {
                    return Err(invalid());
                }
                let source = chain(c, binding.origin.owner, binding.origin.source)?;
                let prefix = source
                    .into_iter()
                    .filter(|v| v.revision <= binding.head)
                    .collect::<Vec<_>>();
                if binding.head < 1
                    || prefix.len() != binding.head as usize
                    || chain_digest(&prefix)? != binding.chain_digest
                {
                    return Err(invalid());
                }
                ancestor = binding.origin.source;
            }
            if origin(c, ancestor)?.is_some() {
                return Err(invalid());
            }
            Ok(Restoration {
                review,
                restored,
                confirmed,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 256 {
        return Err(invalid());
    }
    // An orphaned used review/receipt is corrupt, rather than absent history.
    let used: i64 = c.query_row(
        "SELECT count(*) FROM local_agent_template_restore_reviews WHERE owner=? AND used=1",
        [owner],
        |r| r.get(0),
    )?;
    let receipts: i64 = c.query_row(
        "SELECT count(*) FROM local_agent_template_restores WHERE owner=?",
        [owner],
        |r| r.get(0),
    )?;
    if used != rows.len() as i64 || receipts != used {
        return Err(invalid());
    }
    Ok(rows)
}

#[cfg(test)]
mod restoration_tests {
    use super::*;

    fn fixture(c: &mut Connection) {
        c.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE bots(id INTEGER PRIMARY KEY,name TEXT,instructions TEXT);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
            INSERT INTO bots VALUES(1,'Owner','Keep identity'),(2,'Recipient','Separate identity');
            INSERT INTO chats VALUES(10,1),(11,1),(20,2);
            CREATE TABLE authority_sentinel(kind TEXT PRIMARY KEY,value TEXT);
            INSERT INTO authority_sentinel VALUES('policy','unchanged'),('grant','unchanged'),('run','unchanged'),('schedule','unchanged');").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
    }
    fn draft(label: &str) -> Draft {
        Draft {
            name: "Local assistant".into(),
            objective: "Review supplied records".into(),
            instructions: label.into(),
            proposed_tool_ids: vec!["draft_note".into()],
            schedule_description: Some("Weekly review proposal".into()),
        }
    }
    fn seed(c: &mut Connection, owner: i64, chat: i64) -> (Revision, Revision) {
        let tx = c.transaction().unwrap();
        let first = save(&tx, owner, chat, None, &draft("Original instructions")).unwrap();
        let current = save(
            &tx,
            owner,
            chat,
            Some(&first),
            &draft("Current instructions"),
        )
        .unwrap();
        tx.commit().unwrap();
        (first, current)
    }
    fn review(c: &mut Connection, v: &Revision, chat: i64) -> RestoreReview {
        let tx = c.transaction().unwrap();
        let r = review_restore(&tx, v.owner, chat, v).unwrap();
        tx.commit().unwrap();
        r
    }
    fn confirm(c: &mut Connection, r: &RestoreReview) -> rusqlite::Result<Revision> {
        let tx = c.transaction()?;
        let result = restore_at(&tx, r.selected.owner, r.chat, r, r.issued + 1);
        // Intentionally commit even Err: exercise the local atomic boundary.
        tx.commit()?;
        result
    }
    fn used(c: &Connection, r: &RestoreReview) -> i64 {
        c.query_row(
            "SELECT used FROM local_agent_template_restore_reviews WHERE nonce=?",
            [&r.nonce],
            |r| r.get(0),
        )
        .unwrap()
    }
    fn untouched(c: &Connection) {
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM authority_sentinel WHERE value='unchanged'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 4);
        assert_eq!(
            c.query_row("SELECT instructions FROM bots WHERE id=1", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "Keep identity"
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM chats", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
    }

    #[test]
    fn source_retirement_exact_scope_and_recipient_copy_unchanged() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let tx = c.transaction().unwrap();
        let r = preview_share(&tx, 1, 10, &first, 2, 20).unwrap();
        let copy = share(&tx, 1, 10, &r).unwrap();
        tx.commit().unwrap();
        let shares = outgoing_shares(&c, 1, 10).unwrap();
        assert_eq!(shares.len(), 1);
        assert!(outgoing_shares(&c, 2, 10).is_err());
        assert!(outgoing_shares(&c, 2, 20).unwrap().is_empty());
        let review = preview_retire_share(&c, 1, 10, &shares[0], 100).unwrap();
        for (owner, chat, nonce, now) in [
            (2, 20, review.nonce.as_str(), 101),
            (1, 11, review.nonce.as_str(), 101),
            (1, 10, "wrong", 101),
            (1, 10, review.nonce.as_str(), 400),
        ] {
            let tx = c.transaction().unwrap();
            assert!(confirm_retire_share(&tx, owner, chat, &review, nonce, now).is_err());
            tx.commit().unwrap();
        }
        let tx = c.transaction().unwrap();
        let edited = save(&tx, 2, 20, Some(&copy), &draft("Recipient private changes")).unwrap();
        tx.commit().unwrap();
        let tx = c.transaction().unwrap();
        confirm_retire_share(&tx, 1, 10, &review, &review.nonce, 101).unwrap();
        tx.commit().unwrap();
        assert_eq!(versions(&c, 1).unwrap(), [current.clone(), first.clone()]);
        assert_eq!(versions(&c, 2).unwrap(), [edited.clone(), copy.clone()]);
        assert!(provenance(&c, 2, &versions(&c, 2).unwrap()).unwrap()[0].original);
        let shares = outgoing_shares(&c, 1, 10).unwrap();
        let receipt = shares[0].retirement.clone().unwrap();
        assert_eq!(receipt.evidence.copy, copy.id);
        assert_eq!(receipt.evidence.copy_revision, 1);
        let raw: String = c
            .query_row(
                "SELECT evidence FROM local_agent_template_share_retirements",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!raw.contains("Recipient private changes"));
        assert!(preview_share(&c, 1, 10, &first, 2, 20).is_err()); // existing duplicate rule preserved.
        let tx = c.transaction().unwrap();
        assert!(confirm_retire_share(&tx, 1, 10, &review, &review.nonce, 102).is_err());
        save(&tx, 1, 10, Some(&current), &draft("Source later edit")).unwrap();
        save(&tx, 2, 20, Some(&edited), &draft("Recipient later edit")).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            outgoing_shares(&c, 1, 10).unwrap()[0].retirement,
            Some(receipt)
        );
        assert!(
            c.execute("DELETE FROM local_agent_template_share_retirements", [])
                .is_err()
        );
        untouched(&c);
    }
    #[test]
    fn source_retirement_rejects_source_change_tamper_and_receipt_failure() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let tx = c.transaction().unwrap();
        let r = preview_share(&tx, 1, 10, &first, 2, 20).unwrap();
        let copy = share(&tx, 1, 10, &r).unwrap();
        tx.commit().unwrap();
        let old =
            preview_retire_share(&c, 1, 10, &outgoing_shares(&c, 1, 10).unwrap()[0], 100).unwrap();
        let tx = c.transaction().unwrap();
        save(&tx, 1, 10, Some(&current), &draft("Source new revision")).unwrap();
        assert!(confirm_retire_share(&tx, 1, 10, &old, &old.nonce, 101).is_err());
        tx.commit().unwrap();
        let review =
            preview_retire_share(&c, 1, 10, &outgoing_shares(&c, 1, 10).unwrap()[0], 102).unwrap();
        c.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        let tx = c.transaction().unwrap();
        assert!(confirm_retire_share(&tx, 1, 10, &review, &review.nonce, 103).is_err());
        tx.commit().unwrap();
        c.execute("DELETE FROM archived_conversations WHERE chat_id=10", [])
            .unwrap();
        c.execute_batch("CREATE TRIGGER injected_retirement_failure BEFORE INSERT ON local_agent_template_share_retirements BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(confirm_retire_share(&tx, 1, 10, &review, &review.nonce, 103).is_err());
        tx.commit().unwrap();
        assert!(outgoing_shares(&c, 1, 10).unwrap()[0].retirement.is_none());
        c.execute_batch("DROP TRIGGER injected_retirement_failure")
            .unwrap();
        let tx = c.transaction().unwrap();
        confirm_retire_share(&tx, 1, 10, &review, &review.nonce, 104).unwrap();
        tx.commit().unwrap();
        c.execute(
            "UPDATE local_agent_template_shares SET digest=? WHERE copy_id=?",
            params!["0".repeat(64), copy.id],
        )
        .unwrap();
        assert!(outgoing_shares(&c, 1, 10).is_err());
        untouched(&c);
    }
    #[test]
    fn exact_review_new_inert_revision_lineage_and_reopen() {
        let path = std::env::temp_dir().join(format!(
            "tara-template-restore-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut c = Connection::open(&path).unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let before = versions(&c, 1).unwrap();
        let r = review(&mut c, &first, 10);
        assert_eq!(versions(&c, 1).unwrap(), before);
        assert_eq!(r.selected_portable, first.draft.encode().unwrap());
        assert_eq!(r.current_portable, current.draft.encode().unwrap());
        assert_eq!(
            r.selected_digest,
            crate::library::digest(r.selected_portable.as_bytes())
        );
        assert!(r.sharing_provenance().is_empty());
        assert_eq!(r.expires - r.issued, 300);
        let restored = confirm(&mut c, &r).unwrap();
        assert_eq!(
            (restored.id, restored.owner, restored.revision),
            (first.id, 1, 3)
        );
        assert_eq!(restored.draft, first.draft);
        assert_eq!(versions(&c, 1).unwrap(), [restored.clone(), current, first]);
        assert_eq!(used(&c, &r), 1);
        let history = restore_history(&c, 1).unwrap();
        assert_eq!(
            history,
            [Restoration {
                review: r.clone(),
                restored,
                confirmed: r.issued + 1
            }]
        );
        assert!(confirm(&mut c, &r).is_err());
        untouched(&c);
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        assert!(restoration_ready(&c));
        assert_eq!(restore_history(&c, 1).unwrap(), history);
        assert!(confirm(&mut c, &r).is_err());
        untouched(&c);
        drop(c);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn nonce_exact_draft_digest_scope_current_expiry_and_rollback_clock_denied() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let r = review(&mut c, &first, 10);
        let mut forged = r.clone();
        forged.nonce = "0".repeat(32);
        assert!(confirm(&mut c, &forged).is_err());
        let mut forged = r.clone();
        forged.selected.draft.instructions = "Forged instructions".into();
        assert!(confirm(&mut c, &forged).is_err());
        let mut forged = r.clone();
        forged.selected_digest = "0".repeat(64);
        assert!(confirm(&mut c, &forged).is_err());
        let mut forged = r.clone();
        forged.current_portable.push(' ');
        assert!(confirm(&mut c, &forged).is_err());
        let tx = c.transaction().unwrap();
        for (owner, chat) in [(2, 20), (1, 11), (2, 10)] {
            assert!(restore_at(&tx, owner, chat, &r, r.issued + 1).is_err());
        }
        assert!(restore_at(&tx, 1, 10, &r, r.issued - 1).is_err());
        assert!(restore_at(&tx, 1, 10, &r, r.expires).is_err());
        assert!(review_restore(&tx, 1, 10, &current).is_err());
        assert!(review_restore(&tx, 2, 20, &first).is_err());
        tx.commit().unwrap();
        assert_eq!(used(&c, &r), 0);
        c.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(confirm(&mut c, &r).is_err());
        c.execute("DELETE FROM archived_conversations", []).unwrap();
        let tx = c.transaction().unwrap();
        save(&tx, 1, 10, Some(&current), &draft("New head instructions")).unwrap();
        tx.commit().unwrap();
        assert!(confirm(&mut c, &r).is_err());
        assert_eq!(used(&c, &r), 0);
        untouched(&c);
    }

    #[test]
    fn duplicate_current_data_and_competing_reviews_rejected() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let a = review(&mut c, &first, 10);
        let b = review(&mut c, &first, 10);
        assert_ne!(a.nonce, b.nonce);
        confirm(&mut c, &a).unwrap();
        assert!(confirm(&mut c, &b).is_err());
        assert_eq!(used(&c, &b), 0);
        let tx = c.transaction().unwrap();
        // Old data already equals current: no redundant restoration.
        assert!(review_restore(&tx, 1, 10, &first).is_err());
        tx.commit().unwrap();
        // Restoring another exact historical body is a separate reviewed action.
        let next = review(&mut c, &current, 10);
        assert_eq!(confirm(&mut c, &next).unwrap().revision, 4);
        assert_eq!(restore_history(&c, 1).unwrap().len(), 2);
    }

    #[test]
    fn restoration_savepoint_and_outer_rollback_leave_no_partial_transition() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let r = review(&mut c, &first, 10);
        c.execute_batch("CREATE TRIGGER injected_restore_failure BEFORE INSERT ON local_agent_template_restores BEGIN SELECT RAISE(ABORT,'fixture receipt failure'); END;").unwrap();
        assert!(confirm(&mut c, &r).is_err());
        assert_eq!(versions(&c, 1).unwrap(), [current.clone(), first.clone()]);
        assert_eq!(used(&c, &r), 0);
        assert!(restore_history(&c, 1).unwrap().is_empty());
        c.execute_batch("DROP TRIGGER injected_restore_failure")
            .unwrap();
        c.execute_batch("CREATE TRIGGER injected_restore_ignore BEFORE INSERT ON local_agent_template_restores BEGIN SELECT RAISE(IGNORE); END;").unwrap();
        assert!(confirm(&mut c, &r).is_err());
        assert_eq!(versions(&c, 1).unwrap(), [current.clone(), first.clone()]);
        assert_eq!(used(&c, &r), 0);
        c.execute_batch("DROP TRIGGER injected_restore_ignore")
            .unwrap();
        let tx = c.transaction().unwrap();
        restore_at(&tx, 1, 10, &r, r.issued + 1).unwrap();
        tx.rollback().unwrap();
        assert_eq!(versions(&c, 1).unwrap(), [current, first]);
        assert_eq!(used(&c, &r), 0);
        assert!(restore_history(&c, 1).unwrap().is_empty());
        confirm(&mut c, &r).unwrap();
    }

    #[test]
    fn shared_copy_exact_origin_changed_source_and_copy_isolation() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let tx = c.transaction().unwrap();
        let proposal = preview_share(&tx, 1, 10, &first, 2, 20).unwrap();
        let copy = share(&tx, 1, 10, &proposal).unwrap();
        let edited = save(
            &tx,
            2,
            20,
            Some(&copy),
            &draft("Recipient edited instructions"),
        )
        .unwrap();
        tx.commit().unwrap();
        let before_origin = origin(&c, copy.id).unwrap();
        let r = review(&mut c, &copy, 20);
        assert_eq!(r.sharing_provenance()[0].source, first.id);
        assert!(r.sharing_provenance()[0].original);
        // Even a valid source-head edit invalidates the pending review.
        let tx = c.transaction().unwrap();
        let changed = save(
            &tx,
            1,
            10,
            Some(&current),
            &draft("Source changed after review"),
        )
        .unwrap();
        tx.commit().unwrap();
        assert!(confirm(&mut c, &r).is_err());
        let r = review(&mut c, &copy, 20);
        let restored = confirm(&mut c, &r).unwrap();
        assert_eq!(restored.id, copy.id);
        assert_eq!(restored.draft, copy.draft);
        assert_eq!(versions(&c, 2).unwrap(), [restored, edited, copy.clone()]);
        assert_eq!(versions(&c, 1).unwrap(), [changed.clone(), current, first]);
        assert_eq!(origin(&c, copy.id).unwrap(), before_origin);
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM local_agent_template_shares",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        // Legitimate later source edits preserve already completed lineage.
        let tx = c.transaction().unwrap();
        save(
            &tx,
            1,
            10,
            Some(&changed),
            &draft("Later source instructions"),
        )
        .unwrap();
        tx.commit().unwrap();
        assert_eq!(restore_history(&c, 2).unwrap().len(), 1);
        assert!(restore_history(&c, 1).unwrap().is_empty());
        c.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert_eq!(restore_history(&c, 2).unwrap().len(), 1);
        c.execute("DELETE FROM chats WHERE id=10", []).unwrap();
        assert!(restore_history(&c, 2).is_err());
    }

    #[test]
    fn tampered_origin_source_historical_body_and_head_fail_closed() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, current) = seed(&mut c, 1, 10);
        let tx = c.transaction().unwrap();
        let p = preview_share(&tx, 1, 10, &first, 2, 20).unwrap();
        let copy = share(&tx, 1, 10, &p).unwrap();
        save(&tx, 2, 20, Some(&copy), &draft("Recipient local edit")).unwrap();
        tx.commit().unwrap();
        let r = review(&mut c, &copy, 20);
        c.execute(
            "UPDATE local_agent_template_shares SET source_chat=11 WHERE copy_id=?",
            [copy.id],
        )
        .unwrap();
        assert!(confirm(&mut c, &r).is_err());
        c.execute(
            "UPDATE local_agent_template_shares SET source_chat=10 WHERE copy_id=?",
            [copy.id],
        )
        .unwrap();
        c.execute(
            "UPDATE local_agent_template_shares SET digest=? WHERE copy_id=?",
            params!["0".repeat(64), copy.id],
        )
        .unwrap();
        assert!(confirm(&mut c, &r).is_err());
        c.execute(
            "UPDATE local_agent_template_shares SET digest=? WHERE copy_id=?",
            params![p.digest, copy.id],
        )
        .unwrap();
        c.execute(
            "UPDATE local_agent_template_versions SET body=? WHERE template_id=? AND revision=2",
            params![draft("Tampered source head").encode().unwrap(), first.id],
        )
        .unwrap();
        assert!(confirm(&mut c, &r).is_err());
        c.execute(
            "UPDATE local_agent_template_versions SET body=? WHERE template_id=? AND revision=2",
            params![current.draft.encode().unwrap(), first.id],
        )
        .unwrap();
        let restored = confirm(&mut c, &r).unwrap();
        c.execute(
            "UPDATE local_agent_template_versions SET body=? WHERE template_id=? AND revision=?",
            params![
                draft("Tampered restored data").encode().unwrap(),
                copy.id,
                restored.revision
            ],
        )
        .unwrap();
        assert!(restore_history(&c, 2).is_err());
    }

    #[test]
    fn additive_migration_readiness_no_invented_history_and_guards() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, _) = seed(&mut c, 1, 10);
        assert!(restore_history(&c, 1).unwrap().is_empty());
        c.execute_batch("DROP TRIGGER template_restore_reviews_one_use")
            .unwrap();
        assert!(!restoration_ready(&c));
        let tx = c.transaction().unwrap();
        assert!(review_restore(&tx, 1, 10, &first).is_err());
        migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(restoration_ready(&c));
        let r = review(&mut c, &first, 10);
        assert!(
            c.execute(
                "UPDATE local_agent_template_restore_reviews SET record='{}' WHERE nonce=?",
                [&r.nonce]
            )
            .is_err()
        );
        assert!(
            c.execute("DELETE FROM local_agent_template_restore_reviews", [])
                .is_err()
        );
        confirm(&mut c, &r).unwrap();
        assert!(
            c.execute("UPDATE local_agent_template_restore_reviews SET used=0", [])
                .is_err()
        );
        assert!(
            c.execute("UPDATE local_agent_template_restores SET confirmed=0", [])
                .is_err()
        );
        assert!(
            c.execute("DELETE FROM local_agent_template_restores", [])
                .is_err()
        );
        // Simulate an old v11 with no new tables; rerun only owned migration.
        let mut legacy = Connection::open_in_memory().unwrap();
        legacy.execute_batch("CREATE TABLE local_agent_templates(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL); CREATE TABLE local_agent_template_versions(template_id INTEGER NOT NULL,revision INTEGER NOT NULL,body TEXT NOT NULL,PRIMARY KEY(template_id,revision));").unwrap();
        assert!(!restoration_ready(&legacy));
        let tx = legacy.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(restoration_ready(&legacy));
        assert_eq!(
            legacy
                .query_row(
                    "SELECT count(*) FROM local_agent_template_restore_reviews",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
    }

    #[test]
    fn bounded_owner_capacity_invalid_chain_and_review_capacity_denied() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, mut current) = seed(&mut c, 1, 10);
        let tx = c.transaction().unwrap();
        for n in 3..=255 {
            current = save(
                &tx,
                1,
                10,
                Some(&current),
                &draft(&format!("Instructions revision {n}")),
            )
            .unwrap();
        }
        tx.commit().unwrap();
        let r = review(&mut c, &first, 10);
        let tx = c.transaction().unwrap();
        // Fill the final slot on another template: the reviewed head remains
        // exact, so confirmation fails specifically on owner-wide capacity.
        save(&tx, 1, 10, None, &draft("Separate template instructions")).unwrap();
        tx.commit().unwrap();
        assert!(versions(&c, 1).unwrap().contains(&current));
        assert!(confirm(&mut c, &r).is_err());
        let tx = c.transaction().unwrap();
        assert!(review_restore(&tx, 1, 10, &first).is_err());
        tx.commit().unwrap();
        assert_eq!(versions(&c, 1).unwrap().len(), 256);
        assert_eq!(used(&c, &r), 0);
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, _) = seed(&mut c, 1, 10);
        let tx = c.transaction().unwrap();
        // Capacity is metadata-only; no fake historical template data.
        for n in 0..RESTORE_LIMIT {
            tx.execute(
                "INSERT INTO local_agent_template_restore_reviews VALUES(?,1,10,'{}',?,1,301,0)",
                params![format!("{n:032x}"), "0".repeat(64)],
            )
            .unwrap();
        }
        assert!(review_restore(&tx, 1, 10, &first).is_err());
        tx.commit().unwrap();
        c.execute(
            "DELETE FROM local_agent_template_versions WHERE template_id=? AND revision=1",
            [first.id],
        )
        .unwrap();
        assert!(versions(&c, 1).is_err());
        untouched(&c);
    }

    #[test]
    fn restore_at_template_count_limit_retains_all_other_copies() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let (first, _) = seed(&mut c, 1, 10);
        let tx = c.transaction().unwrap();
        for _ in 1..32 {
            save(&tx, 1, 10, None, &draft("Separate local template")).unwrap();
        }
        assert!(save(&tx, 1, 10, None, &draft("Overflow template")).is_err());
        tx.commit().unwrap();
        let before = versions(&c, 1)
            .unwrap()
            .into_iter()
            .filter(|v| v.id != first.id)
            .collect::<Vec<_>>();
        let r = review(&mut c, &first, 10);
        confirm(&mut c, &r).unwrap();
        let after = versions(&c, 1)
            .unwrap()
            .into_iter()
            .filter(|v| v.id != first.id)
            .collect::<Vec<_>>();
        assert_eq!(after, before);
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM local_agent_templates WHERE bot_id=1",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            32
        );
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM local_agent_template_shares",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        untouched(&c);
    }
}
