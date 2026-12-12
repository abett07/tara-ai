//! Display direct project prerequisites. Not a graph validator or dispatcher.

use crate::project_record::{ProjectKey, ProjectState};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dependency<'a> {
    pub key: ProjectKey,
    pub title: &'a str,
    pub observed_state: Option<ProjectState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyDisplay {
    NoneRequired,
    Ready,
    Blocked,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Preview<'a> {
    pub project: ProjectKey,
    pub rows: Vec<Dependency<'a>>,
    pub status: DependencyDisplay,
}

pub fn preview_dependencies<'a>(
    project: ProjectKey,
    dependencies: &[Dependency<'a>],
) -> Result<Preview<'a>, &'static str> {
    if project.id <= 0
        || project.owner_agent < 0
        || project.revision <= 0
        || dependencies.len() > 25
    {
        return Err("invalid project or dependency count");
    }
    let mut rows = BTreeMap::new();
    for &d in dependencies {
        let k = d.key;
        if k.owner_agent != project.owner_agent
            || k.id <= 0
            || k.id == project.id
            || k.revision <= 0
            || d.title.len() > 120
            || d.title.trim().is_empty()
            || d.title.chars().any(char::is_control)
            || rows.insert(k.id, d).is_some()
        {
            return Err("invalid, duplicate, or cross-owner dependency");
        }
    }
    let status = if rows.is_empty() {
        DependencyDisplay::NoneRequired
    } else if rows
        .values()
        .all(|d| d.observed_state == Some(ProjectState::Completed))
    {
        DependencyDisplay::Ready
    } else {
        DependencyDisplay::Blocked
    };
    Ok(Preview {
        project,
        rows: rows.into_values().collect(),
        status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: ProjectKey = ProjectKey {
        id: 1,
        owner_agent: 0,
        revision: 1,
    };
    const DONE: Dependency<'_> = Dependency {
        key: ProjectKey { id: 3, ..P },
        title: "Reviewed",
        observed_state: Some(ProjectState::Completed),
    };
    #[test]
    fn shows_missing_state_and_requires_explicit_completion() {
        let missing = Dependency {
            key: ProjectKey { id: 2, ..P },
            observed_state: None,
            ..DONE
        };
        let view = preview_dependencies(P, &[DONE, missing]).unwrap();
        assert_eq!(view.rows, [missing, DONE]);
        assert_eq!(view.status, DependencyDisplay::Blocked);
        assert_eq!(
            preview_dependencies(P, &[DONE]).unwrap().status,
            DependencyDisplay::Ready
        );
        assert_eq!(
            preview_dependencies(P, &[]).unwrap().status,
            DependencyDisplay::NoneRequired
        );
    }
    #[test]
    fn rejects_cross_owner_self_and_duplicate_rows() {
        let other = Dependency {
            key: ProjectKey {
                owner_agent: 1,
                ..DONE.key
            },
            ..DONE
        };
        assert!(preview_dependencies(P, &[other]).is_err());
        assert!(preview_dependencies(P, &[Dependency { key: P, ..DONE }]).is_err());
        assert!(preview_dependencies(P, &[DONE, DONE]).is_err());
    }
}
