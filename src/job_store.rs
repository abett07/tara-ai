//! Local, user-authored Job Buddy preparation. No provider or browser access.
use crate::{jobs, records};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

pub const LABELS: [&str; 8] = [
    "Name",
    "Contact (optional)",
    "Skills",
    "Experience",
    "Education",
    "Projects",
    "Certifications",
    "Summary",
];
const MAX_VERSIONS: i64 = 200;
const MAX_DRAFTS: i64 = 100;

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}

pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS job_candidate_versions(
            id INTEGER PRIMARY KEY AUTOINCREMENT, facts TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS job_candidate_restores(
            candidate_version INTEGER PRIMARY KEY REFERENCES job_candidate_versions(id),
            base_version INTEGER NOT NULL REFERENCES job_candidate_versions(id),
            source_version INTEGER NOT NULL REFERENCES job_candidate_versions(id),
            owner INTEGER NOT NULL, chat INTEGER NOT NULL,
            nonce TEXT NOT NULL UNIQUE, base_digest TEXT NOT NULL, source_digest TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS job_resume_versions(
            id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id INTEGER NOT NULL,
            library_id INTEGER NOT NULL, name TEXT NOT NULL,
            sha256 TEXT NOT NULL CHECK(length(sha256)=64),
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS job_resume_restores(
            resume_version INTEGER PRIMARY KEY REFERENCES job_resume_versions(id),
            base_version INTEGER NOT NULL REFERENCES job_resume_versions(id),
            source_version INTEGER NOT NULL REFERENCES job_resume_versions(id),
            owner INTEGER NOT NULL, chat INTEGER NOT NULL,
            nonce TEXT NOT NULL UNIQUE,
            base_digest TEXT NOT NULL, source_digest TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS job_application_drafts(
            id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id INTEGER NOT NULL,
            record_id INTEGER NOT NULL, source_run INTEGER NOT NULL,
            candidate_version INTEGER NOT NULL REFERENCES job_candidate_versions(id),
            resume_version INTEGER NOT NULL REFERENCES job_resume_versions(id),
            board TEXT NOT NULL, title TEXT NOT NULL, destination TEXT NOT NULL,
            status TEXT NOT NULL CHECK(status IN ('queued','cancelled')),
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(bot_id,record_id),
            FOREIGN KEY(record_id,source_run) REFERENCES source_observations(record_id,run_id)
         );
         CREATE TABLE IF NOT EXISTS job_field_reviews(
            draft_id INTEGER PRIMARY KEY REFERENCES job_application_drafts(id),
            revision INTEGER NOT NULL CHECK(revision>0),
            fields TEXT NOT NULL CHECK(length(fields)<=262144),
            reviewed INTEGER NOT NULL CHECK(reviewed IN (0,1))
         );
         CREATE TABLE IF NOT EXISTS job_preparation_revisions(
            draft_id INTEGER NOT NULL REFERENCES job_application_drafts(id),
            field_revision INTEGER NOT NULL,
            old_candidate INTEGER NOT NULL, old_resume INTEGER NOT NULL, old_source INTEGER NOT NULL,
            old_status TEXT NOT NULL, new_candidate INTEGER NOT NULL, new_resume INTEGER NOT NULL, new_source INTEGER NOT NULL,
            PRIMARY KEY(draft_id,field_revision)
         );
         CREATE TABLE IF NOT EXISTS job_candidate_extractions(
            candidate_version INTEGER PRIMARY KEY REFERENCES job_candidate_versions(id),
            run_id INTEGER NOT NULL REFERENCES agent_runs(id),
            resume_version INTEGER NOT NULL REFERENCES job_resume_versions(id)
         );",
    )?;
    cancellation::migrate(tx)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: i64,
    pub facts: [String; LABELS.len()],
}
fn valid_facts(facts: &[String; LABELS.len()]) -> bool {
    !facts[0].trim().is_empty()
        && facts
            .iter()
            .all(|v| v.len() <= 2048 && !v.chars().any(char::is_control))
}
pub fn candidate(conn: &Connection) -> rusqlite::Result<Option<Candidate>> {
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT id,facts FROM job_candidate_versions ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(id, raw)| decode_candidate(id, &raw)).transpose()
}
fn decode_candidate(id: i64, raw: &str) -> rusqlite::Result<Candidate> {
    if id <= 0 || raw.len() > 100_000 {
        return Err(invalid());
    }
    let mut values: Vec<String> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if values.len() == 7 {
        values.push(String::new());
    }
    let facts = values.try_into().map_err(|_| invalid())?;
    if !valid_facts(&facts) {
        return Err(invalid());
    }
    Ok(Candidate { id, facts })
}

pub fn save_candidate(
    tx: &Transaction<'_>,
    base: Option<i64>,
    facts: [String; LABELS.len()],
) -> rusqlite::Result<()> {
    let facts = facts.map(|v| v.trim().to_owned());
    let current = candidate(tx)?;
    if !valid_facts(&facts) || current.as_ref().map(|c| c.id) != base {
        return Err(invalid());
    }
    if current.is_some_and(|c| c.facts == facts) {
        return Ok(());
    }
    let count: i64 = tx.query_row("SELECT count(*) FROM job_candidate_versions", [], |r| {
        r.get(0)
    })?;
    if count >= MAX_VERSIONS {
        return Err(invalid());
    }
    let raw = serde_json::to_string(&facts).map_err(|_| invalid())?;
    tx.execute("INSERT INTO job_candidate_versions(facts) VALUES(?)", [raw])?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resume {
    pub id: i64,
    pub bot: i64,
    pub library_id: i64,
    pub name: String,
    pub sha256: String,
    pub available: bool,
}
fn resume_hash(conn: &Connection, bot: i64, id: i64, bytes: &[u8]) -> rusqlite::Result<String> {
    let text = crate::library::digest(bytes);
    match crate::library::original(conn, bot, id)? {
        Some((info, _)) => Ok(crate::library::digest(
            format!("original:{};text:{}", info.sha256, text).as_bytes(),
        )),
        None => Ok(text),
    }
}
pub fn completeness(facts: &[String; LABELS.len()]) -> (usize, usize, usize) {
    let required = LABELS.len() - 1;
    let filled = facts
        .iter()
        .enumerate()
        .filter(|(i, v)| *i != 1 && !v.trim().is_empty())
        .count();
    (filled, required, (filled * 100 + required / 2) / required)
}
pub(crate) fn library_text(
    conn: &Connection,
    bot: i64,
    id: i64,
) -> rusqlite::Result<Option<(String, Vec<u8>)>> {
    conn.query_row(
        "SELECT name,body FROM local_library WHERE bot_id=? AND id=? AND kind='text' AND length(body) BETWEEN 1 AND 65536",
        params![bot,id], |r| Ok((r.get(0)?,r.get(1)?))
    ).optional()
}
pub(crate) fn resume_row(conn: &Connection, bot: i64) -> rusqlite::Result<Option<Resume>> {
    let row: Option<Resume> = conn.query_row(
        "SELECT id,bot_id,library_id,name,sha256 FROM job_resume_versions WHERE bot_id=? ORDER BY id DESC LIMIT 1",
        [bot], |r| Ok(Resume {id:r.get(0)?,bot:r.get(1)?,library_id:r.get(2)?,name:r.get(3)?,sha256:r.get(4)?,available:false})
    ).optional()?;
    row.map(|mut resume| {
        resume.available = if let Some((name, body)) = library_text(conn, bot, resume.library_id)? {
            name == resume.name
                && resume_hash(conn, bot, resume.library_id, &body)
                    .is_ok_and(|h| h == resume.sha256)
        } else {
            false
        };
        Ok(resume)
    })
    .transpose()
}
pub fn select_resume(tx: &Transaction<'_>, bot: i64, library_id: i64) -> rusqlite::Result<()> {
    let (name, bytes) = library_text(tx, bot, library_id)?.ok_or_else(invalid)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid())?;
    if text.trim().is_empty() || text.contains('\0') {
        return Err(invalid());
    }
    let hash = resume_hash(tx, bot, library_id, &bytes)?;
    if resume_row(tx, bot)?
        .is_some_and(|r| r.library_id == library_id && r.sha256 == hash && r.available)
    {
        return Ok(());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM job_resume_versions WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if count >= MAX_VERSIONS {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO job_resume_versions(bot_id,library_id,name,sha256) VALUES(?,?,?,?)",
        params![bot, library_id, name, hash],
    )?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub id: i64,
    pub bot: i64,
    pub record_id: i64,
    pub source_run: i64,
    pub candidate_version: i64,
    pub resume_version: i64,
    pub board: String,
    pub title: String,
    pub destination: String,
    pub status: jobs::Status,
    pub field_review: FieldReview,
}
fn read_draft(r: &rusqlite::Row<'_>) -> rusqlite::Result<Draft> {
    let status = match r.get::<_, String>(9)?.as_str() {
        "queued" => jobs::Status::Queued,
        "cancelled" => jobs::Status::Cancelled,
        _ => return Err(invalid()),
    };
    Ok(Draft {
        id: r.get(0)?,
        bot: r.get(1)?,
        record_id: r.get(2)?,
        source_run: r.get(3)?,
        candidate_version: r.get(4)?,
        resume_version: r.get(5)?,
        board: r.get(6)?,
        title: r.get(7)?,
        destination: r.get(8)?,
        status,
        field_review: FieldReview::default(),
    })
}
const SELECT_DRAFT: &str = "SELECT id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status FROM job_application_drafts";
pub fn drafts(conn: &Connection, bot: i64) -> rusqlite::Result<Vec<Draft>> {
    let mut q = conn.prepare(&format!("{SELECT_DRAFT} WHERE bot_id=? ORDER BY id DESC"))?;
    let mut drafts = q
        .query_map([bot], read_draft)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for draft in &mut drafts {
        draft.field_review = read_field_review(conn, draft.id)?;
    }
    Ok(drafts)
}
pub fn prepare(
    tx: &Transaction<'_>,
    bot: i64,
    record: &records::Record,
    candidate_id: i64,
    resume_id: i64,
) -> rusqlite::Result<()> {
    if record.bot != bot
        || !records::list(tx, bot)?.iter().any(|r| r == record)
        || candidate(tx)?.is_none_or(|c| c.id != candidate_id)
        || resume_row(tx, bot)?.is_none_or(|r| r.id != resume_id || !r.available)
    {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM job_application_drafts WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if count >= MAX_DRAFTS {
        return Err(invalid());
    }
    // Board is explicitly an unverified identifier, not a verified employer.
    let lifecycle = jobs::Application::new(
        &record.board,
        &record.title,
        &record.url,
        &resume_id.to_string(),
    )
    .map_err(|_| invalid())?;
    if lifecycle.status() != jobs::Status::Queued {
        return Err(invalid());
    }
    tx.execute("INSERT INTO job_application_drafts(bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status) VALUES(?,?,?,?,?,?,?,?,'queued')",
        params![bot,record.id,record.run,candidate_id,resume_id,record.board,record.title,record.url])?;
    Ok(())
}
/// The old snapshot-only entry point cannot establish reviewed owner/chat authority.
/// Lead must replace Store/State callers with `cancellation::preview` and `confirm`.
/// Fail closed until those native hooks are integrated; never mint review on confirm.
pub fn cancel(_tx: &Transaction<'_>, _bot: i64, _snapshot: &Draft) -> rusqlite::Result<()> {
    Err(invalid())
}

/// Derived local preparation status, never evidence of external submission.
pub fn preparation_label(d: &Draft, current: bool) -> &'static str {
    if d.status == jobs::Status::Cancelled {
        "Cancelled locally"
    } else if !current {
        "Inputs outdated — recovery required"
    } else if d.field_review.fields.is_empty() {
        "Queued — enter fields"
    } else if d.field_review.reviewed {
        "Local answers reviewed"
    } else if d.field_review.missing() > 0 {
        "Missing profile information"
    } else {
        "Awaiting local answer review"
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub previous: Draft,
    pub source: records::Record,
    pub candidate: Candidate,
    pub resume: Resume,
}
pub fn recovery(c: &Connection, bot: i64, expected: &Draft) -> rusqlite::Result<Recovery> {
    let d = current_draft(c, bot, expected.id)?;
    if d != *expected
        || !matches!(d.status, jobs::Status::Queued | jobs::Status::Cancelled)
        || !crate::job_saved::visible(c, bot, d.record_id)?
    {
        return Err(invalid());
    }
    // Legacy unlinked history still blocks all owner recovery; linked
    // transfers block only their exact draft, including unknown outcomes.
    let blocked = crate::local_ats::blocks_draft(c, bot, d.id, false)?;
    if blocked {
        return Err(invalid());
    }
    let candidate = candidate(c)?.ok_or_else(invalid)?;
    let resume = resume_row(c, bot)?
        .filter(|r| r.available)
        .ok_or_else(invalid)?;
    let sources = records::list(c, bot)?;
    if d.status == jobs::Status::Queued
        && pinned_inputs_match(&d, Some(&candidate), Some(&resume), &sources)
    {
        return Err(invalid());
    }
    let source = sources
        .into_iter()
        .find(|r| r.id == d.record_id && r.bot == bot)
        .ok_or_else(invalid)?;
    // A changed destination or title is a different intent; never substitute.
    if source.url != d.destination || source.title != d.title || source.board != d.board {
        return Err(invalid());
    }
    Ok(Recovery {
        previous: d,
        source,
        candidate,
        resume,
    })
}
pub fn recover(tx: &Transaction<'_>, bot: i64, expected: &Recovery) -> rusqlite::Result<()> {
    if recovery(tx, bot, &expected.previous)? != *expected {
        return Err(invalid());
    }
    let d = &expected.previous;
    let n = d.field_review.revision.checked_add(1).ok_or_else(invalid)?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM job_preparation_revisions WHERE draft_id=?",
        [d.id],
        |r| r.get(0),
    )?;
    if count >= 20 {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO job_preparation_revisions VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            d.id,
            n,
            d.candidate_version,
            d.resume_version,
            d.source_run,
            if d.status == jobs::Status::Cancelled {
                "cancelled"
            } else {
                "queued"
            },
            expected.candidate.id,
            expected.resume.id,
            expected.source.run
        ],
    )?;
    if tx.execute("UPDATE job_application_drafts SET status='queued',candidate_version=?,resume_version=?,source_run=? WHERE id=? AND bot_id=?",params![expected.candidate.id,expected.resume.id,expected.source.run,d.id,bot])?!=1{return Err(invalid());}
    tx.execute("INSERT INTO job_field_reviews(draft_id,revision,fields,reviewed) VALUES(?,?,'[]',0) ON CONFLICT(draft_id) DO UPDATE SET revision=excluded.revision,fields='[]',reviewed=0",params![d.id,n])?;
    Ok(())
}
/// Reviewed logical deletion of unreferenced local preparation data only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemovalKind {
    CandidateHistory,
    ResumeSelections,
    CancelledDraft(i64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub kind: RemovalKind,
    pub owner: i64,
    pub rows: usize,
    digest: String,
}
pub fn removal(c: &Connection, bot: i64, kind: RemovalKind) -> rusqlite::Result<Removal> {
    if !c.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)", [bot], |r| {
        r.get::<_, bool>(0)
    })? {
        return Err(invalid());
    }
    let (sql,blocked):( &str,bool)=match &kind{
        RemovalKind::CandidateHistory=>(
            "SELECT id,facts FROM job_candidate_versions ORDER BY id",
            c.query_row("SELECT EXISTS(SELECT 1 FROM job_application_drafts) OR EXISTS(SELECT 1 FROM job_candidate_extractions) OR EXISTS(SELECT 1 FROM local_job_shortlist_receipts) OR EXISTS(SELECT 1 FROM local_ats_transfers) OR EXISTS(SELECT 1 FROM agent_runs WHERE payload LIKE 'TARA_RESUME_EXTRACT_V1 %' AND status IN('awaiting','approved','running'))",[],|r|r.get(0))?,
        ),
        RemovalKind::ResumeSelections=>(
            "SELECT id,json_array(library_id,name,sha256,created_at) FROM job_resume_versions WHERE bot_id=?1 ORDER BY id",
            c.query_row("SELECT EXISTS(SELECT 1 FROM job_application_drafts WHERE bot_id=?1) OR EXISTS(SELECT 1 FROM job_candidate_extractions e JOIN job_resume_versions r ON r.id=e.resume_version WHERE r.bot_id=?1) OR EXISTS(SELECT 1 FROM local_ats_transfers WHERE owner=?1) OR EXISTS(SELECT 1 FROM agent_runs WHERE bot_id=?1 AND payload LIKE 'TARA_RESUME_EXTRACT_V1 %' AND status IN('awaiting','approved','running'))",[bot],|r|r.get(0))?,
        ),
        RemovalKind::CancelledDraft(id)=>{
            let d=current_draft(c,bot,*id)?;
            if d.status!=jobs::Status::Cancelled{return Err(invalid());}
            let blocked:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM ats_reviewed_manifests WHERE draft_id=?1) OR EXISTS(SELECT 1 FROM external_job_reviews WHERE draft_id=?1)",params![id],|r|r.get(0))?;
            if blocked||crate::local_ats::blocks_draft(c,bot,*id,true)?{return Err(invalid());}
            let raw=c.query_row("SELECT json_array(id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status) FROM job_application_drafts WHERE id=? AND bot_id=?",params![id,bot],|r|r.get::<_,String>(0))?;
            let fields=c.query_row("SELECT json_array(revision,fields,reviewed) FROM job_field_reviews WHERE draft_id=?",[id],|r|r.get::<_,String>(0)).optional()?.unwrap_or_default();
            let mut q=c.prepare("SELECT json_array(field_revision,old_candidate,old_resume,old_source,old_status,new_candidate,new_resume,new_source) FROM job_preparation_revisions WHERE draft_id=? ORDER BY field_revision")?;
            let history=q.query_map([id],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            let digest=crate::library::digest(serde_json::to_vec(&(raw,fields,&history)).map_err(|_|invalid())?.as_slice());
            return Ok(Removal{kind,owner:bot,rows:1,digest});
        }
    };
    if blocked {
        return Err(invalid());
    }
    let mut q = c.prepare(sql)?;
    let map = |r: &rusqlite::Row<'_>| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?));
    let rows = if matches!(kind, RemovalKind::CandidateHistory) {
        q.query_map([], map)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        q.query_map([bot], map)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    if rows.is_empty() || rows.len() > 200 {
        return Err(invalid());
    }
    let lineage = if matches!(kind, RemovalKind::CandidateHistory) {
        let mut q = c.prepare("SELECT json_array(candidate_version,base_version,source_version,owner,chat,nonce,base_digest,source_digest,created_at) FROM job_candidate_restores ORDER BY candidate_version")?;
        q.query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        let mut q = c.prepare("SELECT json_array(resume_version,base_version,source_version,owner,chat,nonce,base_digest,source_digest,created_at) FROM job_resume_restores WHERE owner=?1 OR resume_version IN (SELECT id FROM job_resume_versions WHERE bot_id=?1) OR base_version IN (SELECT id FROM job_resume_versions WHERE bot_id=?1) OR source_version IN (SELECT id FROM job_resume_versions WHERE bot_id=?1) ORDER BY resume_version")?;
        q.query_map([bot], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let digest = crate::library::digest(
        serde_json::to_vec(&(rows.clone(), lineage))
            .map_err(|_| invalid())?
            .as_slice(),
    );
    Ok(Removal {
        kind,
        owner: bot,
        rows: rows.len(),
        digest,
    })
}
pub fn remove_reviewed(tx: &Transaction<'_>, bot: i64, expected: &Removal) -> rusqlite::Result<()> {
    if expected.owner != bot || removal(tx, bot, expected.kind.clone())? != *expected {
        return Err(invalid());
    }
    let deleted = match expected.kind {
        RemovalKind::CandidateHistory => {
            tx.execute("DELETE FROM job_candidate_restores", [])?;
            tx.execute("DELETE FROM job_candidate_versions", [])?
        }
        RemovalKind::ResumeSelections => {
            tx.execute("DELETE FROM job_resume_restores WHERE owner=? OR resume_version IN (SELECT id FROM job_resume_versions WHERE bot_id=?) OR base_version IN (SELECT id FROM job_resume_versions WHERE bot_id=?) OR source_version IN (SELECT id FROM job_resume_versions WHERE bot_id=?)", params![bot,bot,bot,bot])?;
            tx.execute("DELETE FROM job_resume_versions WHERE bot_id=?", [bot])?
        }
        RemovalKind::CancelledDraft(id) => {
            tx.execute("DELETE FROM job_field_reviews WHERE draft_id=?", [id])?;
            tx.execute(
                "DELETE FROM job_preparation_revisions WHERE draft_id=?",
                [id],
            )?;
            tx.execute(
                "DELETE FROM job_application_drafts WHERE id=? AND bot_id=? AND status='cancelled'",
                params![id, bot],
            )?
        }
    };
    if deleted != expected.rows {
        return Err(invalid());
    }
    Ok(())
}
// Manual form preparation is deliberately distinct from detected ATS fields or
// submission approval. A local review cannot dispatch any external operation.
const MAX_FIELDS: usize = 32;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldReview {
    pub revision: i64,
    pub fields: Vec<jobs::Field>,
    pub reviewed: bool,
}
impl FieldReview {
    pub fn missing(&self) -> usize {
        self.fields
            .iter()
            .filter(|f| f.required && (!f.confirmed || f.answer.is_none()))
            .count()
    }
    pub fn ready(&self) -> bool {
        !self.fields.is_empty()
            && self
                .fields
                .iter()
                .all(|f| (!f.required && f.answer.is_none()) || (f.confirmed && f.answer.is_some()))
    }
}
#[derive(Clone, Debug)]
pub enum FieldAction {
    Add {
        key: String,
        required: bool,
    },
    Remove {
        key: String,
    },
    Answer {
        key: String,
        answer: String,
    },
    CopyProfileFact {
        key: String,
        candidate_version: i64,
        expected: String,
    },
    Confirm {
        key: String,
    },
    Review,
}
/// Exact, conservative field-label mapping. Never infer eligibility, contact
/// details, salary, years of experience or sensitive/custom responses.
pub fn profile_fact<'a>(key: &str, candidate: &'a Candidate) -> Option<(&'static str, &'a str)> {
    let idx = match key.trim().to_ascii_lowercase().as_str() {
        "name" | "full name" => 0,
        "skills" => 2,
        "experience" => 3,
        "education" => 4,
        "projects" => 5,
        "certifications" => 6,
        "summary" => 7,
        _ => return None,
    };
    let value = candidate.facts[idx].as_str();
    (!value.is_empty() && valid_text(value, 2048)).then_some((LABELS[idx], value))
}
fn valid_text(v: &str, max: usize) -> bool {
    v.len() <= max && v.trim() == v && !v.chars().any(char::is_control)
}
fn valid_fields(fields: &[jobs::Field]) -> bool {
    let mut keys = std::collections::HashSet::new();
    fields.len() <= MAX_FIELDS
        && fields.iter().all(|f| {
            !f.key.is_empty()
                && valid_text(&f.key, 128)
                && keys.insert(f.key.to_lowercase())
                && f.origin == jobs::Origin::User
                && f.answer
                    .as_ref()
                    .is_none_or(|a| !a.is_empty() && valid_text(a, 2048))
                && (!f.confirmed || f.answer.is_some())
        })
}
fn encode(fields: &[jobs::Field]) -> String {
    serde_json::Value::Array(
        fields
            .iter()
            .map(|f| {
                serde_json::json!({
                    "key":f.key, "required":f.required, "answer":f.answer, "confirmed":f.confirmed
                })
            })
            .collect(),
    )
    .to_string()
}
fn read_field_review(conn: &Connection, id: i64) -> rusqlite::Result<FieldReview> {
    let row: Option<(i64,String,bool)> = conn.query_row(
        "SELECT revision,fields,reviewed FROM job_field_reviews WHERE draft_id=? AND length(CAST(fields AS BLOB))<=262144",
        [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))
    ).optional()?;
    let Some((revision, raw, reviewed)) = row else {
        // Oversized/corrupt persisted rows must not be interpreted as empty.
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM job_field_reviews WHERE draft_id=?)",
            [id],
            |r| r.get(0),
        )?;
        return if exists {
            Err(invalid())
        } else {
            Ok(FieldReview::default())
        };
    };
    let values: Vec<serde_json::Value> = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if values.len() > MAX_FIELDS || revision <= 0 {
        return Err(invalid());
    }
    let fields: Vec<_> = values
        .iter()
        .map(|v| {
            let object = v.as_object().ok_or_else(invalid)?;
            if object.len() != 4 {
                return Err(invalid());
            }
            let answer = match object.get("answer").ok_or_else(invalid)? {
                serde_json::Value::Null => None,
                v => Some(v.as_str().ok_or_else(invalid)?.to_owned()),
            };
            Ok(jobs::Field {
                key: object
                    .get("key")
                    .and_then(|v| v.as_str())
                    .ok_or_else(invalid)?
                    .to_owned(),
                required: object
                    .get("required")
                    .and_then(|v| v.as_bool())
                    .ok_or_else(invalid)?,
                confirmed: object
                    .get("confirmed")
                    .and_then(|v| v.as_bool())
                    .ok_or_else(invalid)?,
                answer,
                origin: jobs::Origin::User,
            })
        })
        .collect::<rusqlite::Result<_>>()?;
    let review = FieldReview {
        revision,
        fields,
        reviewed,
    };
    if !valid_fields(&review.fields) || (reviewed && !review.ready()) {
        return Err(invalid());
    }
    Ok(review)
}
pub(crate) fn current_draft(conn: &Connection, bot: i64, id: i64) -> rusqlite::Result<Draft> {
    let mut draft = conn.query_row(
        &format!("{SELECT_DRAFT} WHERE bot_id=? AND id=?"),
        params![bot, id],
        read_draft,
    )?;
    draft.field_review = read_field_review(conn, id)?;
    Ok(draft)
}
pub(crate) fn field_digest(d: &Draft) -> String {
    crate::library::digest(encode(&d.field_review.fields).as_bytes())
}
fn form_lifecycle(draft: &Draft, fields: Vec<jobs::Field>) -> rusqlite::Result<jobs::Application> {
    let mut lifecycle = jobs::Application::new(
        &draft.board,
        &draft.title,
        &draft.destination,
        &draft.resume_version.to_string(),
    )
    .map_err(|_| invalid())?;
    lifecycle.start_detection().map_err(|_| invalid())?;
    lifecycle.detected(fields).map_err(|_| invalid())?;
    Ok(lifecycle)
}
pub fn pinned_inputs_match(
    draft: &Draft,
    candidate: Option<&Candidate>,
    resume: Option<&Resume>,
    sources: &[records::Record],
) -> bool {
    candidate.is_some_and(|c| c.id == draft.candidate_version)
        && resume.is_some_and(|r| r.id == draft.resume_version && r.bot == draft.bot && r.available)
        && sources.iter().any(|r| {
            r.bot == draft.bot
                && r.id == draft.record_id
                && r.run == draft.source_run
                && r.board == draft.board
                && r.title == draft.title
                && r.url == draft.destination
        })
}
pub fn change_fields(
    tx: &Transaction<'_>,
    bot: i64,
    snapshot: &Draft,
    action: FieldAction,
) -> rusqlite::Result<()> {
    let current = current_draft(tx, bot, snapshot.id)?;
    if current != *snapshot || current.status != jobs::Status::Queued {
        return Err(invalid());
    }
    let mut fields = current.field_review.fields.clone();
    let reviewed = match action {
        FieldAction::Add { key, required } => {
            fields.push(jobs::Field::new(key.trim(), required));
            false
        }
        FieldAction::Remove { key } => {
            let old = fields.len();
            fields.retain(|f| f.key != key);
            if fields.len() == old {
                return Err(invalid());
            }
            false
        }
        FieldAction::Answer { key, answer } => {
            let mut lifecycle = form_lifecycle(&current, fields)?;
            lifecycle
                .set_answer(&key, answer.trim(), jobs::Origin::User)
                .map_err(|_| invalid())?;
            fields = lifecycle.fields().to_vec();
            false
        }
        FieldAction::CopyProfileFact {
            key,
            candidate_version,
            expected,
        } => {
            let profile = candidate(tx)?.ok_or_else(invalid)?;
            if profile.id != candidate_version
                || !pinned_inputs_match(
                    &current,
                    Some(&profile),
                    resume_row(tx, bot)?.as_ref(),
                    &records::list(tx, bot)?,
                )
                || !fields
                    .iter()
                    .any(|f| f.key == key && f.answer.is_none() && !f.confirmed)
            {
                return Err(invalid());
            }
            let (_, value) = profile_fact(&key, &profile).ok_or_else(invalid)?;
            if value != expected {
                return Err(invalid());
            }
            let mut lifecycle = form_lifecycle(&current, fields)?;
            lifecycle
                .set_answer(&key, value, jobs::Origin::User)
                .map_err(|_| invalid())?;
            fields = lifecycle.fields().to_vec();
            false
        }
        FieldAction::Confirm { key } => {
            if fields.iter().any(|f| f.key == key && f.confirmed) {
                return Err(invalid());
            }
            let mut lifecycle = form_lifecycle(&current, fields)?;
            lifecycle.confirm_answer(&key).map_err(|_| invalid())?;
            fields = lifecycle.fields().to_vec();
            false
        }
        FieldAction::Review => {
            if current.field_review.reviewed
                || !current.field_review.ready()
                || !pinned_inputs_match(
                    &current,
                    candidate(tx)?.as_ref(),
                    resume_row(tx, bot)?.as_ref(),
                    &records::list(tx, bot)?,
                )
            {
                return Err(invalid());
            }
            form_lifecycle(&current, fields.clone())?
                .review()
                .map_err(|_| invalid())?;
            true
        }
    };
    if !valid_fields(&fields) {
        return Err(invalid());
    }
    let encoded = encode(&fields);
    if encoded.len() > 262144 {
        return Err(invalid());
    }
    let revision = current
        .field_review
        .revision
        .checked_add(1)
        .ok_or_else(invalid)?;
    tx.execute("INSERT INTO job_field_reviews(draft_id,revision,fields,reviewed) VALUES(?,?,?,?) ON CONFLICT(draft_id) DO UPDATE SET revision=excluded.revision,fields=excluded.fields,reviewed=excluded.reviewed",params![current.id,revision,encoded,reviewed])?;
    Ok(())
}

