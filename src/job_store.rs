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
         CREATE TABLE IF NOT EXISTS job_resume_versions(
            id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id INTEGER NOT NULL,
            library_id INTEGER NOT NULL, name TEXT NOT NULL,
            sha256 TEXT NOT NULL CHECK(length(sha256)=64),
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
    )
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
    row.map(|(id, raw)| {
        if raw.len() > 100_000 {
            return Err(invalid());
        }
        let mut values: Vec<String> = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if values.len() == 7 {
            values.push(String::new());
        }
        let facts: [String; LABELS.len()] = values.try_into().map_err(|_| invalid())?;
        if !valid_facts(&facts) {
            return Err(invalid());
        }
        Ok(Candidate { id, facts })
    })
    .transpose()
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
pub fn cancel(tx: &Transaction<'_>, bot: i64, snapshot: &Draft) -> rusqlite::Result<()> {
    let current = current_draft(tx, bot, snapshot.id)?;
    if current != *snapshot || current.status != jobs::Status::Queued {
        return Err(invalid());
    }
    let mut lifecycle = jobs::Application::new(
        &current.board,
        &current.title,
        &current.destination,
        &current.resume_version.to_string(),
    )
    .map_err(|_| invalid())?;
    lifecycle.cancel().map_err(|_| invalid())?;
    if lifecycle.status() != jobs::Status::Cancelled {
        return Err(invalid());
    }
    if tx.execute("UPDATE job_application_drafts SET status='cancelled' WHERE bot_id=? AND id=? AND status='queued'",params![bot,current.id])? != 1 { return Err(invalid()); }
    Ok(())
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
            "SELECT id,json_array(library_id,name,sha256) FROM job_resume_versions WHERE bot_id=?1 ORDER BY id",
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
    let digest =
        crate::library::digest(serde_json::to_vec(&rows).map_err(|_| invalid())?.as_slice());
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
        RemovalKind::CandidateHistory => tx.execute("DELETE FROM job_candidate_versions", [])?,
        RemovalKind::ResumeSelections => {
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
