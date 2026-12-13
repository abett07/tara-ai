//! Agent-scoped projects and explicitly managed responsibilities. No context injection or dispatch.
//!
//! C110-A lead hooks (service API; no separate screen):
//! - Store migration fast path must require `history_ready(connection)?`; the
//!   existing `migrate(tx)` invocation seeds exact current-only legacy baselines.
//! - Goals State holds `Option<RestoreReview>` plus a monotonic 300-second deadline.
//!   Read `history(connection, active_bot_id, selected_record)` for the owner card.
//! - Preview: require live_allowed, Goals, matching selected owner, nonarchived
//!   current chat; checkpoint and backend_snapshot_ready, then intelligence_write
//!   calling `review_restore(tx, owner, current_chat, selected, version, utc_now)`.
//! - Render both exact snapshots/digests, baseline/lineage, expiry and the scope
//!   restriction. Confirmation takes the stored review before any further checks,
//!   rechecks the same State gates, selected_record == review.current.record,
//!   and monotonic deadline; intelligence_write
//!   calls `confirm_restore(tx, active_owner, current_chat, &review, token, utc_now)`.
//! - Refresh projects/activity/shares after success. Clear the review on navigation,
//!   owner/chat/selection/draft changes, cancel, or any failed confirmation. Caller
//!   time is trusted local UTC seconds, never model/user-supplied approval time.
//! - No automatic provider/tool dispatch, item transitions, grants, or restoration
//!   of old approvals. Ordinary edits retain their existing transition semantics.
use crate::{
    commitment_record as commitment, milestone_record as milestone,
    project_activity_rows as activity, project_record as project,
};
use commitment::{CommitmentAction, CommitmentKey, CommitmentRecord, CommitmentState};
use milestone::{MilestoneAction, MilestoneKey, MilestoneRecord};
use project::{ProjectEdit, ProjectKey, ProjectRecord, ProjectState};
use rusqlite::{Connection, Transaction, params};
use serde_json::json;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS agent_projects(
        id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),
        title TEXT NOT NULL,objective TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('active','paused','completed')),due INTEGER);
    CREATE TABLE IF NOT EXISTS agent_project_milestones(
        id INTEGER PRIMARY KEY AUTOINCREMENT,project_id INTEGER NOT NULL REFERENCES agent_projects(id),revision INTEGER NOT NULL CHECK(revision>0),
        title TEXT NOT NULL,due INTEGER,completed_at INTEGER,changed_at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS agent_project_commitments(
        id INTEGER PRIMARY KEY AUTOINCREMENT,project_id INTEGER NOT NULL REFERENCES agent_projects(id),source_chat INTEGER NOT NULL,
        revision INTEGER NOT NULL CHECK(revision>0),statement TEXT NOT NULL,due INTEGER,state TEXT NOT NULL CHECK(state IN ('open','resolved','cancelled')));
    CREATE TABLE IF NOT EXISTS agent_project_events(
        id INTEGER PRIMARY KEY AUTOINCREMENT,project_id INTEGER NOT NULL REFERENCES agent_projects(id),
        kind TEXT NOT NULL CHECK(kind IN ('project','milestone','commitment')),source_id INTEGER NOT NULL,
        action TEXT NOT NULL,recorded_at INTEGER NOT NULL,status TEXT NOT NULL,label TEXT NOT NULL);")?;
    migrate_history(tx)
}
/// Lead integration: include this predicate in Store's v11 fast-path readiness gate.
/// `migrate` must run on existing workspaces before any project writes are enabled.
pub fn history_ready(c: &Connection) -> rusqlite::Result<bool> {
    for sql in [
        "SELECT project_id,bot_id,revision,snapshot,digest,baseline,source_revision,replaced_revision,chat_id,recorded_at,nonce FROM agent_project_versions LIMIT 0",
        "SELECT nonce,bot_id,chat_id,project_id,current_digest,historical_digest,context_digest,issued,expires,used FROM agent_project_restore_reviews LIMIT 0",
    ] {
        if c.prepare(sql).is_err() {
            return Ok(false);
        }
    }
    c.query_row("SELECT count(*)=4 FROM sqlite_master WHERE type='trigger' AND name IN ('project_versions_no_update','project_versions_no_delete','project_reviews_no_delete','project_reviews_scope_immutable')", [], |r| r.get(0))
}

pub const MAX_PROJECT_VERSIONS: usize = 100;
pub const MAX_PROJECT_RESTORE_REVIEWS: i64 = 4000;

fn atomic<T>(tx: &Transaction<'_>, f: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    tx.execute_batch("SAVEPOINT project_history_write")?;
    match f() {
        Ok(value) => {
            tx.execute_batch("RELEASE project_history_write")?;
            Ok(value)
        }
        Err(error) => {
            tx.execute_batch("ROLLBACK TO project_history_write; RELEASE project_history_write")?;
            Err(error)
        }
    }
}

fn migrate_history(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    atomic(tx, || {
        tx.execute_batch("CREATE TABLE IF NOT EXISTS agent_project_versions(
            project_id INTEGER NOT NULL REFERENCES agent_projects(id),bot_id INTEGER NOT NULL,
            revision INTEGER NOT NULL CHECK(revision>0),snapshot TEXT NOT NULL,digest TEXT NOT NULL,
            baseline INTEGER NOT NULL CHECK(baseline IN(0,1)),source_revision INTEGER,replaced_revision INTEGER,
            chat_id INTEGER,recorded_at INTEGER,nonce TEXT UNIQUE,PRIMARY KEY(project_id,revision),
            CHECK((baseline=1 AND source_revision IS NULL AND replaced_revision IS NULL AND chat_id IS NULL AND recorded_at IS NULL AND nonce IS NULL)
               OR (baseline=0 AND chat_id IS NOT NULL AND recorded_at>=0)),
            CHECK((source_revision IS NULL AND nonce IS NULL) OR (source_revision>0 AND source_revision<revision AND replaced_revision=revision-1 AND nonce IS NOT NULL)));
        CREATE TABLE IF NOT EXISTS agent_project_restore_reviews(
            nonce TEXT PRIMARY KEY,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,project_id INTEGER NOT NULL REFERENCES agent_projects(id),
            current_digest TEXT NOT NULL,historical_digest TEXT NOT NULL,context_digest TEXT NOT NULL,
            issued INTEGER NOT NULL CHECK(issued>=0),expires INTEGER NOT NULL CHECK(expires=issued+300),used INTEGER NOT NULL DEFAULT 0 CHECK(used IN(0,1)));
        CREATE TRIGGER IF NOT EXISTS project_versions_no_update BEFORE UPDATE ON agent_project_versions BEGIN SELECT RAISE(ABORT,'immutable project history'); END;
        CREATE TRIGGER IF NOT EXISTS project_versions_no_delete BEFORE DELETE ON agent_project_versions BEGIN SELECT RAISE(ABORT,'retained project history'); END;
        CREATE TRIGGER IF NOT EXISTS project_reviews_no_delete BEFORE DELETE ON agent_project_restore_reviews BEGIN SELECT RAISE(ABORT,'retained project review'); END;
        CREATE TRIGGER IF NOT EXISTS project_reviews_scope_immutable BEFORE UPDATE ON agent_project_restore_reviews
        WHEN NEW.nonce IS NOT OLD.nonce OR NEW.bot_id IS NOT OLD.bot_id OR NEW.chat_id IS NOT OLD.chat_id OR NEW.project_id IS NOT OLD.project_id
          OR NEW.current_digest IS NOT OLD.current_digest OR NEW.historical_digest IS NOT OLD.historical_digest OR NEW.context_digest IS NOT OLD.context_digest
          OR NEW.issued IS NOT OLD.issued OR NEW.expires IS NOT OLD.expires OR OLD.used<>0 OR NEW.used<>1
        BEGIN SELECT RAISE(ABORT,'immutable project review scope'); END;")?;
        let mut q = tx.prepare("SELECT DISTINCT bot_id FROM agent_projects ORDER BY bot_id")?;
        let bots = q
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for bot in bots {
            for p in list(tx, bot)? {
                let count: i64 = tx.query_row(
                    "SELECT count(*) FROM agent_project_versions WHERE project_id=?",
                    [p.record.key.id],
                    |r| r.get(0),
                )?;
                if count == 0 {
                    append_version(
                        tx,
                        Version {
                            record: p.record,
                            digest: String::new(),
                            baseline: true,
                            source_revision: None,
                            replaced_revision: None,
                            chat_id: None,
                            recorded_at: None,
                            nonce: None,
                        },
                    )?;
                } else {
                    history(tx, bot, &p.record)?;
                }
            }
        }
        Ok(())
    })
}

