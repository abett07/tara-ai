//! Local, user-authored Job Buddy preparation. No provider or browser access.
use crate::{jobs, records};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

pub const LABELS: [&str; 7] = [
    "Name",
    "Contact (optional)",
    "Skills",
    "Experience",
    "Education",
    "Projects",
    "Certifications",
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
        let facts = serde_json::from_str(&raw).map_err(|_| invalid())?;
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
fn digest(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn library_text(
    conn: &Connection,
    bot: i64,
    id: i64,
) -> rusqlite::Result<Option<(String, Vec<u8>)>> {
    conn.query_row(
        "SELECT name,body FROM local_library WHERE bot_id=? AND id=? AND kind='text' AND length(body) BETWEEN 1 AND 65536",
        params![bot,id], |r| Ok((r.get(0)?,r.get(1)?))
    ).optional()
}
fn resume_row(conn: &Connection, bot: i64) -> rusqlite::Result<Option<Resume>> {
    let row: Option<Resume> = conn.query_row(
        "SELECT id,bot_id,library_id,name,sha256 FROM job_resume_versions WHERE bot_id=? ORDER BY id DESC LIMIT 1",
        [bot], |r| Ok(Resume {id:r.get(0)?,bot:r.get(1)?,library_id:r.get(2)?,name:r.get(3)?,sha256:r.get(4)?,available:false})
    ).optional()?;
    row.map(|mut resume| {
        resume.available = library_text(conn, bot, resume.library_id)?
            .is_some_and(|(name, body)| name == resume.name && digest(&body) == resume.sha256);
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
    let hash = digest(&bytes);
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
    })
}
const SELECT_DRAFT: &str = "SELECT id,bot_id,record_id,source_run,candidate_version,resume_version,board,title,destination,status FROM job_application_drafts";
pub fn drafts(conn: &Connection, bot: i64) -> rusqlite::Result<Vec<Draft>> {
    let mut q = conn.prepare(&format!("{SELECT_DRAFT} WHERE bot_id=? ORDER BY id DESC"))?;
    q.query_map([bot], read_draft)?.collect()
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
    let current = tx.query_row(
        &format!("{SELECT_DRAFT} WHERE bot_id=? AND id=?"),
        params![bot, snapshot.id],
        read_draft,
    )?;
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
