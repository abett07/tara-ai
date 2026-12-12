//! Domain snapshot for an agent-owned project. Call inside the app's reviewed
//! transaction after loading the current record; persist only if the key still matches.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectState {
    Active,
    Paused,
    Completed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectKey {
    pub id: i64,
    pub owner_agent: i64,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectRecord {
    pub key: ProjectKey,
    pub title: String,
    pub objective: String,
    pub state: ProjectState,
    pub due: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectEdit<'a> {
    pub title: &'a str,
    pub objective: &'a str,
    pub state: ProjectState,
    pub due: Option<i64>,
}

fn validate_fields(title: &str, objective: &str) -> Result<(), &'static str> {
    if title.len() > 120 || title.trim().is_empty() || title.chars().any(char::is_control) {
        return Err("invalid project title");
    }
    if objective.len() > 2000
        || objective.trim().is_empty()
        || objective
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err("invalid project objective");
    }
    Ok(())
}

pub fn validate_project(project: &ProjectRecord) -> Result<(), &'static str> {
    if project.key.id <= 0 || project.key.owner_agent < 0 || project.key.revision <= 0 {
        return Err("invalid project key");
    }
    validate_fields(&project.title, &project.objective)
}

/// The caller supplies an already reviewed change. Completion is never inferred.
pub fn apply_project_edit(
    current: &ProjectRecord,
    expected: ProjectKey,
    edit: ProjectEdit<'_>,
) -> Result<ProjectRecord, &'static str> {
    validate_project(current)?;
    if current.key != expected {
        return Err("stale project, wrong owner, or wrong ID");
    }
    validate_fields(edit.title, edit.objective)?;
    let revision = current
        .key
        .revision
        .checked_add(1)
        .ok_or("project revision overflow")?;
    Ok(ProjectRecord {
        key: ProjectKey {
            revision,
            ..current.key
        },
        title: edit.title.trim().into(),
        objective: edit.objective.trim().into(),
        state: edit.state,
        due: edit.due,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> ProjectRecord {
        ProjectRecord {
            key: ProjectKey {
                id: 5,
                owner_agent: 0,
                revision: 1,
            },
            title: "Project".into(),
            objective: "Explicit goal".into(),
            state: ProjectState::Paused,
            due: Some(500),
        }
    }
    const EDIT: ProjectEdit<'_> = ProjectEdit {
        title: "  Updated ",
        objective: "Revised goal\nwith a second line.",
        state: ProjectState::Active,
        due: None,
    };

    #[test]
    fn edits_the_exact_project_without_inference() {
        let record = project();
        let next = apply_project_edit(&record, record.key, EDIT).unwrap();
        assert_eq!(
            next.key,
            ProjectKey {
                revision: 2,
                ..record.key
            }
        );
        assert_eq!(
            (&*next.title, next.due, next.state),
            ("Updated", None, ProjectState::Active)
        );
        assert_eq!(record.state, ProjectState::Paused);
        assert!(apply_project_edit(&next, record.key, EDIT).is_err());
        assert_eq!(
            apply_project_edit(
                &next,
                next.key,
                ProjectEdit {
                    state: ProjectState::Completed,
                    ..EDIT
                }
            )
            .unwrap()
            .state,
            ProjectState::Completed
        );
    }

    #[test]
    fn rejects_wrong_identity_malformed_inputs_and_overflow() {
        let mut record = project();
        for key in [
            ProjectKey {
                id: 6,
                ..record.key
            },
            ProjectKey {
                owner_agent: 1,
                ..record.key
            },
        ] {
            assert!(apply_project_edit(&record, key, EDIT).is_err());
        }
        assert!(
            apply_project_edit(
                &record,
                record.key,
                ProjectEdit {
                    title: "\tTitle",
                    ..EDIT
                }
            )
            .is_err()
        );
        assert!(
            apply_project_edit(
                &record,
                record.key,
                ProjectEdit {
                    objective: &"é".repeat(1001),
                    ..EDIT
                }
            )
            .is_err()
        );
        record.key.revision = i64::MAX;
        assert!(apply_project_edit(&record, record.key, EDIT).is_err());
        record.key.id = 0;
        assert!(validate_project(&record).is_err());
    }
}
