//! Same-agent project dependency review. Readiness is descriptive, never approval.
use crate::{
    project_record::ProjectState,
    project_store::Project,
    team_dependencies::{self, Node, TaskState},
};
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub dependent: i64,
    pub prerequisite: i64,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS agent_project_dependencies(bot_id INTEGER NOT NULL,dependent INTEGER NOT NULL REFERENCES agent_projects(id),prerequisite INTEGER NOT NULL REFERENCES agent_projects(id),PRIMARY KEY(bot_id,dependent,prerequisite),CHECK(dependent<>prerequisite));")
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Edge>> {
    let mut q=c.prepare("SELECT dependent,prerequisite FROM agent_project_dependencies WHERE bot_id=? ORDER BY dependent,prerequisite LIMIT 133")?;
    let edges = q
        .query_map([bot], |r| {
            Ok(Edge {
                dependent: r.get(0)?,
                prerequisite: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    validate(bot, &crate::project_store::list(c, bot)?, &edges)?;
    Ok(edges)
}
fn validate(bot: i64, projects: &[Project], edges: &[Edge]) -> rusqlite::Result<()> {
    if edges.len() > 132 {
        return Err(invalid());
    }
    let ids = edges
        .iter()
        .flat_map(|e| [e.dependent, e.prerequisite])
        .collect::<std::collections::BTreeSet<_>>();
    if ids.len() > team_dependencies::MAX_NODES {
        return Err(invalid());
    }
    let mut nodes = Vec::new();
    for id in ids {
        let p = projects
            .iter()
            .find(|p| p.record.key.id == id && p.record.key.owner_agent == bot)
            .ok_or_else(invalid)?;
        nodes.push(Node {
            id,
            assigned_agent_id: bot,
            assigned_chat_id: 1,
            dependencies: edges
                .iter()
                .filter(|e| e.dependent == id)
                .map(|e| e.prerequisite)
                .collect(),
            state: if p.record.state == ProjectState::Completed {
                TaskState::Completed
            } else {
                TaskState::Pending
            },
        });
    }
    team_dependencies::validate_graph(&nodes).map_err(|_| invalid())
}
pub fn unresolved(projects: &[Project], edges: &[Edge], dependent: i64) -> Vec<i64> {
    edges
        .iter()
        .filter(|e| {
            e.dependent == dependent
                && !projects.iter().any(|p| {
                    p.record.key.id == e.prerequisite && p.record.state == ProjectState::Completed
                })
        })
        .map(|e| e.prerequisite)
        .collect()
}
pub fn change(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &[Edge],
    dependent: &crate::project_record::ProjectRecord,
    prerequisite: &crate::project_record::ProjectRecord,
    add: bool,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)? || list(tx, bot)? != expected {
        return Err(invalid());
    }
    let projects = crate::project_store::list(tx, bot)?;
    if dependent.key.owner_agent != bot
        || prerequisite.key.owner_agent != bot
        || !projects.iter().any(|p| p.record == *dependent)
        || !projects.iter().any(|p| p.record == *prerequisite)
    {
        return Err(invalid());
    }
    let edge = Edge {
        dependent: dependent.key.id,
        prerequisite: prerequisite.key.id,
    };
    let mut next = expected.to_vec();
    if add {
        if next.contains(&edge) {
            return Err(invalid());
        }
        next.push(edge.clone());
    } else {
        if !next.contains(&edge) {
            return Err(invalid());
        }
        next.retain(|e| e != &edge);
    }
    validate(bot, &projects, &next)?;
    let changed = if add {
        tx.execute(
            "INSERT INTO agent_project_dependencies VALUES(?,?,?)",
            params![bot, edge.dependent, edge.prerequisite],
        )?
    } else {
        tx.execute("DELETE FROM agent_project_dependencies WHERE bot_id=? AND dependent=? AND prerequisite=?",params![bot,edge.dependent,edge.prerequisite])?
    };
    if changed != 1 {
        return Err(invalid());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_project_dependencies_survive_and_reject_cycles() {
        use crate::{
            app::State,
            project_record::{ProjectEdit, ProjectState},
            storage::Store,
        };
        let path =
            std::env::temp_dir().join(format!("tara-project-links-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        for title in ["A", "B", "C"] {
            store
                .save_project(
                    0,
                    chat,
                    None,
                    ProjectEdit {
                        title,
                        objective: "Synthetic",
                        state: ProjectState::Active,
                        due: None,
                    },
                    10,
                )
                .unwrap();
        }
        let p = store.projects(0).unwrap();
        let (a, b, c) = (&p[0].record, &p[1].record, &p[2].record);
        store.change_project_link(0, chat, &[], a, b, true).unwrap();
        let e = store.project_links(0).unwrap();
        assert_eq!(unresolved(&p, &e, a.key.id), [b.key.id]);
        assert!(store.change_project_link(0, chat, &[], b, c, true).is_err());
        store.change_project_link(0, chat, &e, b, c, true).unwrap();
        let e = store.project_links(0).unwrap();
        assert!(store.change_project_link(0, chat, &e, c, a, true).is_err());
        assert!(store.change_project_link(1, chat, &[], a, b, true).is_err());
        store
            .save_project(
                0,
                chat,
                Some(b),
                ProjectEdit {
                    title: &b.title,
                    objective: &b.objective,
                    state: ProjectState::Completed,
                    due: None,
                },
                11,
            )
            .unwrap();
        let p = store.projects(0).unwrap();
        assert!(unresolved(&p, &e, a.key.id).is_empty());
        assert!(store.change_project_link(0, chat, &e, a, b, false).is_err());
        drop(store);
        let mut store = State::from_store(Store::open(&path).unwrap())
            .unwrap()
            .store
            .unwrap();
        assert_eq!(store.project_links(0).unwrap(), e);
        assert!(store.project_links(1).unwrap().is_empty());
        assert!(store.runs().unwrap().is_empty());
        store
            .change_project_link(0, chat, &e, &p[0].record, &p[1].record, false)
            .unwrap();
        assert_eq!(store.project_links(0).unwrap().len(), 1);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
