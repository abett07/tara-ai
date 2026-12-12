//! Agent-scoped projects and explicitly managed responsibilities. No context injection or dispatch.
use crate::{
    commitment_record as commitment, milestone_record as milestone,
    project_activity_rows as activity, project_record as project,
};
use commitment::{CommitmentAction, CommitmentKey, CommitmentRecord, CommitmentState};
use milestone::{MilestoneAction, MilestoneKey, MilestoneRecord};
use project::{ProjectEdit, ProjectKey, ProjectRecord, ProjectState};
use rusqlite::{Connection, Transaction, params};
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
        action TEXT NOT NULL,recorded_at INTEGER NOT NULL,status TEXT NOT NULL,label TEXT NOT NULL);")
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
    if !crate::runs::owner_exists(tx, bot, chat)? || !due_valid(edit.due) {
        return Err(invalid());
    }
    if let Some(old) = expected {
        exact(tx, bot, old)?;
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