/// Only project fields are historical. Responsibilities, dependencies, grants and
/// receipts remain the original current records and are never restored or run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub record: ProjectRecord,
    pub digest: String,
    pub baseline: bool,
    pub source_revision: Option<i64>,
    pub replaced_revision: Option<i64>,
    pub chat_id: Option<i64>,
    pub recorded_at: Option<i64>,
    pub nonce: Option<String>,
}
fn snapshot(p: &ProjectRecord) -> String {
    json!([
        p.key.id,
        p.key.owner_agent,
        p.key.revision,
        p.title,
        p.objective,
        pstate(p.state),
        p.due
    ])
    .to_string()
}
fn version_digest(v: &Version) -> String {
    crate::library::digest(
        json!([
            "project-history-v1",
            snapshot(&v.record),
            v.baseline,
            v.source_revision,
            v.replaced_revision,
            v.chat_id,
            v.recorded_at,
            v.nonce
        ])
        .to_string()
        .as_bytes(),
    )
}
fn decode_snapshot(s: &str) -> rusqlite::Result<ProjectRecord> {
    let (id, owner_agent, revision, title, objective, state, due): (
        i64,
        i64,
        i64,
        String,
        String,
        String,
        Option<i64>,
    ) = serde_json::from_str(s).map_err(|_| invalid())?;
    let p = ProjectRecord {
        key: ProjectKey {
            id,
            owner_agent,
            revision,
        },
        title,
        objective,
        due,
        state: match state.as_str() {
            "active" => ProjectState::Active,
            "paused" => ProjectState::Paused,
            "completed" => ProjectState::Completed,
            _ => return Err(invalid()),
        },
    };
    project::validate_project(&p).map_err(|_| invalid())?;
    if !due_valid(p.due) || snapshot(&p) != s {
        return Err(invalid());
    }
    Ok(p)
}
fn append_version(tx: &Transaction<'_>, mut v: Version) -> rusqlite::Result<()> {
    let n: i64 = tx.query_row(
        "SELECT count(*) FROM agent_project_versions WHERE project_id=?",
        [v.record.key.id],
        |r| r.get(0),
    )?;
    if n >= MAX_PROJECT_VERSIONS as i64 {
        return Err(invalid());
    }
    v.digest = version_digest(&v);
    tx.execute("INSERT INTO agent_project_versions(project_id,bot_id,revision,snapshot,digest,baseline,source_revision,replaced_revision,chat_id,recorded_at,nonce) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
        params![v.record.key.id,v.record.key.owner_agent,v.record.key.revision,snapshot(&v.record),v.digest,v.baseline,v.source_revision,v.replaced_revision,v.chat_id,v.recorded_at,v.nonce])?;
    Ok(())
}
/// Exact current snapshot is required even for read-only history. Never expose
/// project objectives to recipients of the narrower status-only grant.
pub fn history(
    c: &Connection,
    bot: i64,
    current: &ProjectRecord,
) -> rusqlite::Result<Vec<Version>> {
    if !history_ready(c)?
        || bot != current.key.owner_agent
        || !list(c, bot)?.iter().any(|p| p.record == *current)
    {
        return Err(invalid());
    }
    let mut q = c.prepare("SELECT snapshot,digest,baseline,source_revision,replaced_revision,chat_id,recorded_at,nonce,bot_id,revision FROM agent_project_versions WHERE project_id=? ORDER BY revision LIMIT 101")?;
    let rows = q
        .query_map([current.key.id], |r| {
            let v = Version {
                record: decode_snapshot(&r.get::<_, String>(0)?)?,
                digest: r.get(1)?,
                baseline: r.get(2)?,
                source_revision: r.get(3)?,
                replaced_revision: r.get(4)?,
                chat_id: r.get(5)?,
                recorded_at: r.get(6)?,
                nonce: r.get(7)?,
            };
            if v.record.key.id != current.key.id
                || v.record.key.owner_agent != bot
                || r.get::<_, i64>(8)? != bot
                || r.get::<_, i64>(9)? != v.record.key.revision
                || v.digest != version_digest(&v)
            {
                return Err(invalid());
            }
            Ok(v)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty()
        || rows.len() > MAX_PROJECT_VERSIONS
        || rows.last().map(|v| &v.record) != Some(current)
    {
        return Err(invalid());
    }
    for (i, v) in rows.iter().enumerate() {
        if i == 0 {
            if v.source_revision.is_some()
                || v.replaced_revision.is_some()
                || (v.baseline
                    && (v.chat_id.is_some() || v.recorded_at.is_some() || v.nonce.is_some()))
                || (!v.baseline && v.record.key.revision != 1)
            {
                return Err(invalid());
            }
        } else if v.baseline
            || rows[i - 1].record.key.revision.checked_add(1) != Some(v.record.key.revision)
            || v.replaced_revision != Some(rows[i - 1].record.key.revision)
        {
            return Err(invalid());
        }
        if !v.baseline && (v.chat_id.is_none() || v.recorded_at.is_none_or(|t| t < 0)) {
            return Err(invalid());
        }
        match (v.source_revision, &v.nonce) {
            (Some(source), Some(_))
                if rows[..i].iter().any(|old| {
                    old.record.key.revision == source
                        && old.record.title == v.record.title
                        && old.record.objective == v.record.objective
                        && old.record.state == v.record.state
                        && old.record.due == v.record.due
                }) => {}
            (None, None) => {}
            _ => return Err(invalid()),
        }
    }
    Ok(rows)
}
fn valid_history_scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    Ok(crate::runs::owner_exists(c, bot, chat)?
        && !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?)
}

/// Opaque review payload; keep it in the existing Goals contextual card. The
/// caller must pass the *current* selected owner/chat again at confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreReview {
    pub current: Version,
    pub historical: Version,
    pub nonce: String,
    pub issued: i64,
    pub expires: i64,
    bot: i64,
    chat: i64,
    context_digest: String,
}
fn restore_context(c: &Connection, bot: i64) -> rusqlite::Result<String> {
    // Full exact records bind current responsibilities and all graph endpoints;
    // grant identities, revocation flags and sequence prevent authority ABA.
    let projects = list(c, bot)?;
    let edges = crate::project_links::list(c, bot)?;
    let shares = crate::project_status_sharing::list(c, bot)?;
    let seq: i64 = c.query_row(
        "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name='project_status_grants'),0)",
        [],
        |r| r.get(0),
    )?;
    Ok(crate::library::digest(
        format!("project-restore-context-v1:{projects:?}:{edges:?}:{shares:?}:{seq}").as_bytes(),
    ))
}
fn restore_allowed(
    c: &Connection,
    bot: i64,
    current: &ProjectRecord,
    source: &ProjectRecord,
) -> rusqlite::Result<()> {
    // State changes on linked projects can unresolve a completed prerequisite or
    // falsely satisfy a dependent. Preserve the graph and require a normal edit.
    if current.state != source.state
        && crate::project_links::list(c, bot)?
            .iter()
            .any(|e| e.dependent == current.key.id || e.prerequisite == current.key.id)
    {
        return Err(invalid());
    }
    Ok(())
}
/// Call through Store::intelligence_write after checkpoint/backend_snapshot_ready.
/// Issuing a review changes no project; it only reserves a bounded one-use nonce.
pub fn review_restore(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    current: &ProjectRecord,
    historical: &Version,
    now: i64,
) -> rusqlite::Result<RestoreReview> {
    atomic(tx, || {
        if now < 0 || !valid_history_scope(tx, bot, chat)? {
            return Err(invalid());
        }
        let expires = now.checked_add(300).ok_or_else(invalid)?;
        let versions = history(tx, bot, current)?;
        if historical.record.key.revision >= current.key.revision || !versions.contains(historical)
        {
            return Err(invalid());
        }
        restore_allowed(tx, bot, current, &historical.record)?;
        let n: i64 = tx.query_row(
            "SELECT count(*) FROM agent_project_restore_reviews WHERE bot_id=?",
            [bot],
            |r| r.get(0),
        )?;
        if n >= MAX_PROJECT_RESTORE_REVIEWS || versions.len() >= MAX_PROJECT_VERSIONS {
            return Err(invalid());
        }
        let r = RestoreReview {
            current: versions.last().ok_or_else(invalid)?.clone(),
            historical: historical.clone(),
            nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
            issued: now,
            expires,
            bot,
            chat,
            context_digest: restore_context(tx, bot)?,
        };
        // A new review supersedes earlier outstanding reviews of this project.
        tx.execute(
            "UPDATE agent_project_restore_reviews SET used=1 WHERE project_id=? AND used=0",
            [current.key.id],
        )?;
        tx.execute("INSERT INTO agent_project_restore_reviews(nonce,bot_id,chat_id,project_id,current_digest,historical_digest,context_digest,issued,expires) VALUES(?,?,?,?,?,?,?,?,?)",params![r.nonce,bot,chat,current.key.id,r.current.digest,r.historical.digest,r.context_digest,now,expires])?;
        Ok(r)
    })
}
/// Confirmation must be a separate explicit action, with the displayed token.
/// No runs, grants, milestones, commitments, dependencies or old receipts change.
pub fn confirm_restore(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &RestoreReview,
    token: &str,
    now: i64,
) -> rusqlite::Result<ProjectRecord> {
    atomic(tx, || {
        let r = review;
        if token != r.nonce
            || bot != r.bot
            || chat != r.chat
            || now < r.issued
            || now >= r.expires
            || !valid_history_scope(tx, bot, chat)?
        {
            return Err(invalid());
        }
        let valid: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_project_restore_reviews WHERE nonce=? AND bot_id=? AND chat_id=? AND project_id=? AND current_digest=? AND historical_digest=? AND context_digest=? AND issued=? AND expires=? AND used=0)",params![token,bot,chat,r.current.record.key.id,r.current.digest,r.historical.digest,r.context_digest,r.issued,r.expires],|row| row.get(0))?;
        let versions = history(tx, bot, &r.current.record)?;
        if !valid
            || versions.last() != Some(&r.current)
            || !versions.contains(&r.historical)
            || r.historical.record.key.revision >= r.current.record.key.revision
            || restore_context(tx, bot)? != r.context_digest
        {
            return Err(invalid());
        }
        restore_allowed(tx, bot, &r.current.record, &r.historical.record)?;
        let source = &r.historical.record;
        let next = project::apply_project_edit(
            &r.current.record,
            r.current.record.key,
            ProjectEdit {
                title: &source.title,
                objective: &source.objective,
                state: source.state,
                due: source.due,
            },
        )
        .map_err(|_| invalid())?;
        // Historical snapshots retain exact bytes, including legacy whitespace.
        let next = ProjectRecord {
            title: source.title.clone(),
            objective: source.objective.clone(),
            ..next
        };
        append_version(
            tx,
            Version {
                record: next.clone(),
                digest: String::new(),
                baseline: false,
                source_revision: Some(source.key.revision),
                replaced_revision: Some(r.current.record.key.revision),
                chat_id: Some(chat),
                recorded_at: Some(now),
                nonce: Some(token.into()),
            },
        )?;
        if tx.execute("UPDATE agent_projects SET revision=?,title=?,objective=?,state=?,due=? WHERE id=? AND bot_id=? AND revision=?",params![next.key.revision,next.title,next.objective,pstate(next.state),next.due,next.key.id,bot,r.current.record.key.revision])?!=1 { return Err(invalid()); }
        event(
            tx,
            bot,
            next.key.id,
            "project",
            next.key.id,
            "edited",
            now,
            pstate(next.state),
            &next.title,
        )?;
        if tx.execute(
            "UPDATE agent_project_restore_reviews SET used=1 WHERE nonce=? AND used=0",
            [token],
        )? != 1
        {
            return Err(invalid());
        }
        Ok(next)
    })
}