#[derive(Default)]
pub struct Snapshot {
    pub candidate: Option<Candidate>,
    pub resume: Option<Resume>,
    pub drafts: Vec<Draft>,
}
pub fn snapshot(conn: &Connection, bot: i64) -> rusqlite::Result<Snapshot> {
    Ok(Snapshot {
        candidate: candidate(conn)?,
        resume: resume_row(conn, bot)?,
        drafts: drafts(conn, bot)?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparationEvidence {
    pub owner: i64,
    pub chat: i64,
    pub draft: i64,
    pub title: String,
    pub status: String,
    pub source_run: i64,
    pub candidate: i64,
    pub resume: i64,
    pub field_revision: i64,
    pub field_digest: String,
    pub source_current: bool,
    pub candidate_current: bool,
    pub resume_current: bool,
    pub visible: bool,
    pub missing: usize,
    pub fields: usize,
    pub reviewed: bool,
    pub revisions: Vec<String>,
    pub fixtures: Vec<crate::local_ats::DraftEvidence>,
    pub unlinked: usize,
}
pub fn preparation_evidence(
    c: &Connection,
    owner: i64,
    chat: i64,
    d: &Draft,
) -> rusqlite::Result<PreparationEvidence> {
    if d.bot!=owner||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?||current_draft(c,owner,d.id)?!=*d{return Err(invalid());}
    let candidate_current = candidate(c)?.is_some_and(|v| v.id == d.candidate_version);
    let resume_current =
        resume_row(c, owner)?.is_some_and(|v| v.id == d.resume_version && v.available);
    let source_current = records::list(c, owner)?.iter().any(|r| {
        r.id == d.record_id
            && r.run == d.source_run
            && r.bot == owner
            && r.board == d.board
            && r.title == d.title
            && r.url == d.destination
    });
    let visible = crate::job_saved::visible(c, owner, d.record_id)?;
    let mut q=c.prepare("SELECT field_revision,old_candidate,old_resume,old_source,old_status,new_candidate,new_resume,new_source FROM job_preparation_revisions WHERE draft_id=? ORDER BY field_revision LIMIT 21")?;
    let revisions=q.query_map([d.id],|r|{
        let rev:i64=r.get(0)?;let old:String=r.get(4)?;
        if rev<=0||rev>d.field_review.revision||!matches!(old.as_str(),"queued"|"cancelled"){return Err(invalid());}
        Ok(format!("Reset at fields r{rev}: candidate #{} → #{}, resume #{} → #{}, source run #{} → #{}; previous local state {old}",r.get::<_,i64>(1)?,r.get::<_,i64>(5)?,r.get::<_,i64>(2)?,r.get::<_,i64>(6)?,r.get::<_,i64>(3)?,r.get::<_,i64>(7)?))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    if revisions.len() > 20 {
        return Err(invalid());
    }
    let (fixtures, unlinked) = crate::local_ats::draft_evidence(c, owner, d)?;
    Ok(PreparationEvidence {
        owner,
        chat,
        draft: d.id,
        title: d.title.clone(),
        status: if d.status == jobs::Status::Queued {
            "Queued locally"
        } else {
            "Cancelled locally"
        }
        .into(),
        source_run: d.source_run,
        candidate: d.candidate_version,
        resume: d.resume_version,
        field_revision: d.field_review.revision,
        field_digest: field_digest(d),
        source_current,
        candidate_current,
        resume_current,
        visible,
        missing: d.field_review.missing(),
        fields: d.field_review.fields.len(),
        reviewed: d.field_review.reviewed,
        revisions,
        fixtures,
        unlinked,
    })
}
impl crate::app::State {
    pub fn inspect_job_evidence(&mut self, d: &Draft) {
        self.job_evidence = None;
        if !self.live_allowed()
            || self.section != Some(crate::workspace::Section::Library)
            || self.library_media
            || self.current().archived
            || d.bot != self.active_bot_id()
        {
            return;
        }
        let result = (|| {
            let tx = self
                .store
                .as_ref()
                .ok_or_else(invalid)?
                .connection()
                .unchecked_transaction()?;
            let v = preparation_evidence(&tx, self.active_bot_id(), self.current().id, d)?;
            tx.commit()?;
            Ok::<_, rusqlite::Error>(v)
        })();
        match result {
            Ok(v) => self.job_evidence = Some(v),
            Err(_) => {
                self.job_notice = Some(
                    "Application evidence unavailable or changed. No completion inferred.".into(),
                )
            }
        }
    }
}

/// Ephemeral user inspection only. No facts are copied into durable review records.
#[derive(Default)]
pub struct Panel {
    pub scope: Option<(i64, i64)>,
    pub rows: Vec<CandidateMetadata>,
    pub review: Option<CandidateReview>,
    /// Reuses existing scope/navigation resets; never persist pending reviews.
    pub resume: ResumePanel,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateMetadata {
    pub id: i64,
    pub created: String,
    pub provenance: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateReview {
    pub owner: i64,
    pub chat: i64,
    pub current: Candidate,
    pub source: Candidate,
    base_raw: String,
    source_raw: String,
    pub nonce: String,
    issued: std::time::Instant,
}
fn candidate_scope(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(c, owner, chat)?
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
fn candidate_raw(c: &Connection, id: i64) -> rusqlite::Result<String> {
    let raw: String = c.query_row("SELECT facts FROM job_candidate_versions WHERE id=? AND length(CAST(facts AS BLOB))<=100000", [id], |r| r.get(0))?;
    decode_candidate(id, &raw)?;
    Ok(raw)
}
/// Bounded metadata only; historical bodies require a separate explicit inspection.
pub fn candidate_history(
    c: &Connection,
    owner: i64,
    chat: i64,
) -> rusqlite::Result<Vec<CandidateMetadata>> {
    candidate_scope(c, owner, chat)?;
    candidate(c)?.ok_or_else(invalid)?;
    let mut q = c.prepare("SELECT v.id,v.created_at,r.source_version,r.base_version,e.run_id,e.resume_version FROM job_candidate_versions v LEFT JOIN job_candidate_restores r ON r.candidate_version=v.id LEFT JOIN job_candidate_extractions e ON e.candidate_version=v.id ORDER BY v.id DESC LIMIT 200")?;
    q.query_map([], |r| {
        let source: Option<i64> = r.get(2)?;
        let run: Option<i64> = r.get(4)?;
        Ok(CandidateMetadata {
            id: r.get(0)?,
            created: r.get(1)?,
            provenance: if let Some(source) = source {
                format!(
                    "User-reviewed restore of #{source}, based on #{}",
                    r.get::<_, i64>(3)?
                )
            } else if let Some(run) = run {
                format!(
                    "User-reviewed extraction · run #{run} · resume #{} (user edits possible)",
                    r.get::<_, i64>(5)?
                )
            } else {
                "User-authored / legacy; no extraction or restore lineage".into()
            },
        })
    })?
    .collect()
}
pub fn inspect_candidate(
    c: &Connection,
    owner: i64,
    chat: i64,
    source: i64,
) -> rusqlite::Result<CandidateReview> {
    candidate_scope(c, owner, chat)?;
    let current = candidate(c)?.ok_or_else(invalid)?;
    let base_raw = candidate_raw(c, current.id)?;
    let source_raw = candidate_raw(c, source)?;
    Ok(CandidateReview {
        owner,
        chat,
        current,
        source: decode_candidate(source, &source_raw)?,
        base_raw,
        source_raw,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: std::time::Instant::now(),
    })
}
impl CandidateReview {
    pub fn valid(&self, c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<()> {
        candidate_scope(c, owner, chat)?;
        if self.owner != owner
            || self.chat != chat
            || self.issued.elapsed() >= std::time::Duration::from_secs(300)
            || candidate(c)?.as_ref() != Some(&self.current)
            || candidate_raw(c, self.current.id)? != self.base_raw
            || candidate_raw(c, self.source.id)? != self.source_raw
            || decode_candidate(self.source.id, &self.source_raw)? != self.source
            || c.query_row(
                "SELECT EXISTS(SELECT 1 FROM job_candidate_restores WHERE nonce=?)",
                [&self.nonce],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid());
        }
        Ok(())
    }
}
/// Append only. Pinned drafts, answers, extraction and ATS evidence are untouched.
pub fn restore_candidate(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &CandidateReview,
    nonce: &str,
) -> rusqlite::Result<i64> {
    review.valid(tx, owner, chat)?;
    if nonce != review.nonce
        || review.source.id == review.current.id
        || tx.query_row("SELECT count(*) FROM job_candidate_versions", [], |r| {
            r.get::<_, i64>(0)
        })? >= MAX_VERSIONS
    {
        return Err(invalid());
    }
    let raw = serde_json::to_string(&review.source.facts).map_err(|_| invalid())?;
    tx.execute("INSERT INTO job_candidate_versions(facts) VALUES(?)", [raw])?;
    let id = tx.last_insert_rowid();
    tx.execute("INSERT INTO job_candidate_restores(candidate_version,base_version,source_version,owner,chat,nonce,base_digest,source_digest) VALUES(?,?,?,?,?,?,?,?)",
        params![id,review.current.id,review.source.id,owner,chat,nonce,crate::library::digest(review.base_raw.as_bytes()),crate::library::digest(review.source_raw.as_bytes())])?;
    Ok(id)
}
impl crate::app::State {
    fn candidate_history_ready(&mut self) -> bool {
        !self.current().archived
            && self.job_edit.is_none()
            && self.job_write_ready(self.active_bot_id())
    }
    pub fn open_candidate_history(&mut self) {
        self.candidate_history = Panel::default();
        if !self.candidate_history_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let result = candidate_history(self.store.as_ref().unwrap().connection(), owner, chat);
        match result {
            Ok(rows) => {
                self.candidate_history = Panel {
                    scope: Some((owner, chat)),
                    rows,
                    review: None,
                    resume: ResumePanel::default(),
                }
            }
            Err(_) => self.job_notice = Some("Candidate history unavailable or changed.".into()),
        }
    }
    pub fn inspect_candidate_history(&mut self, source: i64) {
        self.candidate_history.review = None;
        if !self.candidate_history_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        if self.candidate_history.scope != Some((owner, chat)) {
            return;
        }
        match inspect_candidate(
            self.store.as_ref().unwrap().connection(),
            owner,
            chat,
            source,
        ) {
            Ok(r) => self.candidate_history.review = Some(r),
            Err(_) => {
                self.job_notice =
                    Some("Exact candidate revision unavailable; inspect again.".into())
            }
        }
    }
    pub fn confirm_candidate_restore(&mut self, nonce: &str) {
        if !self
            .candidate_history
            .review
            .as_ref()
            .is_some_and(|r| r.nonce == nonce)
        {
            return;
        }
        let Some(review) = self.candidate_history.review.take() else {
            return;
        };
        if !self.candidate_history_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| restore_candidate(tx, owner, chat, &review, nonce));
        self.candidate_history = Panel::default();
        self.refresh_library();
        self.job_notice=Some(if result.is_ok() { "Historical profile restored as a new revision. Existing drafts, answers and ATS evidence remain pinned to historical inputs and are stale. No automatic preparation or extraction." } else { "Restore rejected: scope, snapshots, expiry or one-use review changed. Inspect again." }.into());
    }
}

#[cfg(test)]
mod candidate_history_tests {
    use super::*;
    fn fixture() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE bots(id INTEGER PRIMARY KEY);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
            INSERT INTO bots VALUES(1),(2); INSERT INTO chats VALUES(10,1),(20,2);
            CREATE TABLE agent_runs(id INTEGER PRIMARY KEY,payload TEXT,status TEXT);
            CREATE TABLE local_job_shortlist_receipts(id INTEGER PRIMARY KEY);
            CREATE TABLE source_observations(record_id INTEGER,run_id INTEGER,PRIMARY KEY(record_id,run_id));").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        crate::local_ats::migrate(&c).unwrap();
        crate::ats_backend::migrate(&c).unwrap();
        c.execute(
            "INSERT INTO job_candidate_versions(facts) VALUES(?)",
            [r#"["Old","","Rust","","","",""]"#],
        )
        .unwrap();
        c.execute(
            "INSERT INTO job_candidate_versions(facts) VALUES(?)",
            [r#"["Current","","SQL","","","","","Summary"]"#],
        )
        .unwrap();
        c
    }
    fn review(c: &Connection) -> CandidateReview {
        let mut r = inspect_candidate(c, 1, 10, 1).unwrap();
        r.nonce = "synthetic-candidate-review".into();
        r
    }
    fn restore(c: &mut Connection, r: &CandidateReview) -> rusqlite::Result<i64> {
        let tx = c.transaction()?;
        let id = restore_candidate(&tx, 1, 10, r, &r.nonce)?;
        tx.commit()?;
        Ok(id)
    }
    #[test]
    fn append_legacy_restore_preserves_pinned_inputs_and_lineage() {
        let mut c = fixture();
        c.execute_batch("INSERT INTO job_resume_versions(id,bot_id,library_id,name,sha256) VALUES(1,1,1,'Synthetic',printf('%064d',0));
            INSERT INTO source_observations VALUES(1,1);
            INSERT INTO job_application_drafts(id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status) VALUES(1,1,1,1,2,1,'synthetic','Synthetic','synthetic','queued');
            INSERT INTO job_field_reviews VALUES(1,3,'[]',1);").unwrap();
        let pinned = |c: &Connection| -> (i64, i64, String, i64) {
            c.query_row("SELECT d.candidate_version,f.revision,f.fields,f.reviewed FROM job_application_drafts d JOIN job_field_reviews f ON f.draft_id=d.id",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap()
        };
        let mut answer = jobs::Field::new("name", true);
        answer.answer = Some("Current".into());
        answer.confirmed = true;
        c.execute(
            "UPDATE job_field_reviews SET fields=? WHERE draft_id=1",
            [encode(&[answer])],
        )
        .unwrap();
        c.execute_batch("INSERT INTO ats_reviewed_manifests VALUES(1,1,1,'synthetic-digest','synthetic historical manifest','fixture_validated','synthetic-action');
            INSERT INTO local_ats_transfers VALUES(1,1,'synthetic-digest','synthetic-intent','synthetic pinned manifest','submitted','synthetic review','synthetic fixture receipt');
            INSERT INTO local_ats_actions VALUES(1,'submit','synthetic-request','completed','synthetic fixture receipt');").unwrap();
        let evidence = |c: &Connection| -> Vec<String> {
            ["SELECT json_array(id,bot_id,draft_id,digest,manifest,status,action) FROM ats_reviewed_manifests",
             "SELECT json_array(id,owner,digest,intent,manifest,status,review,receipt) FROM local_ats_transfers",
             "SELECT json_array(transfer,action,request,status,receipt) FROM local_ats_actions"]
                .into_iter().map(|sql| c.query_row(sql,[],|r|r.get(0)).unwrap()).collect()
        };
        let before_evidence = evidence(&c);
        let before = pinned(&c);
        let r = review(&c);
        assert_eq!(r.source.facts[2], "Rust");
        assert_eq!(r.source.facts[7], "");
        let raw = candidate_raw(&c, 1).unwrap();
        let id = restore(&mut c, &r).unwrap();
        assert_eq!(id, 3);
        assert_eq!(candidate(&c).unwrap().unwrap().facts, r.source.facts);
        assert_eq!(candidate_raw(&c, 1).unwrap(), raw);
        assert_eq!(pinned(&c), before);
        assert_eq!(evidence(&c), before_evidence);
        assert!(removal(&c, 1, RemovalKind::CandidateHistory).is_err());
        assert_ne!(before.0, id);
        assert!(restore(&mut c, &r).is_err());
        let rows = candidate_history(&c, 1, 10).unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].provenance.contains("restore of #1"));
        let tuple:(i64,i64,i64,i64)=c.query_row("SELECT candidate_version,base_version,source_version,owner FROM job_candidate_restores",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!(tuple, (3, 2, 1, 1));
    }
    #[test]
    fn stale_current_target_and_deleted_source_fail_without_append() {
        for sql in [
            "UPDATE job_candidate_versions SET facts='[\"Changed\",\"\",\"\",\"\",\"\",\"\",\"\"]' WHERE id=2",
            "UPDATE job_candidate_versions SET facts='[\"Changed\",\"\",\"\",\"\",\"\",\"\",\"\"]' WHERE id=1",
            "DELETE FROM job_candidate_versions WHERE id=1",
            // Semantic equality is insufficient: exact legacy source bytes are bound.
            "UPDATE job_candidate_versions SET facts='[\"Old\",\"\",\"Rust\",\"\",\"\",\"\",\"\",\"\"]' WHERE id=1",
        ] {
            let mut c = fixture();
            let r = review(&c);
            c.execute_batch(sql).unwrap();
            assert!(restore(&mut c, &r).is_err());
            assert_eq!(
                c.query_row("SELECT count(*) FROM job_candidate_restores", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
            assert_eq!(
                c.query_row("SELECT max(id) FROM job_candidate_versions", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                2
            );
        }
    }
    #[test]
    fn cross_scope_archived_expired_wrong_nonce_and_current_selection_reject() {
        let mut c = fixture();
        let r = review(&c);
        assert!(candidate_history(&c, 2, 10).is_err());
        assert!(r.valid(&c, 2, 20).is_err());
        assert!(r.valid(&c, 1, 20).is_err());
        {
            let tx = c.transaction().unwrap();
            assert!(restore_candidate(&tx, 2, 20, &r, &r.nonce).is_err());
            assert!(restore_candidate(&tx, 1, 10, &r, "wrong-nonce").is_err());
        }
        let mut expired = r.clone();
        expired.issued = std::time::Instant::now() - std::time::Duration::from_secs(301);
        assert!(restore(&mut c, &expired).is_err());
        let current = inspect_candidate(&c, 1, 10, 2).unwrap();
        assert!(restore(&mut c, &current).is_err());
        c.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(restore(&mut c, &r).is_err());
        assert!(candidate_history(&c, 1, 10).is_err());
    }
    #[test]
    fn invalid_historical_shape_is_never_disclosed() {
        let c = fixture();
        for raw in [
            "[]",
            r#"["", "", "", "", "", "", ""]"#,
            r#"["Name",null,"","","","",""]"#,
        ] {
            c.execute(
                "UPDATE job_candidate_versions SET facts=? WHERE id=1",
                [raw],
            )
            .unwrap();
            assert!(inspect_candidate(&c, 1, 10, 1).is_err());
        }
    }
    #[test]
    fn upgrade_preserves_legacy_and_version_cap_never_prunes() {
        let mut c = fixture();
        let old = candidate_raw(&c, 1).unwrap();
        c.execute("DROP TABLE job_candidate_restores", []).unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(candidate_raw(&c, 1).unwrap(), old);
        while c
            .query_row("SELECT count(*) FROM job_candidate_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
            < MAX_VERSIONS
        {
            c.execute("INSERT INTO job_candidate_versions(facts) SELECT facts FROM job_candidate_versions WHERE id=2",[]).unwrap();
        }
        let r = review(&c);
        assert!(restore(&mut c, &r).is_err());
        assert_eq!(candidate_history(&c, 1, 10).unwrap().len(), 200);
        assert_eq!(candidate_raw(&c, 1).unwrap(), old);
    }
    #[test]
    fn removal_covers_restore_metadata_without_retaining_duplicate_facts() {
        let mut c = fixture();
        let r = review(&c);
        restore(&mut c, &r).unwrap();
        let removal = removal(&c, 1, RemovalKind::CandidateHistory).unwrap();
        assert_eq!(removal.rows, 3);
        let tx = c.transaction().unwrap();
        remove_reviewed(&tx, 1, &removal).unwrap();
        tx.commit().unwrap();
        for table in ["job_candidate_versions", "job_candidate_restores"] {
            assert_eq!(
                c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        assert!(r.valid(&c, 1, 10).is_err());
    }
    #[test]
    fn additive_migration_and_restart_retain_lineage_and_deny_replay() {
        let mut c = fixture();
        let r = review(&c);
        restore(&mut c, &r).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "tara-candidate-history-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("synthetic.sqlite3");
        c.execute("VACUUM INTO ?", [path.to_str().unwrap()])
            .unwrap();
        drop(c);
        let mut restarted = Connection::open(&path).unwrap();
        let tx = restarted.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(Panel::default().review.is_none());
        assert!(
            candidate_history(&restarted, 1, 10).unwrap()[0]
                .provenance
                .contains("restore of #1")
        );
        assert!(restore(&mut restarted, &r).is_err());
        let mut fresh = inspect_candidate(&restarted, 1, 10, 1).unwrap();
        fresh.nonce = r.nonce;
        assert!(restore(&mut restarted, &fresh).is_err());
        drop(restarted);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}

/// Metadata only: no resume bodies, paths, extraction, exports or provider actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeMetadata {
    pub selection: Resume,
    pub created: String,
    pub restored_from: Option<i64>,
    pub based_on: Option<i64>,
    lineage_snapshot: String,
}
#[derive(Default)]
pub struct ResumePanel {
    pub scope: Option<(i64, i64)>,
    pub rows: Vec<ResumeMetadata>,
    pub review: Option<ResumeReview>,
}
/// Private snapshots prevent callers from changing the reviewed target or fence.
#[derive(Clone, Debug)]
pub struct ResumeReview {
    owner: i64,
    chat: i64,
    current: ResumeMetadata,
    source: ResumeMetadata,
    nonce: String,
    issued: std::time::Instant,
}
impl ResumeReview {
    pub fn current(&self) -> &ResumeMetadata {
        &self.current
    }
    pub fn source(&self) -> &ResumeMetadata {
        &self.source
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    pub fn already_selected(&self) -> bool {
        let a = &self.current.selection;
        let b = &self.source.selection;
        a.id == b.id || (a.library_id == b.library_id && a.name == b.name && a.sha256 == b.sha256)
    }
    pub fn valid(&self, c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<()> {
        candidate_scope(c, owner, chat)?;
        if self.owner != owner
            || self.chat != chat
            || self.issued.elapsed() >= std::time::Duration::from_secs(300)
            || resume_row(c, owner)?.as_ref().map(|r| r.id) != Some(self.current.selection.id)
            || resume_metadata(c, owner, self.current.selection.id)? != self.current
            || resume_metadata(c, owner, self.source.selection.id)? != self.source
            || !self.source.selection.available
            || c.query_row(
                "SELECT EXISTS(SELECT 1 FROM job_resume_restores WHERE nonce=?)",
                [&self.nonce],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid());
        }
        Ok(())
    }
}
fn resume_metadata(c: &Connection, owner: i64, id: i64) -> rusqlite::Result<ResumeMetadata> {
    let mut row = c.query_row("SELECT v.id,v.bot_id,v.library_id,v.name,v.sha256,v.created_at,r.source_version,r.base_version,json_array(r.resume_version,r.base_version,r.source_version,r.owner,r.chat,r.nonce,r.base_digest,r.source_digest,r.created_at) FROM job_resume_versions v LEFT JOIN job_resume_restores r ON r.resume_version=v.id WHERE v.bot_id=? AND v.id=? AND length(CAST(v.name AS BLOB)) BETWEEN 1 AND 1024 AND length(v.sha256)=64 AND length(CAST(v.created_at AS BLOB))<=128 AND (r.resume_version IS NULL OR (r.owner=v.bot_id AND length(CAST(r.nonce AS BLOB))<=128 AND length(r.base_digest)=64 AND length(r.source_digest)=64 AND length(CAST(r.created_at AS BLOB))<=128))", params![owner,id], |r| Ok(ResumeMetadata {
        selection: Resume {id:r.get(0)?,bot:r.get(1)?,library_id:r.get(2)?,name:r.get(3)?,sha256:r.get(4)?,available:false},
        created:r.get(5)?, restored_from:r.get(6)?,based_on:r.get(7)?,lineage_snapshot:r.get(8)?,
    }))?;
    let s = &mut row.selection;
    if s.id <= 0
        || s.library_id <= 0
        || !s.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || s.name.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    s.available = if let Some((name, bytes)) = library_text(c, owner, s.library_id)? {
        name == s.name
            && std::str::from_utf8(&bytes).is_ok_and(|t| !t.trim().is_empty() && !t.contains('\0'))
            && resume_hash(c, owner, s.library_id, &bytes).is_ok_and(|h| h == s.sha256)
    } else {
        false
    };
    Ok(row)
}
/// Exact owner only, newest first, bounded by the existing 200-version quota.
/// Availability is present-time byte verification, never inferred from a name.
pub fn resume_history(
    c: &Connection,
    owner: i64,
    chat: i64,
) -> rusqlite::Result<Vec<ResumeMetadata>> {
    candidate_scope(c, owner, chat)?;
    let mut q =
        c.prepare("SELECT id FROM job_resume_versions WHERE bot_id=? ORDER BY id DESC LIMIT 200")?;
    let ids = q
        .query_map([owner], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ids.into_iter()
        .map(|id| resume_metadata(c, owner, id))
        .collect()
}
/// Explicit metadata preview. Unavailable history remains inspectable but cannot restore.
pub fn inspect_resume(
    c: &Connection,
    owner: i64,
    chat: i64,
    source: i64,
) -> rusqlite::Result<ResumeReview> {
    candidate_scope(c, owner, chat)?;
    let current = resume_row(c, owner)?.ok_or_else(invalid)?;
    Ok(ResumeReview {
        owner,
        chat,
        current: resume_metadata(c, owner, current.id)?,
        source: resume_metadata(c, owner, source)?,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: std::time::Instant::now(),
    })
}
/// Call inside the store's revision-checked write transaction. A new selection
/// invalidates current-input checks, while all draft and ATS pins stay untouched.
pub fn restore_resume(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &ResumeReview,
    nonce: &str,
) -> rusqlite::Result<i64> {
    review.valid(tx, owner, chat)?;
    if nonce != review.nonce
        || review.already_selected()
        || tx.query_row(
            "SELECT count(*) FROM job_resume_versions WHERE bot_id=?",
            [owner],
            |r| r.get::<_, i64>(0),
        )? >= MAX_VERSIONS
    {
        return Err(invalid());
    }
    // A savepoint also prevents an orphan selection if a caller catches a SQL
    // error and commits its outer transaction instead of rolling it back.
    tx.execute_batch("SAVEPOINT resume_restore_append")?;
    let result = (|| {
        let s = &review.source.selection;
        tx.execute(
            "INSERT INTO job_resume_versions(bot_id,library_id,name,sha256) VALUES(?,?,?,?)",
            params![owner, s.library_id, s.name, s.sha256],
        )?;
        let id = tx.last_insert_rowid();
        let snapshot_digest = |m: &ResumeMetadata| -> rusqlite::Result<String> {
            Ok(crate::library::digest(
                serde_json::to_vec(&(
                    m.selection.id,
                    m.selection.bot,
                    m.selection.library_id,
                    &m.selection.name,
                    &m.selection.sha256,
                    &m.created,
                    m.restored_from,
                    m.based_on,
                    &m.lineage_snapshot,
                ))
                .map_err(|_| invalid())?
                .as_slice(),
            ))
        };
        tx.execute("INSERT INTO job_resume_restores(resume_version,base_version,source_version,owner,chat,nonce,base_digest,source_digest) VALUES(?,?,?,?,?,?,?,?)", params![id,review.current.selection.id,s.id,owner,chat,nonce,snapshot_digest(&review.current)?,snapshot_digest(&review.source)?])?;
        Ok(id)
    })();
    match result {
        Ok(id) => {
            tx.execute_batch("RELEASE resume_restore_append")?;
            Ok(id)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO resume_restore_append; RELEASE resume_restore_append")?;
            Err(e)
        }
    }
}
impl crate::app::State {
    pub fn open_resume_history(&mut self) {
        self.candidate_history.resume = ResumePanel::default();
        if !self.candidate_history_ready() {
            return;
        }
        let scope = (self.active_bot_id(), self.current().id);
        match resume_history(self.store.as_ref().unwrap().connection(), scope.0, scope.1) {
            Ok(rows) => {
                self.candidate_history.resume = ResumePanel {
                    scope: Some(scope),
                    rows,
                    review: None,
                }
            }
            Err(_) => {
                self.job_notice = Some("Resume selection history unavailable or changed.".into())
            }
        }
    }
    pub fn inspect_resume_history(&mut self, source: i64) {
        self.candidate_history.resume.review = None;
        if !self.candidate_history_ready() {
            return;
        }
        let scope = (self.active_bot_id(), self.current().id);
        if self.candidate_history.resume.scope != Some(scope) {
            return;
        }
        match inspect_resume(
            self.store.as_ref().unwrap().connection(),
            scope.0,
            scope.1,
            source,
        ) {
            Ok(r) => self.candidate_history.resume.review = Some(r),
            Err(_) => {
                self.job_notice = Some("Exact resume selection unavailable; inspect again.".into())
            }
        }
    }
    pub fn confirm_resume_restore(&mut self, nonce: &str) {
        if !self
            .candidate_history
            .resume
            .review
            .as_ref()
            .is_some_and(|r| r.nonce() == nonce)
        {
            return;
        }
        let Some(review) = self.candidate_history.resume.review.take() else {
            return;
        };
        if !self.candidate_history_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| restore_resume(tx, owner, chat, &review, nonce));
        self.candidate_history.resume = ResumePanel::default();
        self.refresh_library();
        self.job_notice = Some(if result.is_ok() {
            "Historical resume restored as a NEW selection. Existing drafts and evidence retain their pinned inputs; review recovery separately. No extraction or external action."
        } else { "Restore rejected: exact file, scope, current selection, expiry, capacity or one-use review changed. Inspect again." }.into());
    }
}
/// Lead UI hook: mount in the existing Library preparation card with
/// `.child(crate::job_store::resume_history_card(s, k))`. No separate workspace.
pub fn resume_history_card(s: &crate::app::State, k: &rune_kit::Kit) -> rune::El {
    use crate::app::State;
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let detail = |v: String| {
        text(v)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap_anywhere()
    };
    let mut card = col()
        .key("resume-history-card")
        .w_full()
        .min_w(0.)
        .gap(8.)
        .child(
            Button::new("Inspect resume selection history")
                .variant(ButtonVariant::Outline)
                .disabled(s.current().archived || s.job_edit.is_some())
                .on_press(State::open_resume_history)
                .build(k)
                .key("resume-history-open"),
        );
    let p = &s.candidate_history.resume;
    let owner = s.active_bot_id();
    let chat = s.current().id;
    if p.scope != Some((owner, chat)) || s.current().archived {
        return card;
    }
    card = card.child(detail("Exact owner selection metadata · newest first · at most 200. File bytes are never shown or recreated. Restore requires separate confirmation within five minutes.".into()));
    for m in &p.rows {
        let r = &m.selection;
        let id = r.id;
        card = card.child(detail(format!("Selection #{id} · {} · {} · Library #{} · {}\nComposite/text SHA-256: {}\nPresent file at inspection: {} · Restore source {:?} · Base {:?}",if s.job_data.resume.as_ref().is_some_and(|current| current.id == id && current.bot == owner) {"current"} else {"historical"},m.created,r.library_id,r.name,r.sha256,if r.available {"available"} else {"unavailable or changed"},m.restored_from,m.based_on)))
            .child(Button::new(format!("Preview exact resume selection #{id}")).on_press(move |s: &mut State| s.inspect_resume_history(id)).build(k).key(format!("resume-history-{id}")));
    }
    if let Some(r) = &p.review {
        let valid = s
            .store
            .as_ref()
            .is_some_and(|store| r.valid(store.connection(), owner, chat).is_ok());
        // Preview includes both exact snapshots even when bytes are unavailable.
        card = card.child(detail(format!("Reviewed owner #{owner} / chat #{chat} · Current selection #{} → historical #{}\nCurrent Library #{} · {} · {}\nSelected Library #{} · {} · {}\n{}",r.current.selection.id,r.source.selection.id,r.current.selection.library_id,r.current.selection.name,r.current.selection.sha256,r.source.selection.library_id,r.source.selection.name,r.source.selection.sha256,if r.already_selected() {"Already selected; no new version."} else if valid {"Confirm creates a NEW selection; pinned drafts remain historical."} else {"Unavailable, expired or changed. Inspect again; restoration is disabled."})));
        let nonce = r.nonce.clone();
        card = card.child(
            Button::new("Confirm restore as NEW resume selection")
                .disabled(!valid || r.already_selected())
                .on_press(move |s: &mut State| s.confirm_resume_restore(&nonce))
                .build(k)
                .key("resume-history-confirm"),
        );
    }
    card.child(
        Button::new("Close resume history")
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.candidate_history.resume = ResumePanel::default())
            .build(k)
            .key("resume-history-close"),
    )
}

#[cfg(test)]
mod resume_history_tests {
    use super::*;
    fn fixture() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(1),(2);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO chats VALUES(10,1),(11,1),(20,2);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
            CREATE TABLE agent_runs(id INTEGER PRIMARY KEY,bot_id INTEGER,payload TEXT,status TEXT);
            CREATE TABLE local_job_shortlist_receipts(id INTEGER PRIMARY KEY);
            CREATE TABLE source_observations(record_id INTEGER,run_id INTEGER,PRIMARY KEY(record_id,run_id));").unwrap();
        let tx = c.transaction().unwrap();
        crate::library::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        crate::local_ats::migrate(&c).unwrap();
        crate::ats_backend::migrate(&c).unwrap();
        // Same names deliberately: identity and bytes, never name lookup.
        c.execute("INSERT INTO local_library(id,bot_id,name,kind,body,width,height) VALUES(1,1,'Resume','text',?,0,0)", [b"Old synthetic text".as_slice()]).unwrap();
        c.execute("INSERT INTO local_library(id,bot_id,name,kind,body,width,height) VALUES(2,1,'Resume','text',?,0,0)", [b"Current synthetic text".as_slice()]).unwrap();
        c.execute("INSERT INTO local_library(id,bot_id,name,kind,body,width,height) VALUES(3,2,'Resume','text',?,0,0)", [b"Old synthetic text".as_slice()]).unwrap();
        let bytes = b"synthetic original, no actual PDF";
        c.execute(
            "INSERT INTO library_original_documents VALUES(1,'Resume.pdf',?,?,?)",
            params![
                bytes.as_slice(),
                crate::library::digest(bytes),
                crate::library::digest(b"Old synthetic text")
            ],
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        select_resume(&tx, 1, 1).unwrap();
        select_resume(&tx, 1, 2).unwrap();
        select_resume(&tx, 2, 3).unwrap();
        tx.commit().unwrap();
        c
    }
    fn restore(c: &mut Connection, r: &ResumeReview) -> rusqlite::Result<i64> {
        let tx = c.transaction()?;
        let id = restore_resume(&tx, 1, 10, r, r.nonce())?;
        tx.commit()?;
        Ok(id)
    }
    fn count(c: &Connection) -> i64 {
        c.query_row(
            "SELECT count(*) FROM job_resume_versions WHERE bot_id=1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }
    fn original(c: &Connection) -> String {
        c.query_row("SELECT json_array(library_id,name,hex(body),sha256,text_sha256) FROM library_original_documents WHERE library_id=1",[],|r|r.get(0)).unwrap()
    }
    #[test]
    fn exact_original_restore_appends_lineage_preserves_files_and_pinned_draft() {
        let mut c = fixture();
        c.execute_batch("INSERT INTO job_candidate_versions(facts) VALUES('[\"Synthetic\",\"\",\"\",\"\",\"\",\"\",\"\"]');
            INSERT INTO source_observations VALUES(1,1);
            INSERT INTO job_application_drafts(id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status) VALUES(1,1,1,1,1,2,'synthetic','Synthetic','synthetic','queued');
            INSERT INTO job_field_reviews VALUES(1,1,'[]',0);").unwrap();
        let before = current_draft(&c, 1, 1).unwrap();
        let bytes_before = original(&c);
        let rows = resume_history(&c, 1, 10).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].selection.id, 2);
        assert!(rows.iter().all(|r| r.selection.available));
        assert_eq!(
            rows[1].selection.sha256,
            crate::library::digest(
                format!(
                    "original:{};text:{}",
                    crate::library::digest(b"synthetic original, no actual PDF"),
                    crate::library::digest(b"Old synthetic text")
                )
                .as_bytes()
            )
        );
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        let id = restore(&mut c, &r).unwrap();
        let current = resume_row(&c, 1).unwrap().unwrap();
        assert_eq!(current.id, id);
        assert_eq!(current.library_id, 1);
        assert_eq!(current.sha256, r.source.selection.sha256);
        assert!(current.available);
        assert_eq!(original(&c), bytes_before);
        assert_eq!(current_draft(&c, 1, 1).unwrap(), before);
        assert_ne!(before.resume_version, current.id);
        let lineage:(i64,i64,i64,i64,i64,String,String) = c.query_row("SELECT resume_version,base_version,source_version,owner,chat,base_digest,source_digest FROM job_resume_restores",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).unwrap();
        assert_eq!(
            (lineage.0, lineage.1, lineage.2, lineage.3, lineage.4),
            (id, 2, 1, 1, 10)
        );
        assert_eq!((lineage.5.len(), lineage.6.len()), (64, 64));
        assert!(restore(&mut c, &r).is_err());
        assert!(removal(&c, 1, RemovalKind::ResumeSelections).is_err());
        assert_eq!(resume_history(&c, 1, 10).unwrap()[0].restored_from, Some(1));
    }
    #[test]
    fn missing_tampered_original_or_text_and_same_name_replacement_never_restore() {
        for sql in [
            "DELETE FROM local_library WHERE id=1",
            "UPDATE local_library SET body=x'6368616e676564' WHERE id=1",
            "UPDATE local_library SET name='Renamed' WHERE id=1",
            "UPDATE library_original_documents SET body=x'6368616e676564' WHERE library_id=1",
            "UPDATE library_original_documents SET sha256=printf('%064d',0) WHERE library_id=1",
            "DELETE FROM library_original_documents WHERE library_id=1",
        ] {
            let mut c = fixture();
            let r = inspect_resume(&c, 1, 10, 1).unwrap();
            c.execute_batch(sql).unwrap();
            assert!(restore(&mut c, &r).is_err(), "{sql}");
            let rows = resume_history(&c, 1, 10).unwrap();
            assert!(!rows[1].selection.available, "{sql}");
            let fresh = inspect_resume(&c, 1, 10, 1).unwrap();
            assert!(restore(&mut c, &fresh).is_err());
            assert_eq!(count(&c), 2);
        }
    }
    #[test]
    fn plain_text_restore_and_restore_away_from_unavailable_current() {
        let mut c = fixture();
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        restore(&mut c, &r).unwrap();
        let text = inspect_resume(&c, 1, 10, 2).unwrap();
        assert_eq!(
            text.source.selection.sha256,
            crate::library::digest(b"Current synthetic text")
        );
        restore(&mut c, &text).unwrap();
        c.execute("DELETE FROM local_library WHERE id=2", [])
            .unwrap();
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        assert!(!r.current.selection.available);
        assert!(r.source.selection.available);
        restore(&mut c, &r).unwrap();
        assert_eq!(resume_row(&c, 1).unwrap().unwrap().library_id, 1);
    }
    #[test]
    fn restored_lineage_tamper_and_invalid_metadata_reject_review() {
        for sql in [
            "UPDATE job_resume_restores SET nonce='changed'",
            "UPDATE job_resume_restores SET chat=11",
            "UPDATE job_resume_restores SET source_digest=printf('%064d',0)",
            "UPDATE job_resume_restores SET created_at='changed'",
            "DELETE FROM job_resume_restores",
        ] {
            let mut c = fixture();
            let r = inspect_resume(&c, 1, 10, 1).unwrap();
            restore(&mut c, &r).unwrap();
            let r = inspect_resume(&c, 1, 10, 2).unwrap();
            c.execute_batch(sql).unwrap();
            assert!(restore(&mut c, &r).is_err(), "{sql}");
            assert_eq!(count(&c), 3);
        }
        let c = fixture();
        c.execute(
            "UPDATE job_resume_versions SET name=printf('%01025d',0) WHERE id=1",
            [],
        )
        .unwrap();
        assert!(resume_history(&c, 1, 10).is_err());
        assert!(inspect_resume(&c, 1, 10, 1).is_err());
    }
    #[test]
    fn stale_row_current_selection_and_archive_reject_without_append() {
        for sql in [
            "UPDATE job_resume_versions SET name='Changed' WHERE id=1",
            "UPDATE job_resume_versions SET sha256=printf('%064d',0) WHERE id=1",
            "UPDATE job_resume_versions SET created_at='changed' WHERE id=1",
            "UPDATE job_resume_versions SET library_id=2 WHERE id=1",
            "UPDATE job_resume_versions SET name='Changed' WHERE id=2",
            "UPDATE job_resume_versions SET created_at='changed' WHERE id=2",
            "DELETE FROM job_resume_versions WHERE id=1",
            "INSERT INTO job_resume_versions(bot_id,library_id,name,sha256) SELECT bot_id,library_id,name,sha256 FROM job_resume_versions WHERE id=2",
            "INSERT INTO archived_conversations VALUES(10)",
        ] {
            let mut c = fixture();
            let r = inspect_resume(&c, 1, 10, 1).unwrap();
            c.execute_batch(sql).unwrap();
            let n = count(&c);
            assert!(restore(&mut c, &r).is_err(), "{sql}");
            assert_eq!(count(&c), n);
            assert_eq!(
                c.query_row("SELECT count(*) FROM job_resume_restores", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
    }
    #[test]
    fn exact_scope_expiry_nonce_and_already_selected_are_required() {
        let mut c = fixture();
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        assert!(resume_history(&c, 2, 10).is_err());
        assert!(inspect_resume(&c, 1, 10, 3).is_err());
        assert!(r.valid(&c, 2, 20).is_err());
        assert!(r.valid(&c, 1, 11).is_err());
        let tx = c.transaction().unwrap();
        assert!(restore_resume(&tx, 2, 20, &r, r.nonce()).is_err());
        assert!(restore_resume(&tx, 1, 11, &r, r.nonce()).is_err());
        assert!(restore_resume(&tx, 1, 10, &r, "wrong").is_err());
        tx.rollback().unwrap();
        let mut expired = r.clone();
        expired.issued = std::time::Instant::now() - std::time::Duration::from_secs(300);
        assert!(restore(&mut c, &expired).is_err());
        let current = inspect_resume(&c, 1, 10, 2).unwrap();
        assert!(current.already_selected());
        assert!(restore(&mut c, &current).is_err());
        restore(&mut c, &r).unwrap();
        let equivalent = inspect_resume(&c, 1, 10, 1).unwrap();
        assert!(equivalent.already_selected());
        assert!(restore(&mut c, &equivalent).is_err());
    }
    #[test]
    fn cap_is_per_owner_bounded_inventory_and_failed_lineage_leaves_no_orphan() {
        let mut c = fixture();
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        c.execute_batch("CREATE TRIGGER synthetic_fail_lineage BEFORE INSERT ON job_resume_restores BEGIN SELECT RAISE(ABORT,'synthetic'); END;").unwrap();
        // Deliberately commit the outer transaction after a caught insertion error.
        let tx = c.transaction().unwrap();
        assert!(restore_resume(&tx, 1, 10, &r, r.nonce()).is_err());
        tx.commit().unwrap();
        assert_eq!(count(&c), 2);
        c.execute_batch("DROP TRIGGER synthetic_fail_lineage")
            .unwrap();
        while count(&c) < MAX_VERSIONS {
            c.execute("INSERT INTO job_resume_versions(bot_id,library_id,name,sha256) SELECT bot_id,library_id,name,sha256 FROM job_resume_versions WHERE id=2",[]).unwrap();
        }
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        assert!(restore(&mut c, &r).is_err());
        assert_eq!(resume_history(&c, 1, 10).unwrap().len(), 200);
        assert_eq!(resume_history(&c, 2, 20).unwrap().len(), 1);
        assert_eq!(count(&c), MAX_VERSIONS);
    }
    #[test]
    fn existing_extraction_dependency_and_active_run_deletion_fences_remain() {
        let mut c = fixture();
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        restore(&mut c, &r).unwrap();
        c.execute_batch(
            "INSERT INTO agent_runs VALUES(1,1,'TARA_RESUME_EXTRACT_V1 synthetic','awaiting')",
        )
        .unwrap();
        assert!(removal(&c, 1, RemovalKind::ResumeSelections).is_err());
        c.execute_batch("UPDATE agent_runs SET status='completed';
            INSERT INTO job_candidate_versions(facts) VALUES('[\"Synthetic\",\"\",\"\",\"\",\"\",\"\",\"\"]');
            INSERT INTO job_candidate_extractions VALUES(1,1,1);").unwrap();
        assert!(removal(&c, 1, RemovalKind::ResumeSelections).is_err());
        assert_eq!(count(&c), 3);
        assert_eq!(
            c.query_row("SELECT count(*) FROM job_resume_restores", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn additive_migration_reopen_replay_and_authorized_deletion_clean_lineage() {
        let mut c = fixture();
        c.execute_batch("DROP TABLE job_resume_restores").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        let r = inspect_resume(&c, 1, 10, 1).unwrap();
        restore(&mut c, &r).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "tara-resume-history-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("synthetic.sqlite3");
        c.execute("VACUUM INTO ?", [path.to_str().unwrap()])
            .unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(ResumePanel::default().review.is_none());
        assert_eq!(resume_history(&c, 1, 10).unwrap()[0].restored_from, Some(1));
        assert!(restore(&mut c, &r).is_err());
        // Force original nonce into an otherwise fresh eligible review: durable replay fence.
        let mut fresh = inspect_resume(&c, 1, 10, 2).unwrap();
        fresh.nonce = r.nonce.clone();
        assert!(restore(&mut c, &fresh).is_err());
        let before_original = original(&c);
        let removal = removal(&c, 1, RemovalKind::ResumeSelections).unwrap();
        c.execute_batch("UPDATE job_resume_restores SET chat=11")
            .unwrap();
        let tx = c.transaction().unwrap();
        assert!(remove_reviewed(&tx, 1, &removal).is_err());
        tx.rollback().unwrap();
        let removal = super::removal(&c, 1, RemovalKind::ResumeSelections).unwrap();
        let tx = c.transaction().unwrap();
        remove_reviewed(&tx, 1, &removal).unwrap();
        tx.commit().unwrap();
        assert_eq!(count(&c), 0);
        assert_eq!(
            c.query_row("SELECT count(*) FROM job_resume_restores", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(resume_history(&c, 2, 20).unwrap().len(), 1);
        assert_eq!(original(&c), before_original);
        assert!(r.valid(&c, 1, 10).is_err());
        assert_eq!(
            c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
            0
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

/// Reviewed local cancellation service and lead integration contract (C118-E/#90).
///
/// State: replace `job_cancel_confirm: Option<i64>` with `Option<cancellation::Review>`.
/// In Library's existing draft card call `preview` with active owner/current chat
/// and exact Draft, guarded by job_write_ready, !library_media and !current().archived.
/// Display `Review::evidence()`, nonce, LOCAL_ONLY and retained-evidence counts;
/// confirm with the submitted nonce and CURRENT owner/chat using intelligence_write.
/// Clear review on navigation, scope/selection/edit/refresh, success and failure.
/// Never reconstruct a review in the confirmation handler. Reload draft and history
/// after success; history errors mean unavailable, not empty/success. Show legacy
/// unknown explicitly. A receipt is historical even after reset or data removal.
///
/// Migration: `job_store::migrate` installs the additive tables/triggers. Lead must
/// AND `cancellation::ready` into Store's migration readiness predicate so existing
/// workspaces upgrade (core snapshot schema and Rune pins do not change).
/// The old Store::cancel_job entry point fails closed pending this integration.
/// Run matching app/worker versions; cancellation adds no external authority.
pub mod cancellation {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::time::{Duration, Instant};

    pub const LOCAL_ONLY: &str = "Cancel this local preparation only. No employer contact, submission or withdrawal of an actual application. Source, candidate/resume, answers and ATS evidence remain; unknown/submitted external work is unchanged.";
    pub const MAX_RECEIPTS: usize = 256;
    const MAX_TOTAL: i64 = 10_000;
    const MAX_EVIDENCE: usize = 1024;
    const MAX_ROW: usize = 262_144;

    pub(super) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        // No foreign keys: retained metadata must not block existing explicit
        // cancelled-draft/candidate/resume data rights or snapshot owner deletion.
        tx.execute_batch("CREATE TABLE IF NOT EXISTS job_draft_cancellations(
            nonce TEXT PRIMARY KEY CHECK(length(nonce)=32),
            owner INTEGER NOT NULL, chat INTEGER NOT NULL, draft INTEGER NOT NULL,
            field_revision INTEGER NOT NULL CHECK(field_revision>=0),
            metadata TEXT NOT NULL CHECK(length(CAST(metadata AS BLOB))<=8192),
            recorded_at INTEGER NOT NULL, digest TEXT NOT NULL CHECK(length(digest)=64),
            UNIQUE(owner,draft,field_revision));
            CREATE TRIGGER IF NOT EXISTS job_cancellation_no_update BEFORE UPDATE ON job_draft_cancellations BEGIN SELECT RAISE(ABORT,'immutable local cancellation receipt'); END;
            CREATE TRIGGER IF NOT EXISTS job_cancellation_no_delete BEFORE DELETE ON job_draft_cancellations BEGIN SELECT RAISE(ABORT,'immutable local cancellation receipt'); END;")
    }
    pub fn ready(c: &Connection) -> rusqlite::Result<bool> {
        let n: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE (type='table' AND name='job_draft_cancellations') OR (type='trigger' AND name IN ('job_cancellation_no_update','job_cancellation_no_delete'))", [], |r| r.get(0))?;
        Ok(n == 3 && c.prepare("SELECT nonce,owner,chat,draft,field_revision,metadata,recorded_at,digest FROM job_draft_cancellations LIMIT 0").is_ok())
    }
    fn hash<T: Serialize>(value: &T) -> rusqlite::Result<String> {
        Ok(crate::library::digest(
            &serde_json::to_vec(value).map_err(|_| invalid())?,
        ))
    }
    fn hex(s: &str, n: usize) -> bool {
        s.len() == n
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }
    // Every query returns exactly one canonical JSON column. Bound rows AND
    // returned byte length before retaining content. Keep only hashes in memory.
    fn rows(
        c: &Connection,
        sql: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> rusqlite::Result<Vec<String>> {
        let mut q = c.prepare(&format!(
            "SELECT substr(e,1,{}) FROM ({sql}) LIMIT {}",
            MAX_ROW + 1,
            MAX_EVIDENCE + 1
        ))?;
        let result = q
            .query_map(args, |r| {
                let raw: String = r.get(0)?;
                if raw.len() > MAX_ROW {
                    return Err(invalid());
                }
                Ok(crate::library::digest(raw.as_bytes()))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if result.len() > MAX_EVIDENCE {
            return Err(invalid());
        }
        Ok(result)
    }

    /// Exact IDs and opaque digests only. No name, contact, answers, URL, file
    /// paths, original resume bytes, manifest or raw receipt is copied here.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Evidence {
        pub owner: i64,
        pub chat: i64,
        pub draft: i64,
        pub source_record: i64,
        pub source_run: i64,
        pub candidate: i64,
        pub resume: i64,
        pub field_revision: i64,
        pub reviewed: bool,
        pub fields: usize,
        pub field_digest: String,
        pub preparation_digest: String,
        pub source_digest: String,
        pub candidate_digest: String,
        pub resume_digest: String,
        pub ats_digest: String,
        pub retained_transfers: usize,
        pub retained_actions: usize,
        pub retained_manifests: usize,
        pub retained_external_reviews: usize,
    }
    fn evidence(c: &Connection, owner: i64, chat: i64, d: &Draft) -> rusqlite::Result<Evidence> {
        candidate_scope(c, owner, chat)?;
        if d.bot != owner
            || d.status != jobs::Status::Queued
            || current_draft(c, owner, d.id)? != *d
        {
            return Err(invalid());
        }
        // Include exact raw preparation identity, field-review presence and reset
        // lineage, not just field answer digest/revision or a derived status label.
        let preparation = rows(
            c,
            "SELECT json_array(id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status,created_at) e FROM job_application_drafts WHERE id=?1 AND bot_id=?2",
            &[&d.id, &owner],
        )?;
        let fields = rows(
            c,
            "SELECT json_array(draft_id,revision,fields,reviewed) e FROM job_field_reviews WHERE draft_id=?1",
            &[&d.id],
        )?;
        let resets = rows(
            c,
            "SELECT json_array(draft_id,field_revision,old_candidate,old_resume,old_source,old_status,new_candidate,new_resume,new_source) e FROM job_preparation_revisions WHERE draft_id=?1 ORDER BY field_revision",
            &[&d.id],
        )?;
        // All observations for this listing include both the pin and any new
        // latest observation. Same-run source/digest/description edits invalidate.
        let source = rows(
            c,
            "SELECT json_array(r.id,r.bot_id,r.kind,r.adapter,r.board,r.external_id,o.id,o.run_id,o.title,o.location,o.url,o.raw_sha256,b.run_id,b.bot_id,b.adapter,b.board,b.source_url,b.body_sha256,b.completed_seq,b.fetched_at,b.saved_at,b.record_count,x.body,x.excerpt) e FROM source_records r JOIN source_observations o ON o.record_id=r.id JOIN source_batches b ON b.run_id=o.run_id LEFT JOIN source_job_descriptions x ON x.record_id=o.record_id AND x.run_id=o.run_id WHERE r.id=?1 AND r.bot_id=?2 ORDER BY b.completed_seq,o.id",
            &[&d.record_id, &owner],
        )?;
        if source.is_empty() {
            return Err(invalid());
        }
        let visibility = rows(
            c,
            "SELECT json_array(record_id,bot_id,hidden,revision) e FROM job_saved_visibility WHERE record_id=?1",
            &[&d.record_id],
        )?;
        let candidates = rows(
            c,
            "SELECT json_array(id,facts,created_at) e FROM job_candidate_versions WHERE id=?1 OR id=(SELECT max(id) FROM job_candidate_versions) ORDER BY id",
            &[&d.candidate_version],
        )?;
        let extraction = rows(
            c,
            "SELECT json_array(candidate_version,run_id,resume_version) e FROM job_candidate_extractions WHERE candidate_version=?1 OR candidate_version=(SELECT max(id) FROM job_candidate_versions) ORDER BY candidate_version",
            &[&d.candidate_version],
        )?;
        let restores = rows(
            c,
            "SELECT json_array(candidate_version,base_version,source_version,owner,chat,nonce,base_digest,source_digest,created_at) e FROM job_candidate_restores WHERE candidate_version=?1 OR candidate_version=(SELECT max(id) FROM job_candidate_versions) ORDER BY candidate_version",
            &[&d.candidate_version],
        )?;
        let resumes = rows(
            c,
            "SELECT json_array(id,bot_id,library_id,name,sha256,created_at) e FROM job_resume_versions WHERE bot_id=?1 AND (id=?2 OR id=(SELECT max(id) FROM job_resume_versions WHERE bot_id=?1)) ORDER BY id",
            &[&owner, &d.resume_version],
        )?;
        let resume_restores = rows(
            c,
            "SELECT json_array(resume_version,base_version,source_version,owner,chat,nonce,base_digest,source_digest,created_at) e FROM job_resume_restores WHERE resume_version=?1 OR resume_version=(SELECT max(id) FROM job_resume_versions WHERE bot_id=?2) ORDER BY resume_version",
            &[&d.resume_version, &owner],
        )?;
        let mut q = c.prepare("SELECT DISTINCT library_id FROM job_resume_versions WHERE bot_id=?1 AND (id=?2 OR id=(SELECT max(id) FROM job_resume_versions WHERE bot_id=?1)) ORDER BY library_id")?;
        let libraries = q
            .query_map(params![owner, d.resume_version], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut files = Vec::new();
        for id in libraries {
            // Missing Library copies remain cancellable; availability changes
            // during review invalidate. Original-byte hash verifies present data.
            let text = library_text(c, owner, id)?
                .map(|(name, body)| (name, crate::library::digest(&body)));
            let original = crate::library::original(c, owner, id)?
                .map(|(info, body)| (info.name, info.sha256, crate::library::digest(&body)));
            files.push(hash(&(id, text, original))?);
        }
        // Retain and bind ALL owner transfer/action evidence conservatively,
        // including unlinked legacy/corrupt/unknown/submitted manifests. This
        // local stop never interprets those records as external cancellation.
        let transfers = rows(
            c,
            "SELECT json_array(id,owner,digest,intent,manifest,status,review,receipt) e FROM local_ats_transfers WHERE owner=?1 ORDER BY id",
            &[&owner],
        )?;
        let actions = rows(
            c,
            "SELECT json_array(a.transfer,a.action,a.request,a.status,a.receipt) e FROM local_ats_actions a JOIN local_ats_transfers t ON t.id=a.transfer WHERE t.owner=?1 ORDER BY a.transfer,a.action",
            &[&owner],
        )?;
        let manifests = rows(
            c,
            "SELECT json_array(id,bot_id,draft_id,digest,manifest,status,action) e FROM ats_reviewed_manifests WHERE bot_id=?1 AND draft_id=?2 ORDER BY id",
            &[&owner, &d.id],
        )?;
        let external = rows(
            c,
            "SELECT json_array(id,owner,draft_id,employer,digest,reviewed_at) e FROM external_job_reviews WHERE owner=?1 AND draft_id=?2 ORDER BY id",
            &[&owner, &d.id],
        )?;
        Ok(Evidence {
            owner,
            chat,
            draft: d.id,
            source_record: d.record_id,
            source_run: d.source_run,
            candidate: d.candidate_version,
            resume: d.resume_version,
            field_revision: d.field_review.revision,
            reviewed: d.field_review.reviewed,
            fields: d.field_review.fields.len(),
            field_digest: field_digest(d),
            preparation_digest: hash(&(preparation, fields, resets))?,
            source_digest: hash(&(source, visibility))?,
            candidate_digest: hash(&(candidates, extraction, restores))?,
            resume_digest: hash(&(resumes, resume_restores, files))?,
            ats_digest: hash(&(&transfers, &actions, &manifests, &external))?,
            retained_transfers: transfers.len(),
            retained_actions: actions.len(),
            retained_manifests: manifests.len(),
            retained_external_reviews: external.len(),
        })
    }

    /// Private review state prevents caller-supplied evidence/nonce/expiry forgery.
    /// Ephemeral: reopening requires a new preview; receipts survive reopening.
    #[derive(Clone, Debug)]
    pub struct Review {
        evidence: Evidence,
        nonce: String,
        issued: Instant,
    }
    impl Review {
        pub fn evidence(&self) -> &Evidence {
            &self.evidence
        }
        pub fn nonce(&self) -> &str {
            &self.nonce
        }
        pub fn expired(&self) -> bool {
            self.issued.elapsed() >= Duration::from_secs(300)
        }
    }
    pub fn preview(c: &Connection, owner: i64, chat: i64, d: &Draft) -> rusqlite::Result<Review> {
        // The inspection is one database snapshot even outside an outer write.
        let tx = c.unchecked_transaction()?;
        let evidence = evidence(&tx, owner, chat, d)?;
        let history = history(&tx, owner, chat)?;
        capacity(&tx, history.receipts.len())?;
        let review = Review {
            evidence,
            nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
            issued: Instant::now(),
        };
        tx.commit()?;
        Ok(review)
    }
    fn capacity(c: &Connection, owned: usize) -> rusqlite::Result<()> {
        let total: i64 = c.query_row("SELECT count(*) FROM job_draft_cancellations", [], |r| {
            r.get(0)
        })?;
        if owned >= MAX_RECEIPTS || total >= MAX_TOTAL {
            return Err(invalid());
        }
        Ok(())
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Receipt {
        pub evidence: Evidence,
        pub nonce: String,
        pub recorded_at: i64,
        pub previous_digest: String,
        pub digest: String,
    }
    impl Receipt {
        fn digest(&self) -> rusqlite::Result<String> {
            hash(&(
                "TARA_LOCAL_DRAFT_CANCELLATION_V1",
                &self.evidence,
                &self.nonce,
                self.recorded_at,
                &self.previous_digest,
            ))
        }
    }
    pub struct History {
        /// Complete bounded inventory; never a silently truncated latest window.
        pub receipts: Vec<Receipt>,
        /// Absence of a receipt is not proof that a legacy cancellation occurred.
        /// No synthetic receipt/backfill is created for old cancelled drafts.
        /// Always true: this additive service cannot attest to pre-feature work.
        pub prior_history_unknown: bool,
    }
    impl History {
        /// A recovered/reopened preparation needs its own receipt. Older receipts
        /// remain historical, and a legacy cancelled state alone proves no review.
        pub fn receipt_for(&self, d: &Draft) -> Option<&Receipt> {
            (d.status == jobs::Status::Cancelled)
                .then(|| {
                    self.receipts.iter().find(|r| {
                        r.evidence.owner == d.bot
                            && r.evidence.draft == d.id
                            && r.evidence.field_revision == d.field_review.revision
                            && r.evidence.source_record == d.record_id
                            && r.evidence.source_run == d.source_run
                            && r.evidence.fields == d.field_review.fields.len()
                            && r.evidence.candidate == d.candidate_version
                            && r.evidence.resume == d.resume_version
                            && r.evidence.field_digest == field_digest(d)
                            && r.evidence.reviewed == d.field_review.reviewed
                    })
                })
                .flatten()
        }
    }
    pub fn history(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<History> {
        candidate_scope(c, owner, chat)?;
        let mut q = c.prepare("SELECT nonce,owner,chat,draft,field_revision,substr(metadata,1,8193),recorded_at,digest FROM job_draft_cancellations WHERE owner=? ORDER BY rowid LIMIT 257")?;
        let mut receipts = Vec::new();
        let mut previous = String::new();
        let mut rows = q.query([owner])?;
        while let Some(row) = rows.next()? {
            if receipts.len() >= MAX_RECEIPTS {
                return Err(invalid());
            }
            let raw: String = row.get(5)?;
            if raw.len() > 8192 {
                return Err(invalid());
            }
            let receipt: Receipt = serde_json::from_str(&raw).map_err(|_| invalid())?;
            let e = &receipt.evidence;
            if receipt.nonce != row.get::<_, String>(0)?
                || e.owner != row.get::<_, i64>(1)?
                || e.owner != owner
                || e.chat != row.get::<_, i64>(2)?
                || e.draft != row.get::<_, i64>(3)?
                || e.field_revision != row.get::<_, i64>(4)?
                || receipt.recorded_at != row.get::<_, i64>(6)?
                || receipt.digest != row.get::<_, String>(7)?
                || receipt.previous_digest != previous
                || receipt.digest()? != receipt.digest
                || !hex(&receipt.nonce, 32)
                || e.field_revision < 0
                || e.fields > MAX_FIELDS
                || [
                    e.draft,
                    e.source_record,
                    e.source_run,
                    e.candidate,
                    e.resume,
                    e.chat,
                ]
                .iter()
                .any(|id| *id <= 0)
                || [
                    &e.field_digest,
                    &e.preparation_digest,
                    &e.source_digest,
                    &e.candidate_digest,
                    &e.resume_digest,
                    &e.ats_digest,
                ]
                .iter()
                .any(|d| !hex(d, 64))
                || [
                    e.retained_transfers,
                    e.retained_actions,
                    e.retained_manifests,
                    e.retained_external_reviews,
                ]
                .iter()
                .any(|n| *n > MAX_EVIDENCE)
            {
                return Err(invalid());
            }
            previous = receipt.digest.clone();
            receipts.push(receipt);
        }
        Ok(History {
            receipts,
            prior_history_unknown: true,
        })
    }
    pub fn confirm(
        tx: &Transaction<'_>,
        owner: i64,
        chat: i64,
        review: &Review,
        nonce: &str,
    ) -> rusqlite::Result<Receipt> {
        if review.expired()
            || nonce != review.nonce
            || !hex(nonce, 32)
            || review.evidence.owner != owner
            || review.evidence.chat != chat
        {
            return Err(invalid());
        }
        // Scope is supplied by CURRENT native selection, never by the review.
        let d = current_draft(tx, owner, review.evidence.draft)?;
        if evidence(tx, owner, chat, &d)? != review.evidence {
            return Err(invalid());
        }
        let history = history(tx, owner, chat)?;
        capacity(tx, history.receipts.len())?;
        let mut receipt = Receipt {
            evidence: review.evidence.clone(),
            nonce: nonce.into(),
            recorded_at: i64::try_from(crate::runs::unix_now()).map_err(|_| invalid())?,
            previous_digest: history
                .receipts
                .last()
                .map(|r| r.digest.clone())
                .unwrap_or_default(),
            digest: String::new(),
        };
        receipt.digest = receipt.digest()?;
        let raw = serde_json::to_string(&receipt).map_err(|_| invalid())?;
        tx.execute_batch("SAVEPOINT reviewed_draft_cancellation")?;
        let result = (|| {
            if tx.execute("UPDATE job_application_drafts SET status='cancelled' WHERE bot_id=? AND id=? AND status='queued'", params![owner,d.id])? != 1 { return Err(invalid()); }
            tx.execute("INSERT INTO job_draft_cancellations(nonce,owner,chat,draft,field_revision,metadata,recorded_at,digest) VALUES(?,?,?,?,?,?,?,?)",params![nonce,owner,chat,d.id,d.field_review.revision,raw,receipt.recorded_at,receipt.digest])?;
            // Re-read validates the chain/metadata and catches trigger interference.
            if history_after(tx, owner, chat)?.as_ref() != Some(&receipt) {
                return Err(invalid());
            }
            let mut terminal = d.clone();
            terminal.status = jobs::Status::Cancelled;
            if current_draft(tx, owner, d.id)? != terminal {
                return Err(invalid());
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                tx.execute_batch("RELEASE reviewed_draft_cancellation")?;
                Ok(receipt)
            }
            Err(e) => {
                tx.execute_batch(
                    "ROLLBACK TO reviewed_draft_cancellation; RELEASE reviewed_draft_cancellation",
                )?;
                Err(e)
            }
        }
    }
    fn history_after(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<Option<Receipt>> {
        Ok(history(c, owner, chat)?.receipts.pop())
    }

    #[cfg(test)]
    mod cancellation_tests {
        use super::*;

        fn fixture() -> Connection {
            let mut c = Connection::open_in_memory().unwrap();
            c.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(2);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);
            INSERT INTO chats VALUES(10,0),(11,0),(20,2);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
            CREATE TABLE agent_runs(id INTEGER PRIMARY KEY,bot_id INTEGER,payload TEXT,status TEXT);
            INSERT INTO agent_runs VALUES(1,0,'synthetic','completed'),(2,0,'synthetic','completed');
            CREATE TABLE agent_run_events(seq INTEGER PRIMARY KEY); INSERT INTO agent_run_events VALUES(1),(2);
            CREATE TABLE local_job_shortlist_receipts(id INTEGER PRIMARY KEY);").unwrap();
            let tx = c.transaction().unwrap();
            records::migrate(&tx).unwrap();
            crate::library::migrate(&tx).unwrap();
            crate::job_store::migrate(&tx).unwrap();
            crate::job_saved::migrate(&tx).unwrap();
            crate::external_job_review::migrate(&tx).unwrap();
            tx.commit().unwrap();
            crate::local_ats::migrate(&c).unwrap();
            crate::ats_backend::migrate(&c).unwrap();
            c.execute_batch("INSERT INTO source_batches(run_id,bot_id,adapter,board,source_url,body_sha256,completed_seq,fetched_at,record_count)
            VALUES(1,0,'lever','synthetic','https://example.invalid/jobs',printf('%064d',0),1,'synthetic',2);
            INSERT INTO source_records VALUES(1,0,'job','lever','synthetic','one'),(2,0,'job','lever','synthetic','two');
            INSERT INTO source_observations VALUES(1,1,1,'Synthetic one','Here','https://example.invalid/one',printf('%064d',0)),(2,2,1,'Synthetic two','Here','https://example.invalid/two',printf('%064d',0));
            INSERT INTO job_candidate_versions(facts) VALUES('[\"Private Synthetic Name\",\"private@example.invalid\",\"Rust\",\"\",\"\",\"\",\"\",\"\"]');
            INSERT INTO local_library(id,bot_id,name,kind,body,width,height) VALUES(1,0,'Private resume.txt','text',X'5072697661746520726573756d65206279746573',0,0);").unwrap();
            let tx = c.transaction().unwrap();
            select_resume(&tx, 0, 1).unwrap();
            for r in records::list(&tx, 0).unwrap() {
                prepare(&tx, 0, &r, 1, 1).unwrap();
            }
            tx.commit().unwrap();
            c
        }
        fn draft(c: &Connection) -> Draft {
            drafts(c, 0)
                .unwrap()
                .into_iter()
                .find(|d| d.record_id == 1)
                .unwrap()
        }
        fn inspect(c: &Connection) -> Review {
            preview(c, 0, 10, &draft(c)).unwrap()
        }
        fn apply(c: &mut Connection, r: &Review) -> rusqlite::Result<Receipt> {
            let tx = c.transaction()?;
            let receipt = confirm(&tx, 0, 10, r, r.nonce())?;
            tx.commit()?;
            Ok(receipt)
        }
        fn retained(c: &Connection) -> Vec<String> {
            ["SELECT json_array(id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status) FROM job_application_drafts WHERE record_id=2",
            "SELECT json_array(id,facts) FROM job_candidate_versions",
            "SELECT json_array(id,bot_id,library_id,name,sha256) FROM job_resume_versions",
            "SELECT json_array(id,record_id,run_id,title,location,url,raw_sha256) FROM source_observations",
            "SELECT json_array(id,owner,digest,intent,manifest,status,review,receipt) FROM local_ats_transfers",
            "SELECT json_array(transfer,action,request,status,receipt) FROM local_ats_actions",
            "SELECT json_array(id,bot_id,draft_id,digest,manifest,status,action) FROM ats_reviewed_manifests",
            "SELECT json_array(id,owner,draft_id,employer,digest,reviewed_at) FROM external_job_reviews",
            "SELECT json_array(id,bot_id,name,kind,hex(body)) FROM local_library",
            "SELECT json_array(draft_id,revision,fields,reviewed) FROM job_field_reviews"]
            .into_iter().flat_map(|sql|c.prepare(sql).unwrap().query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap()).collect()
        }
        #[test]
        fn exact_review_is_terminal_metadata_only_retains_external_and_other_evidence() {
            let mut c = fixture();
            let d = draft(&c);
            c.execute(
                "INSERT INTO job_field_reviews VALUES(?,1,?,1)",
                params![
                    d.id,
                    encode(&[jobs::Field {
                        key: "name".into(),
                        required: true,
                        answer: Some("Private Synthetic Name".into()),
                        confirmed: true,
                        origin: jobs::Origin::User
                    }])
                ],
            )
            .unwrap();
            // Deliberately opaque legacy manifests: retain them and their uncertain
            // outcomes without manufacturing a successful external reconciliation.
            c.execute_batch("INSERT INTO local_ats_transfers VALUES(1,0,'legacy-digest','legacy-intent','legacy unknown manifest','unknown',NULL,NULL);
            INSERT INTO local_ats_actions VALUES(1,'submit','legacy-request','unknown',NULL);
            INSERT INTO local_ats_transfers VALUES(2,0,'legacy-submitted','other-intent','legacy submitted manifest','submitted','private review','private external receipt');").unwrap();
            c.execute("INSERT INTO ats_reviewed_manifests VALUES(1,0,?,'old-digest','private manifest','fixture_validated','historical-action')",[d.id]).unwrap();
            c.execute("INSERT INTO external_job_reviews(owner,draft_id,employer,digest,reviewed_at) VALUES(0,?,'private employer',?,1)",params![d.id,"a".repeat(64)]).unwrap();
            let before = retained(&c);
            let r = inspect(&c);
            assert_eq!(r.evidence().retained_transfers, 2);
            assert_eq!(r.evidence().retained_actions, 1);
            assert_eq!(r.evidence().retained_manifests, 1);
            assert_eq!(r.evidence().retained_external_reviews, 1);
            let receipt = apply(&mut c, &r).unwrap();
            assert_eq!(draft(&c).status, jobs::Status::Cancelled);
            assert_eq!(retained(&c), before);
            assert!(apply(&mut c, &r).is_err());
            let h = history(&c, 0, 11).unwrap();
            assert_eq!(h.receipts, vec![receipt.clone()]);
            assert_eq!(h.receipt_for(&draft(&c)), Some(&receipt));
            let other = drafts(&c, 0)
                .unwrap()
                .into_iter()
                .find(|d| d.record_id == 2)
                .unwrap();
            let mut scoped_replay = preview(&c, 0, 10, &other).unwrap();
            scoped_replay.nonce = r.nonce().into();
            let tx = c.transaction().unwrap();
            assert!(confirm(&tx, 0, 10, &scoped_replay, scoped_replay.nonce()).is_err());
            tx.commit().unwrap();
            assert_eq!(current_draft(&c, 0, other.id).unwrap(), other);
            let raw: String = c
                .query_row("SELECT metadata FROM job_draft_cancellations", [], |r| {
                    r.get(0)
                })
                .unwrap();
            for secret in [
                "Private Synthetic Name",
                "private@example.invalid",
                "Private resume",
                "Private resume bytes",
                "private manifest",
                "private employer",
                "private external receipt",
                "example.invalid",
            ] {
                assert!(!raw.contains(secret));
            }
            assert!(
                c.execute("UPDATE job_draft_cancellations SET chat=11", [])
                    .is_err()
            );
            assert!(
                c.execute("DELETE FROM job_draft_cancellations", [])
                    .is_err()
            );
            assert!(removal(&c, 0, RemovalKind::CancelledDraft(d.id)).is_err());
            assert!(recovery(&c, 0, &draft(&c)).is_err()); // Legacy unknown stays blocked.
        }
        #[test]
        fn every_preparation_identity_and_source_change_invalidates_review() {
            let changes = [
                "UPDATE job_candidate_versions SET facts='[\"Changed\",\"\",\"\",\"\",\"\",\"\",\"\",\"\"]'",
                "INSERT INTO job_candidate_versions(facts) SELECT facts FROM job_candidate_versions",
                "UPDATE job_resume_versions SET name='Changed'",
                "INSERT INTO job_resume_versions(bot_id,library_id,name,sha256) SELECT bot_id,library_id,name,sha256 FROM job_resume_versions",
                "UPDATE local_library SET body=X'4368616e676564' WHERE id=1",
                "UPDATE source_observations SET raw_sha256=printf('%064d',1) WHERE record_id=1",
                "UPDATE source_observations SET title='Changed' WHERE record_id=1",
                "INSERT INTO source_job_descriptions VALUES(1,1,'Changed description',0)",
                "UPDATE source_batches SET body_sha256=printf('%064d',1)",
                "INSERT INTO job_saved_visibility VALUES(1,0,1,1)",
                "INSERT INTO job_field_reviews VALUES(1,1,'[]',0)",
                "INSERT INTO job_preparation_revisions VALUES(1,1,1,1,1,'queued',1,1,1)",
                "INSERT INTO local_ats_transfers VALUES(1,0,'new-digest','new-intent','legacy','unknown',NULL,NULL)",
            ];
            for sql in changes {
                let mut c = fixture();
                // Draft IDs follow record ordering; use the actual selected ID in
                // field/lineage changes instead of assuming insertion order.
                let d = draft(&c);
                let sql = sql
                    .replace("VALUES(1,1,'[]'", &format!("VALUES({},1,'[]'", d.id))
                    .replace(
                        "VALUES(1,1,1,1,1,'queued'",
                        &format!("VALUES({},1,1,1,1,'queued'", d.id),
                    );
                let r = inspect(&c);
                c.execute_batch(&sql).unwrap();
                assert!(apply(&mut c, &r).is_err(), "{sql}");
                assert_eq!(draft(&c).status, jobs::Status::Queued, "{sql}");
                assert!(history(&c, 0, 10).unwrap().receipts.is_empty());
            }
            let mut c = fixture();
            let r = inspect(&c);
            c.execute_batch("INSERT INTO source_batches(run_id,bot_id,adapter,board,source_url,body_sha256,completed_seq,fetched_at,record_count) VALUES(2,0,'lever','synthetic','https://example.invalid/jobs',printf('%064d',0),2,'later',1);
            INSERT INTO source_observations VALUES(3,1,2,'Synthetic one','Here','https://example.invalid/one',printf('%064d',0));").unwrap();
            assert!(apply(&mut c, &r).is_err());
            // Already-stale preparations can be deliberately cancelled after a new
            // review; cancellation never silently refreshes their historical pins.
            let fresh = inspect(&c);
            apply(&mut c, &fresh).unwrap();
            assert_eq!(draft(&c).source_run, 1);
        }
        #[test]
        fn changed_action_or_retained_receipt_invalidates_preview() {
            for sql in [
                "UPDATE local_ats_transfers SET receipt='changed'",
                "UPDATE local_ats_actions SET request='changed'",
                "UPDATE local_ats_transfers SET status='submitted'",
                "UPDATE local_ats_transfers SET manifest='changed'",
            ] {
                let mut c = fixture();
                c.execute_batch("INSERT INTO local_ats_transfers VALUES(1,0,'legacy','intent','legacy','unknown',NULL,NULL); INSERT INTO local_ats_actions VALUES(1,'submit','legacy-request','unknown',NULL);").unwrap();
                let r = inspect(&c);
                c.execute_batch(sql).unwrap();
                assert!(apply(&mut c, &r).is_err(), "{sql}");
            }
        }
        #[test]
        fn owner_chat_nonce_expiry_archive_and_forgery_are_rejected() {
            let mut c = fixture();
            let r = inspect(&c);
            for (owner, chat, nonce) in [(2, 20, r.nonce()), (0, 11, r.nonce()), (0, 10, "forged")]
            {
                let tx = c.transaction().unwrap();
                assert!(confirm(&tx, owner, chat, &r, nonce).is_err());
                tx.commit().unwrap();
            }
            let mut expired = r.clone();
            expired.issued = Instant::now() - Duration::from_secs(300);
            assert!(apply(&mut c, &expired).is_err());
            let mut forged = r.clone();
            forged.evidence.field_digest = "a".repeat(64);
            assert!(apply(&mut c, &forged).is_err());
            c.execute("INSERT INTO archived_conversations VALUES(10)", [])
                .unwrap();
            assert!(apply(&mut c, &r).is_err());
            c.execute("DELETE FROM archived_conversations", []).unwrap();
            assert!(history(&c, 2, 10).is_err());
            let snapshot = draft(&c);
            assert!(crate::job_store::cancel(&c.transaction().unwrap(), 0, &snapshot).is_err());
            assert!(history(&c, 0, 10).unwrap().receipts.is_empty());
            apply(&mut c, &r).unwrap();
        }
        #[test]
        fn failed_receipt_insert_rolls_back_even_when_caller_commits_then_reopens() {
            let mut c = fixture();
            let r = inspect(&c);
            c.execute_batch("CREATE TRIGGER synthetic_cancel_failure BEFORE INSERT ON job_draft_cancellations BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap();
            let tx = c.transaction().unwrap();
            assert!(confirm(&tx, 0, 10, &r, r.nonce()).is_err());
            tx.commit().unwrap();
            assert_eq!(draft(&c).status, jobs::Status::Queued);
            assert!(history(&c, 0, 10).unwrap().receipts.is_empty());
            c.execute_batch("DROP TRIGGER synthetic_cancel_failure")
                .unwrap();
            let receipt = apply(&mut c, &r).unwrap();
            let dir = std::env::temp_dir().join(format!(
                "tara-c118-cancel-{}",
                crate::native_session_auth::nonce().unwrap()
            ));
            std::fs::create_dir(&dir).unwrap();
            let path = dir.join("synthetic.sqlite3");
            c.execute("VACUUM INTO ?", [path.to_str().unwrap()])
                .unwrap();
            drop(c);
            let mut c = Connection::open(&path).unwrap();
            c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
            let tx = c.transaction().unwrap();
            crate::job_store::migrate(&tx).unwrap();
            tx.commit().unwrap();
            assert!(ready(&c).unwrap());
            assert_eq!(history(&c, 0, 10).unwrap().receipts, vec![receipt]);
            assert!(apply(&mut c, &r).is_err());
            drop(c);
            std::fs::remove_file(path).unwrap();
            std::fs::remove_dir(dir).unwrap();
        }
        #[test]
        fn legacy_unknown_recovery_and_data_rights_do_not_depend_on_receipt_foreign_keys() {
            let mut c = fixture();
            let r = inspect(&c);
            let first = apply(&mut c, &r).unwrap();
            let cancelled = draft(&c);
            let reset = recovery(&c, 0, &cancelled).unwrap();
            let tx = c.transaction().unwrap();
            recover(&tx, 0, &reset).unwrap();
            tx.commit().unwrap();
            // Replay is denied even when local recovery reopens the same draft.
            assert!(apply(&mut c, &r).is_err());
            let fresh = inspect(&c);
            let mut replay = fresh.clone();
            replay.nonce = r.nonce().into();
            let tx = c.transaction().unwrap();
            assert!(confirm(&tx, 0, 10, &replay, replay.nonce()).is_err());
            tx.commit().unwrap();
            assert_eq!(draft(&c).status, jobs::Status::Queued);
            let second = apply(&mut c, &fresh).unwrap();
            assert_eq!(second.previous_digest, first.digest);
            let selected = draft(&c);
            let removal = removal(&c, 0, RemovalKind::CancelledDraft(selected.id)).unwrap();
            let tx = c.transaction().unwrap();
            remove_reviewed(&tx, 0, &removal).unwrap();
            tx.commit().unwrap();
            assert!(current_draft(&c, 0, selected.id).is_err());
            assert_eq!(history(&c, 0, 10).unwrap().receipts.len(), 2);
            // Legacy rows are not assigned fabricated historical approvals.
            let other = drafts(&c, 0).unwrap().pop().unwrap();
            c.execute(
                "UPDATE job_application_drafts SET status='cancelled' WHERE id=?",
                [other.id],
            )
            .unwrap();
            let tx = c.transaction().unwrap();
            crate::job_store::migrate(&tx).unwrap();
            tx.commit().unwrap();
            let h = history(&c, 0, 10).unwrap();
            assert!(h.prior_history_unknown);
            assert!(h.receipts.iter().all(|r| r.evidence.draft != other.id));
            assert!(
                h.receipt_for(&current_draft(&c, 0, other.id).unwrap())
                    .is_none()
            );
            assert!(preview(&c, 0, 10, &current_draft(&c, 0, other.id).unwrap()).is_err());
        }
        #[test]
        fn bounded_inventory_refuses_overflow_without_pruning_evidence() {
            let mut c = fixture();
            // Oversized opaque legacy evidence fails closed, retaining every byte.
            c.execute("INSERT INTO local_ats_transfers VALUES(1,0,'legacy','intent',?,'unknown',NULL,NULL)",["x".repeat(262145)]).unwrap();
            assert!(preview(&c, 0, 10, &draft(&c)).is_err());
            assert_eq!(
                c.query_row(
                    "SELECT length(manifest) FROM local_ats_transfers",
                    [],
                    |r| r.get::<_, usize>(0)
                )
                .unwrap(),
                262145
            );
            c.execute("DELETE FROM local_ats_transfers", []).unwrap();
            c.execute_batch("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1025)
                INSERT INTO local_ats_transfers SELECT x,0,'digest-'||x,'intent-'||x,'legacy opaque','unknown',NULL,NULL FROM n;").unwrap();
            assert!(preview(&c, 0, 10, &draft(&c)).is_err());
            assert_eq!(
                c.query_row("SELECT count(*) FROM local_ats_transfers", [], |r| r
                    .get::<_, usize>(0))
                    .unwrap(),
                1025
            );
            c.execute("DELETE FROM local_ats_transfers", []).unwrap();
            let original = inspect(&c);
            // Repeated exact local recoveries use new field revisions; a finite
            // receipt inventory stops before mutation and keeps the complete chain.
            for n in 0..MAX_RECEIPTS {
                let r = inspect(&c);
                if n > 0 {
                    assert_ne!(r.nonce(), original.nonce());
                }
                // Keep synthetic fixture setup independent of recover's separate
                // 20-reset policy; this exercises the cancellation storage boundary.
                let tx = c.transaction().unwrap();
                confirm(&tx, 0, 10, &r, r.nonce()).unwrap();
                tx.commit().unwrap();
                if n + 1 < MAX_RECEIPTS {
                    c.execute(
                        "UPDATE job_application_drafts SET status='queued' WHERE record_id=1",
                        [],
                    )
                    .unwrap();
                    c.execute("INSERT INTO job_field_reviews VALUES(?,?,'[]',0) ON CONFLICT(draft_id) DO UPDATE SET revision=excluded.revision",params![draft(&c).id,n as i64+1]).unwrap();
                }
            }
            assert_eq!(history(&c, 0, 10).unwrap().receipts.len(), MAX_RECEIPTS);
            c.execute(
                "UPDATE job_application_drafts SET status='queued' WHERE record_id=1",
                [],
            )
            .unwrap();
            assert!(preview(&c, 0, 10, &draft(&c)).is_err());
            assert_eq!(draft(&c).status, jobs::Status::Queued);
            assert_eq!(history(&c, 0, 10).unwrap().receipts.len(), MAX_RECEIPTS);
        }
    }
}
