//! Project-scoped graph validation. Readiness does not schedule or dispatch.

use crate::project_record::{ProjectKey, ProjectState};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectNode<'a> {
    pub key: ProjectKey,
    pub state: Option<ProjectState>,
    pub depends_on: &'a [i64],
}

pub fn ready_projects(owner: i64, nodes: &[ProjectNode<'_>]) -> Result<Vec<i64>, &'static str> {
    if owner < 0 || nodes.len() > 32 {
        return Err("invalid owner or too many projects");
    }
    let mut graph = BTreeMap::new();
    for n in nodes {
        if n.key.id <= 0
            || n.key.owner_agent != owner
            || n.key.revision <= 0
            || n.depends_on.len() > 16
            || graph.insert(n.key.id, n).is_some()
        {
            return Err("invalid, duplicate, or cross-owner project node");
        }
    }
    for (&id, n) in &graph {
        let mut distinct = BTreeSet::new();
        for &dep in n.depends_on {
            if dep == id || !graph.contains_key(&dep) || !distinct.insert(dep) {
                return Err("self, missing, or duplicate project dependency");
            }
        }
    }
    // Topological elimination is structural, regardless of recorded completion.
    let mut visited = BTreeSet::new();
    for _ in 0..graph.len() {
        let next = graph
            .iter()
            .find_map(|(&id, n)| {
                (!visited.contains(&id) && n.depends_on.iter().all(|dep| visited.contains(dep)))
                    .then_some(id)
            })
            .ok_or("cyclic project dependencies")?;
        visited.insert(next);
    }
    Ok(graph
        .into_iter()
        .filter_map(|(id, n)| {
            (n.state == Some(ProjectState::Active)
                && n.depends_on.iter().all(|dep| {
                    nodes.iter().any(|other| {
                        other.key.id == *dep && other.state == Some(ProjectState::Completed)
                    })
                }))
            .then_some(id)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(id: i64, state: Option<ProjectState>, depends_on: &[i64]) -> ProjectNode<'_> {
        ProjectNode {
            key: ProjectKey {
                id,
                owner_agent: 0,
                revision: 1,
            },
            state,
            depends_on,
        }
    }
    #[test]
    fn returns_id_ordered_active_nodes_with_explicit_completion_only() {
        use ProjectState::*;
        let n = [
            node(5, Some(Active), &[2]),
            node(3, None, &[]),
            node(4, Some(Active), &[3]),
            node(2, Some(Completed), &[]),
            node(1, Some(Active), &[]),
            node(6, Some(Paused), &[]),
        ];
        assert_eq!(ready_projects(0, &n), Ok(vec![1, 5]));
    }
    #[test]
    fn rejects_cycles_self_missing_duplicates_and_cross_owner() {
        use ProjectState::*;
        assert!(ready_projects(0, &[node(1, Some(Active), &[1])]).is_err());
        assert!(ready_projects(0, &[node(1, Some(Active), &[8])]).is_err());
        assert!(
            ready_projects(
                0,
                &[
                    node(1, Some(Completed), &[2]),
                    node(2, Some(Completed), &[1])
                ]
            )
            .is_err()
        );
        assert!(ready_projects(0, &[node(1, Some(Active), &[2, 2]), node(2, None, &[])]).is_err());
        assert!(ready_projects(1, &[node(1, Some(Active), &[])]).is_err());
    }
}