fn pstate(s: ProjectState) -> &'static str {
    match s {
        ProjectState::Active => "active",
        ProjectState::Paused => "paused",
        ProjectState::Completed => "completed",
    }
}
fn cstate(s: CommitmentState) -> &'static str {
    match s {
        CommitmentState::Open => "open",
        CommitmentState::Resolved => "resolved",
        CommitmentState::Cancelled => "cancelled",
    }
}
fn due_valid(d: Option<i64>) -> bool {
    d.is_none_or(|v| v >= 0)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub record: ProjectRecord,
    pub milestones: Vec<MilestoneRecord>,
    pub commitments: Vec<CommitmentRecord>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub sequence: i64,
    pub source: activity::ActivitySource,
    pub action: activity::ActivityAction,
    pub at: i64,
    pub status: String,
    pub label: String,
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Project>> {
    let mut q=c.prepare("SELECT id,revision,title,objective,state,due FROM agent_projects WHERE bot_id=? ORDER BY id DESC LIMIT 33")?;
    let records = q
        .query_map([bot], |r| {
            let p = ProjectRecord {
                key: ProjectKey {
                    id: r.get(0)?,
                    owner_agent: bot,
                    revision: r.get(1)?,
                },
                title: r.get(2)?,
                objective: r.get(3)?,
                state: match r.get::<_, String>(4)?.as_str() {
                    "active" => ProjectState::Active,
                    "paused" => ProjectState::Paused,
                    "completed" => ProjectState::Completed,
                    _ => return Err(invalid()),
                },
                due: r.get(5)?,
            };
            if !due_valid(p.due) {
                return Err(invalid());
            }
            project::validate_project(&p).map_err(|_| invalid())?;
            Ok(p)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if records.len() > 32 {
        return Err(invalid());
    }
    let mut out = Vec::new();
    for record in records {
        let id = record.key.id;
        let mut q=c.prepare("SELECT id,revision,title,due,completed_at,changed_at FROM agent_project_milestones WHERE project_id=? ORDER BY id LIMIT 51")?;
        let milestones = q
            .query_map([id], |r| {
                let m = MilestoneRecord {
                    key: MilestoneKey {
                        id: r.get(0)?,
                        project_id: id,
                        owner_agent: bot,
                        revision: r.get(1)?,
                    },
                    title: r.get(2)?,
                    due: r.get(3)?,
                    completed_at: r.get(4)?,
                    changed_at: r.get(5)?,
                };
                if !due_valid(m.due) {
                    return Err(invalid());
                }
                milestone::validate_milestone(&m).map_err(|_| invalid())?;
                Ok(m)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut q=c.prepare("SELECT id,source_chat,revision,statement,due,state FROM agent_project_commitments WHERE project_id=? ORDER BY id LIMIT 101")?;
        let commitments = q
            .query_map([id], |r| {
                let m = CommitmentRecord {
                    key: CommitmentKey {
                        id: r.get(0)?,
                        agent: bot,
                        source_chat: r.get(1)?,
                        revision: r.get(2)?,
                    },
                    statement: r.get(3)?,
                    due: r.get(4)?,
                    state: match r.get::<_, String>(5)?.as_str() {
                        "open" => CommitmentState::Open,
                        "resolved" => CommitmentState::Resolved,
                        "cancelled" => CommitmentState::Cancelled,
                        _ => return Err(invalid()),
                    },
                };
                if !due_valid(m.due) {
                    return Err(invalid());
                }
                commitment::validate_commitment(&m).map_err(|_| invalid())?;
                Ok(m)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if milestones.len() > 50 || commitments.len() > 100 {
            return Err(invalid());
        }
        out.push(Project {
            record,
            milestones,
            commitments,
        });
    }
    Ok(out)
}
fn exact(tx: &Transaction<'_>, bot: i64, expected: &ProjectRecord) -> rusqlite::Result<Project> {
    if expected.key.owner_agent != bot {
        return Err(invalid());
    }
    list(tx, bot)?
        .into_iter()
        .find(|p| p.record == *expected)
        .ok_or_else(invalid)
}
fn event(
    tx: &Transaction<'_>,
    bot: i64,
    project: i64,
    kind: &str,
    id: i64,
    action: &str,
    now: i64,
    status: &str,
    label: &str,
) -> rusqlite::Result<()> {
    let n:i64=tx.query_row("SELECT count(*) FROM agent_project_events e JOIN agent_projects p ON p.id=e.project_id WHERE p.bot_id=?",[bot],|r|r.get(0))?;
    if n >= 4000 || now < 0 {
        return Err(invalid());
    }
    let mut end = label.len().min(160);
    while !label.is_char_boundary(end) {
        end -= 1;
    }
    let label = label[..end].trim_end();
    tx.execute("INSERT INTO agent_project_events(project_id,kind,source_id,action,recorded_at,status,label) VALUES(?,?,?,?,?,?,?)",params![project,kind,id,action,now,status,label])?;
    Ok(())
}
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&ProjectRecord>,
    edit: ProjectEdit<'_>,
    now: i64,
) -> rusqlite::Result<()> {
    atomic(tx, || save_inner(tx, bot, chat, expected, edit, now))
}
fn save_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&ProjectRecord>,
    edit: ProjectEdit<'_>,
    now: i64,
) -> rusqlite::Result<()> {
    if !history_ready(tx)?
        || now < 0
        || !valid_history_scope(tx, bot, chat)?
        || !due_valid(edit.due)
    {
        return Err(invalid());
    }
    if let Some(old) = expected {
        exact(tx, bot, old)?;
        history(tx, bot, old)?;
        let next = project::apply_project_edit(old, old.key, edit).map_err(|_| invalid())?;
        let action = if old.state == next.state {
            "edited"
        } else {
            match next.state {
                ProjectState::Active => {
                    if old.state == ProjectState::Completed {
                        "reopened"
                    } else {
                        "resumed"
                    }
                }
                ProjectState::Paused => "paused",
                ProjectState::Completed => "completed",
            }
        };
        append_version(
            tx,
            Version {
                record: next.clone(),
                digest: String::new(),
                baseline: false,
                source_revision: None,
                replaced_revision: Some(old.key.revision),
                chat_id: Some(chat),
                recorded_at: Some(now),
                nonce: None,
            },
        )?;
        if tx.execute("UPDATE agent_projects SET revision=?,title=?,objective=?,state=?,due=? WHERE id=? AND bot_id=? AND revision=?",params![next.key.revision,next.title,next.objective,pstate(next.state),next.due,old.key.id,bot,old.key.revision])?!=1{return Err(invalid());}
        event(
            tx,
            bot,
            old.key.id,
            "project",
            old.key.id,
            action,
            now,
            pstate(next.state),
            &next.title,
        )?;
    } else {
        if edit.state != ProjectState::Active || list(tx, bot)?.len() >= 32 {
            return Err(invalid());
        }
        let p = ProjectRecord {
            key: ProjectKey {
                id: 1,
                owner_agent: bot,
                revision: 1,
            },
            title: edit.title.trim().into(),
            objective: edit.objective.trim().into(),
            state: edit.state,
            due: edit.due,
        };
        project::validate_project(&p).map_err(|_| invalid())?;
        tx.execute("INSERT INTO agent_projects(bot_id,revision,title,objective,state,due) VALUES(?,1,?,?,?,?)",params![bot,p.title,p.objective,pstate(p.state),p.due])?;
        let id = tx.last_insert_rowid();
        append_version(
            tx,
            Version {
                record: ProjectRecord {
                    key: ProjectKey { id, ..p.key },
                    ..p.clone()
                },
                digest: String::new(),
                baseline: false,
                source_revision: None,
                replaced_revision: None,
                chat_id: Some(chat),
                recorded_at: Some(now),
                nonce: None,
            },
        )?;
        event(
            tx, bot, id, "project", id, "created", now, "active", &p.title,
        )?;
    }
    Ok(())
}
pub fn add_item(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &ProjectRecord,
    kind: crate::goal_tracking::ItemKind,
    title: &str,
    due: Option<i64>,
    now: i64,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)?
        || expected.state != ProjectState::Active
        || !due_valid(due)
        || now < 0
    {
        return Err(invalid());
    }
    let p = exact(tx, bot, expected)?;
    let project = p.record.key.id;
    match kind {
        crate::goal_tracking::ItemKind::Milestone => {
            if p.milestones.len() >= 50 {
                return Err(invalid());
            }
            let m = MilestoneRecord {
                key: MilestoneKey {
                    id: 1,
                    project_id: project,
                    owner_agent: bot,
                    revision: 1,
                },
                title: title.trim().into(),
                due,
                completed_at: None,
                changed_at: now,
            };
            milestone::validate_milestone(&m).map_err(|_| invalid())?;
            tx.execute("INSERT INTO agent_project_milestones(project_id,revision,title,due,changed_at) VALUES(?,1,?,?,?)",params![project,m.title,due,now])?;
            event(
                tx,
                bot,
                project,
                "milestone",
                tx.last_insert_rowid(),
                "created",
                now,
                "open",
                &m.title,
            )?;
        }
        crate::goal_tracking::ItemKind::Commitment => {
            if p.commitments.len() >= 100 {
                return Err(invalid());
            }
            let m = CommitmentRecord {
                key: CommitmentKey {
                    id: 1,
                    agent: bot,
                    source_chat: chat,
                    revision: 1,
                },
                statement: title.trim().into(),
                due,
                state: CommitmentState::Open,
            };
            commitment::validate_commitment(&m).map_err(|_| invalid())?;
            tx.execute("INSERT INTO agent_project_commitments(project_id,source_chat,revision,statement,due,state) VALUES(?,?,1,?,?,'open')",params![project,chat,m.statement,due])?;
            event(
                tx,
                bot,
                project,
                "commitment",
                tx.last_insert_rowid(),
                "created",
                now,
                "open",
                &m.statement,
            )?;
        }
    }
    Ok(())
}
pub fn change_milestone(
    tx: &Transaction<'_>,
    bot: i64,
    expected: &MilestoneRecord,
    action: MilestoneAction,
    now: i64,
) -> rusqlite::Result<()> {
    let p = list(tx, bot)?
        .into_iter()
        .find(|p| p.record.key.id == expected.key.project_id && p.milestones.contains(expected))
        .ok_or_else(invalid)?;
    let next = milestone::transition_milestone(expected, expected.key, action, now)
        .map_err(|_| invalid())?;
    if tx.execute("UPDATE agent_project_milestones SET revision=?,completed_at=?,changed_at=? WHERE id=? AND project_id=? AND revision=?",params![next.key.revision,next.completed_at,next.changed_at,expected.key.id,p.record.key.id,expected.key.revision])?!=1{return Err(invalid());}
    let (action, status) = if next.completed_at.is_some() {
        ("completed", "completed")
    } else {
        ("reopened", "open")
    };
    event(
        tx,
        bot,
        p.record.key.id,
        "milestone",
        expected.key.id,
        action,
        now,
        status,
        &next.title,
    )
}
pub fn change_commitment(
    tx: &Transaction<'_>,
    bot: i64,
    project: i64,
    expected: &CommitmentRecord,
    action: CommitmentAction,
    now: i64,
) -> rusqlite::Result<()> {
    if !list(tx, bot)?
        .iter()
        .any(|p| p.record.key.id == project && p.commitments.contains(expected))
    {
        return Err(invalid());
    }
    let next =
        commitment::transition_commitment(expected, expected.key, action).map_err(|_| invalid())?;
    if tx.execute("UPDATE agent_project_commitments SET revision=?,state=? WHERE id=? AND project_id=? AND revision=?",params![next.key.revision,cstate(next.state),expected.key.id,project,expected.key.revision])?!=1{return Err(invalid());}
    event(
        tx,
        bot,
        project,
        "commitment",
        expected.key.id,
        match action {
            CommitmentAction::Resolve => "resolved",
            CommitmentAction::Cancel => "cancelled",
            CommitmentAction::Reopen => "reopened",
        },
        now,
        cstate(next.state),
        &next.statement,
    )
}
pub fn events(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Event>> {
    use activity::{ActivityAction as A, ActivitySource as S};
    let mut q=c.prepare("SELECT e.id,e.project_id,e.kind,e.source_id,e.action,e.recorded_at,e.status,e.label FROM agent_project_events e JOIN agent_projects p ON p.id=e.project_id WHERE p.bot_id=? ORDER BY e.id DESC LIMIT 100")?;
    let v = q
        .query_map([bot], |r| {
            let id = r.get(3)?;
            let project = r.get(1)?;
            Ok(Event {
                sequence: r.get(0)?,
                source: match r.get::<_, String>(2)?.as_str() {
                    "project" if project == id => S::Project(id),
                    "milestone" => S::Milestone {
                        project_id: project,
                        milestone_id: id,
                    },
                    "commitment" => S::Commitment(id),
                    _ => return Err(invalid()),
                },
                action: match r.get::<_, String>(4)?.as_str() {
                    "created" => A::Created,
                    "edited" => A::Edited,
                    "paused" => A::Paused,
                    "resumed" => A::Resumed,
                    "completed" => A::Completed,
                    "reopened" => A::Reopened,
                    "resolved" => A::Resolved,
                    "cancelled" => A::Cancelled,
                    _ => return Err(invalid()),
                },
                at: r.get(5)?,
                status: r.get(6)?,
                label: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows(&v).map_err(|_| invalid())?;
    Ok(v)
}
pub fn rows(events: &[Event]) -> Result<Vec<String>, &'static str> {
    let input = events
        .iter()
        .map(|e| activity::RecordedEvent {
            sequence: e.sequence,
            source: e.source,
            action: e.action,
            recorded_at: e.at,
            status_key: &e.status,
            label: &e.label,
        })
        .collect::<Vec<_>>();
    Ok(activity::build_activity_rows(&input)?
        .into_iter()
        .map(|r| {
            format!(
                "#{} · {:?} · {:?} · {} · {} · UTC epoch {}",
                r.sequence, r.source, r.action, r.status, r.label, r.recorded_at
            )
        })
        .collect())
}
pub fn progress(
    p: &Project,
    now: i64,
) -> Result<crate::milestone_progress::MilestoneSummary, &'static str> {
    crate::milestone_progress::summarize_milestones(
        now,
        &p.milestones
            .iter()
            .map(milestone::progress_input)
            .collect::<Result<Vec<_>, _>>()?,
    )
}
pub fn attention(
    p: &Project,
    now: i64,
) -> Result<Vec<crate::commitment_attention::RankedCommitment>, &'static str> {
    crate::commitment_attention::rank_commitments(
        now,
        &p.commitments
            .iter()
            .map(commitment::attention_input)
            .collect::<Result<Vec<_>, _>>()?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(c: &mut Connection) {
        c.execute_batch(
            "PRAGMA foreign_keys=ON;
            CREATE TABLE bots(id INTEGER PRIMARY KEY);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
            INSERT INTO bots VALUES(0),(1);
            INSERT INTO chats VALUES(10,0),(11,0),(20,1);",
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        crate::project_links::migrate(&tx).unwrap();
        crate::project_status_sharing::migrate(&tx).unwrap();
        tx.commit().unwrap();
    }
    fn edit(title: &str, state: ProjectState) -> ProjectEdit<'_> {
        ProjectEdit {
            title,
            objective: "Exact objective\nline two",
            state,
            due: Some(900),
        }
    }
    fn create(c: &mut Connection) -> ProjectRecord {
        let tx = c.transaction().unwrap();
        save(&tx, 0, 10, None, edit("Original", ProjectState::Active), 1).unwrap();
        tx.commit().unwrap();
        list(c, 0).unwrap().remove(0).record
    }
    fn revise(c: &mut Connection, old: &ProjectRecord, state: ProjectState) -> ProjectRecord {
        let tx = c.transaction().unwrap();
        save(&tx, 0, 10, Some(old), edit("Changed", state), 2).unwrap();
        tx.commit().unwrap();
        list(c, 0)
            .unwrap()
            .into_iter()
            .find(|p| p.record.key.id == old.key.id)
            .unwrap()
            .record
    }
    fn review(c: &mut Connection, current: &ProjectRecord) -> RestoreReview {
        let old = history(c, 0, current).unwrap().remove(0);
        let tx = c.transaction().unwrap();
        let r = review_restore(&tx, 0, 10, current, &old, 10).unwrap();
        tx.commit().unwrap();
        r
    }
    fn raw_grants(c: &Connection) -> Vec<(i64, i64, i64, i64, i64, bool)> {
        c.prepare("SELECT id,source,recipient,project_id,revision,revoked FROM project_status_grants ORDER BY id").unwrap()
            .query_map([],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).unwrap()
            .collect::<rusqlite::Result<Vec<_>>>().unwrap()
    }
    #[test]
    fn project_restore_exact_scope_forgery_expiry_supersession_and_replay() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let first = create(&mut c);
        let current = revise(&mut c, &first, ProjectState::Paused);
        let old = history(&c, 0, &current).unwrap().remove(0);
        {
            let tx = c.transaction().unwrap();
            let latest = history(&tx, 0, &current).unwrap().pop().unwrap();
            assert!(review_restore(&tx, 0, 10, &current, &latest, 10).is_err());
            assert!(review_restore(&tx, 1, 20, &current, &old, 10).is_err());
            assert!(review_restore(&tx, 0, 20, &current, &old, 10).is_err());
            let mut forged = old.clone();
            forged.record.title = "Forged".into();
            forged.digest = version_digest(&forged);
            assert!(review_restore(&tx, 0, 10, &current, &forged, 10).is_err());
            assert!(review_restore(&tx, 0, 10, &current, &old, i64::MAX).is_err());
            tx.commit().unwrap();
        }
        let superseded = review(&mut c, &current);
        let r = review(&mut c, &current);
        let tx = c.transaction().unwrap();
        assert!(confirm_restore(&tx, 0, 10, &superseded, &superseded.nonce, 11).is_err());
        for (bot, chat, time, token) in [
            (1, 20, 11, r.nonce.as_str()),
            (0, 11, 11, r.nonce.as_str()),
            (0, 10, 9, r.nonce.as_str()),
            (0, 10, 310, r.nonce.as_str()),
            (0, 10, 11, "forged"),
        ] {
            assert!(confirm_restore(&tx, bot, chat, &r, token, time).is_err());
        }
        let mut forged = r.clone();
        forged.historical.record.objective = "Forged".into();
        assert!(confirm_restore(&tx, 0, 10, &forged, &r.nonce, 11).is_err());
        tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).is_err());
        assert!(review_restore(&tx, 0, 10, &current, &old, 11).is_err());
        tx.execute("DELETE FROM archived_conversations WHERE chat_id=10", [])
            .unwrap();
        let next = confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).unwrap();
        assert_eq!(next.key.revision, 3);
        assert_eq!(
            (&next.title, &next.objective, next.state, next.due),
            (&first.title, &first.objective, first.state, first.due)
        );
        assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 12).is_err());
        let rows = history(&tx, 0, &next).unwrap();
        assert_eq!(rows[0], old);
        assert_eq!(rows[2].source_revision, Some(1));
        assert_eq!(rows[2].replaced_revision, Some(2));
        assert_eq!(rows[2].chat_id, Some(10));
        assert_eq!(rows[2].nonce.as_deref(), Some(r.nonce.as_str()));
        assert!(
            tx.execute("UPDATE agent_project_versions SET digest='forged'", [])
                .is_err()
        );
        assert!(
            tx.execute("DELETE FROM agent_project_versions", [])
                .is_err()
        );
        assert!(
            tx.execute("UPDATE agent_project_restore_reviews SET used=0", [])
                .is_err()
        );
        assert!(
            tx.execute("DELETE FROM agent_project_restore_reviews", [])
                .is_err()
        );
        tx.commit().unwrap();
    }
    #[test]
    fn project_restore_preserves_items_grants_graph_and_receipts_and_reopens() {
        let path = std::env::temp_dir().join(format!(
            "tara-project-revisions-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut c = Connection::open(&path).unwrap();
        fixture(&mut c);
        let first = create(&mut c);
        {
            let tx = c.transaction().unwrap();
            add_item(
                &tx,
                0,
                10,
                &first,
                crate::goal_tracking::ItemKind::Milestone,
                "Milestone",
                None,
                2,
            )
            .unwrap();
            add_item(
                &tx,
                0,
                10,
                &first,
                crate::goal_tracking::ItemKind::Commitment,
                "Commitment",
                None,
                2,
            )
            .unwrap();
            tx.execute("INSERT INTO project_status_grants(source,recipient,project_id,revision) VALUES(0,1,?,1)",[first.key.id]).unwrap();
            tx.commit().unwrap();
        }
        let current = revise(&mut c, &first, ProjectState::Completed);
        {
            let p = list(&c, 0).unwrap().remove(0);
            let tx = c.transaction().unwrap();
            change_milestone(&tx, 0, &p.milestones[0], MilestoneAction::Complete, 3).unwrap();
            change_commitment(
                &tx,
                0,
                first.key.id,
                &p.commitments[0],
                CommitmentAction::Cancel,
                3,
            )
            .unwrap();
            tx.commit().unwrap();
        }
        c.execute("INSERT INTO project_status_grants(source,recipient,project_id,revision) VALUES(0,1,?,?)",params![current.key.id,current.key.revision]).unwrap();
        c.execute("INSERT INTO project_status_grants(source,recipient,project_id,revision,revoked) VALUES(0,1,?,1,1)",[first.key.id]).unwrap();
        let before = list(&c, 0).unwrap().remove(0);
        let receipts = events(&c, 0).unwrap();
        let shares = raw_grants(&c);
        assert!(
            crate::project_status_sharing::list(&c, 0)
                .unwrap()
                .iter()
                .any(|g| g.title.is_some())
        );
        let r = review(&mut c, &current);
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        assert!(history_ready(&c).unwrap());
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let restored = confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).unwrap();
        tx.commit().unwrap();
        let after = list(&c, 0).unwrap().remove(0);
        assert_eq!(after.record, restored);
        assert_eq!(after.milestones, before.milestones);
        assert_eq!(after.commitments, before.commitments);
        assert_eq!(raw_grants(&c), shares);
        assert!(
            crate::project_status_sharing::list(&c, 0)
                .unwrap()
                .iter()
                .all(|g| g.title.is_none())
        );
        assert_eq!(
            crate::project_links::list(&c, 0).unwrap(),
            Vec::<crate::project_links::Edge>::new()
        );
        assert!(receipts.iter().all(|r| events(&c, 0).unwrap().contains(r)));
        assert_eq!(events(&c, 0).unwrap().len(), receipts.len() + 1);
        drop(c);
        let c = Connection::open(&path).unwrap();
        let rows = history(&c, 0, &restored).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].source_revision, Some(1));
        assert_eq!(list(&c, 0).unwrap().remove(0), after);
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn project_restore_rejects_stale_items_grants_current_and_linked_state_changes() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let first = create(&mut c);
        let current = revise(&mut c, &first, ProjectState::Completed);
        let r = review(&mut c, &current);
        {
            let tx = c.transaction().unwrap();
            tx.execute("INSERT INTO project_status_grants(source,recipient,project_id,revision) VALUES(0,1,?,?)",params![current.key.id,current.key.revision]).unwrap();
            assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).is_err());
            tx.commit().unwrap();
        }
        let r = review(&mut c, &current);
        {
            let tx = c.transaction().unwrap();
            // Grant/revoke cycle still invalidates exact reviewed authority.
            tx.execute("UPDATE project_status_grants SET revoked=1", [])
                .unwrap();
            assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).is_err());
            tx.commit().unwrap();
        }
        let r = review(&mut c, &current);
        let other = create(&mut c);
        {
            let tx = c.transaction().unwrap();
            crate::project_links::change(&tx, 0, 10, &[], &other, &current, true).unwrap();
            assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).is_err());
            assert!(review_restore(&tx, 0, 10, &current, &r.historical, 12).is_err());
            tx.commit().unwrap();
        }
        // Same-state restoration of title/objective/due preserves linked graph.
        let newer = revise(&mut c, &current, ProjectState::Completed);
        let historical = history(&c, 0, &newer).unwrap().remove(1);
        let edges = crate::project_links::list(&c, 0).unwrap();
        let tx = c.transaction().unwrap();
        let r = review_restore(&tx, 0, 10, &newer, &historical, 20).unwrap();
        confirm_restore(&tx, 0, 10, &r, &r.nonce, 21).unwrap();
        assert_eq!(crate::project_links::list(&tx, 0).unwrap(), edges);
        tx.commit().unwrap();
    }
    #[test]
    fn project_restore_rechecks_current_responsibilities_and_review_capacity() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let first = create(&mut c);
        let tx = c.transaction().unwrap();
        add_item(
            &tx,
            0,
            10,
            &first,
            crate::goal_tracking::ItemKind::Milestone,
            "M",
            None,
            2,
        )
        .unwrap();
        add_item(
            &tx,
            0,
            10,
            &first,
            crate::goal_tracking::ItemKind::Commitment,
            "C",
            None,
            2,
        )
        .unwrap();
        tx.commit().unwrap();
        let current = revise(&mut c, &first, ProjectState::Paused);
        let r = review(&mut c, &current);
        let p = list(&c, 0).unwrap().remove(0);
        let tx = c.transaction().unwrap();
        change_milestone(&tx, 0, &p.milestones[0], MilestoneAction::Complete, 11).unwrap();
        assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 12).is_err());
        tx.commit().unwrap();
        let r = review(&mut c, &current);
        let tx = c.transaction().unwrap();
        change_commitment(
            &tx,
            0,
            current.key.id,
            &p.commitments[0],
            CommitmentAction::Cancel,
            11,
        )
        .unwrap();
        assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 12).is_err());
        tx.commit().unwrap();
        let r = review(&mut c, &current);
        let newer = revise(&mut c, &current, ProjectState::Paused);
        let tx = c.transaction().unwrap();
        assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 12).is_err());
        assert!(history(&tx, 0, &current).is_err());
        // Capacity includes consumed/superseded reviews; nothing is pruned.
        let count: i64 = tx
            .query_row(
                "SELECT count(*) FROM agent_project_restore_reviews",
                [],
                |r| r.get(0),
            )
            .unwrap();
        for i in count..MAX_PROJECT_RESTORE_REVIEWS {
            tx.execute("INSERT INTO agent_project_restore_reviews(nonce,bot_id,chat_id,project_id,current_digest,historical_digest,context_digest,issued,expires,used) VALUES(?,0,10,?,'test','test','test',0,300,1)",params![format!("capacity-{i}"),current.key.id]).unwrap();
        }
        let old = history(&tx, 0, &newer).unwrap().remove(0);
        assert!(review_restore(&tx, 0, 10, &newer, &old, 20).is_err());
        assert_eq!(
            tx.query_row(
                "SELECT count(*) FROM agent_project_restore_reviews",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            MAX_PROJECT_RESTORE_REVIEWS
        );
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0].record, newer);
    }
    #[test]
    fn project_history_legacy_current_only_readiness_and_corruption_fail_closed() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        assert!(history_ready(&c).unwrap());
        c.execute("INSERT INTO agent_projects(bot_id,revision,title,objective,state,due) VALUES(0,7,' Legacy ',' Exact objective ','paused',NULL)",[]).unwrap();
        let legacy = list(&c, 0).unwrap().remove(0).record;
        assert!(history(&c, 0, &legacy).is_err());
        c.execute_batch("DROP TRIGGER project_versions_no_update")
            .unwrap();
        assert!(!history_ready(&c).unwrap());
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(history_ready(&c).unwrap());
        let baseline = history(&c, 0, &legacy).unwrap();
        assert_eq!(baseline.len(), 1);
        assert_eq!(baseline[0].record, legacy);
        assert!(baseline[0].baseline);
        assert_eq!(baseline[0].recorded_at, None);
        let current = revise(&mut c, &legacy, ProjectState::Completed);
        let r = review(&mut c, &current);
        let tx = c.transaction().unwrap();
        let next = confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).unwrap();
        assert_eq!(next.title, " Legacy ");
        assert_eq!(next.objective, " Exact objective ");
        assert_eq!(next.key.revision, 9);
        tx.commit().unwrap();
        // Simulate corrupt stored bytes; a missing trigger is itself unready.
        c.execute_batch("DROP TRIGGER project_versions_no_update; UPDATE agent_project_versions SET digest='forged' WHERE revision=7").unwrap();
        assert!(history(&c, 0, &next).is_err());
        let tx = c.transaction().unwrap();
        assert!(migrate(&tx).is_err());
        tx.commit().unwrap();
        assert!(!history_ready(&c).unwrap());
    }
    #[test]
    fn project_history_capacity_and_midwrite_failures_are_atomic_even_if_caller_commits() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let first = create(&mut c);
        let current = revise(&mut c, &first, ProjectState::Paused);
        let r = review(&mut c, &current);
        let before_events = events(&c, 0).unwrap();
        let before_history = history(&c, 0, &current).unwrap();
        c.execute_batch("CREATE TRIGGER synthetic_event_failure BEFORE INSERT ON agent_project_events BEGIN SELECT RAISE(ABORT,'synthetic failure'); END").unwrap();
        let tx = c.transaction().unwrap();
        assert!(
            save(
                &tx,
                0,
                10,
                Some(&current),
                edit("Fail", ProjectState::Active),
                11
            )
            .is_err()
        );
        assert!(
            save(
                &tx,
                0,
                10,
                None,
                edit("Fail create", ProjectState::Active),
                11
            )
            .is_err()
        );
        assert!(confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap().len(), 1);
        assert_eq!(list(&c, 0).unwrap()[0].record, current);
        assert_eq!(history(&c, 0, &current).unwrap(), before_history);
        assert_eq!(events(&c, 0).unwrap(), before_events);
        c.execute_batch("DROP TRIGGER synthetic_event_failure")
            .unwrap();
        let tx = c.transaction().unwrap();
        let mut latest = confirm_restore(&tx, 0, 10, &r, &r.nonce, 11).unwrap();
        tx.commit().unwrap();
        for i in 3..MAX_PROJECT_VERSIONS {
            let tx = c.transaction().unwrap();
            save(
                &tx,
                0,
                10,
                Some(&latest),
                edit("Bounded", ProjectState::Active),
                i as i64 + 20,
            )
            .unwrap();
            tx.commit().unwrap();
            latest = list(&c, 0).unwrap().remove(0).record;
        }
        let before = history(&c, 0, &latest).unwrap();
        assert_eq!(before.len(), MAX_PROJECT_VERSIONS);
        let tx = c.transaction().unwrap();
        assert!(
            save(
                &tx,
                0,
                10,
                Some(&latest),
                edit("Over capacity", ProjectState::Active),
                200
            )
            .is_err()
        );
        assert!(review_restore(&tx, 0, 10, &latest, &before[0], 200).is_err());
        tx.commit().unwrap();
        assert_eq!(history(&c, 0, &latest).unwrap(), before);
    }
    #[test]
    fn scoped_project_lifecycle_and_history_survive_restart() {
        use crate::{app::State, goal_tracking::ItemKind, storage::Store};
        let path =
            std::env::temp_dir().join(format!("tara-project-store-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let edit = ProjectEdit {
            title: "Synthetic project",
            objective: "Synthetic objective",
            state: ProjectState::Active,
            due: Some(500),
        };
        store.save_project(0, chat, None, edit, 10).unwrap();
        let p = store.projects(0).unwrap().remove(0).record;
        assert!(store.projects(1).unwrap().is_empty());
        assert!(store.save_project(1, chat, Some(&p), edit, 11).is_err());
        store
            .add_project_item(
                0,
                chat,
                &p,
                ItemKind::Milestone,
                "First milestone",
                Some(20),
                12,
            )
            .unwrap();
        store
            .add_project_item(
                0,
                chat,
                &p,
                ItemKind::Commitment,
                "Review result",
                Some(30),
                13,
            )
            .unwrap();
        let project = store.projects(0).unwrap().remove(0);
        let m = project.milestones[0].clone();
        let c = project.commitments[0].clone();
        assert_eq!(progress(&project, 40).unwrap().overdue_ids, [m.key.id]);
        assert_eq!(attention(&project, 40).unwrap()[0].id, c.key.id);
        assert!(
            store
                .change_project_milestone(1, &m, MilestoneAction::Complete, 40)
                .is_err()
        );
        store
            .change_project_milestone(0, &m, MilestoneAction::Complete, 40)
            .unwrap();
        assert!(
            store
                .change_project_milestone(0, &m, MilestoneAction::Complete, 41)
                .is_err()
        );
        store
            .change_project_commitment(0, p.key.id, &c, CommitmentAction::Cancel, 41)
            .unwrap();
        let paused = ProjectEdit {
            state: ProjectState::Paused,
            ..edit
        };
        store.save_project(0, chat, Some(&p), paused, 42).unwrap();
        assert!(
            store
                .add_project_item(0, chat, &p, ItemKind::Milestone, "Stale", None, 43)
                .is_err()
        );
        let current = store.projects(0).unwrap().remove(0);
        assert!(
            store
                .add_project_item(
                    0,
                    chat,
                    &current.record,
                    ItemKind::Milestone,
                    "Paused",
                    None,
                    43
                )
                .is_err()
        );
        assert_eq!(progress(&current, 43).unwrap().complete, 1);
        assert!(attention(&current, 43).unwrap().is_empty());
        assert_eq!(store.project_events(0).unwrap().len(), 6);
        assert!(store.project_events(1).unwrap().is_empty());
        assert!(store.runs().unwrap().is_empty());
        assert!(
            !store
                .personal_context(0)
                .unwrap()
                .contains("Synthetic objective")
        );
        drop(store);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        let current = store.projects(0).unwrap().remove(0);
        assert_eq!(current.record.state, ProjectState::Paused);
        assert_eq!(current.commitments[0].state, CommitmentState::Cancelled);
        assert_eq!(rows(&store.project_events(0).unwrap()).unwrap().len(), 6);
        store
            .change_project_commitment(
                0,
                p.key.id,
                &current.commitments[0],
                CommitmentAction::Reopen,
                44,
            )
            .unwrap();
        assert_eq!(store.project_events(0).unwrap().len(), 7);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
