//! Portfolio totals for authorized project snapshots. Unknown is not zero.

use crate::project_record::{ProjectKey, ProjectState};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub total_milestones: Option<usize>,
    pub completed_milestones: Option<usize>,
    pub overdue_milestones: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Project {
    pub key: ProjectKey,
    pub state: ProjectState,
    pub counts: Counts,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Portfolio {
    pub active: usize,
    pub paused: usize,
    pub completed: usize,
    pub counts: Counts,
}

pub fn summarize_portfolio(owner: i64, projects: &[Project]) -> Result<Portfolio, &'static str> {
    if owner < 0 || projects.len() > 100 {
        return Err("invalid owner or too many projects");
    }
    let mut ids = BTreeSet::new();
    let mut out = Portfolio {
        active: 0,
        paused: 0,
        completed: 0,
        counts: Counts {
            total_milestones: Some(0),
            completed_milestones: Some(0),
            overdue_milestones: Some(0),
        },
    };
    fn add(old: Option<usize>, next: Option<usize>) -> Option<usize> {
        old.zip(next).map(|(a, b)| a + b)
    }
    for p in projects {
        let k = p.key;
        if k.owner_agent != owner || k.id <= 0 || k.revision <= 0 || !ids.insert(k.id) {
            return Err("invalid, duplicate, or cross-owner project");
        }
        let Counts {
            total_milestones: total,
            completed_milestones: done,
            overdue_milestones: late,
        } = p.counts;
        if [total, done, late].into_iter().flatten().any(|n| n > 50)
            || (done.unwrap_or_default() + late.unwrap_or_default() > total.unwrap_or(50))
        {
            return Err("impossible milestone counts");
        }
        match p.state {
            ProjectState::Active => out.active += 1,
            ProjectState::Paused => out.paused += 1,
            ProjectState::Completed => out.completed += 1,
        }
        // Each metric is at most 50 per project and there are at most 100 projects.
        out.counts.total_milestones = add(out.counts.total_milestones, total);
        out.counts.completed_milestones = add(out.counts.completed_milestones, done);
        out.counts.overdue_milestones = add(out.counts.overdue_milestones, late);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: Project = Project {
        key: ProjectKey {
            id: 1,
            owner_agent: 0,
            revision: 1,
        },
        state: ProjectState::Active,
        counts: Counts {
            total_milestones: Some(1),
            completed_milestones: Some(1),
            overdue_milestones: None,
        },
    };
    #[test]
    fn missing_overdue_is_not_zero_and_complete_milestones_do_not_complete_project() {
        let summary = summarize_portfolio(0, &[P]).unwrap();
        assert_eq!((summary.active, summary.completed), (1, 0));
        assert_eq!(summary.counts, P.counts);
        assert_eq!(
            summarize_portfolio(0, &[])
                .unwrap()
                .counts
                .overdue_milestones,
            Some(0)
        );
    }
    #[test]
    fn rejects_cross_owner_duplicates_and_overlapping_totals() {
        assert!(summarize_portfolio(1, &[P]).is_err());
        assert!(summarize_portfolio(0, &[P, P]).is_err());
        assert!(
            summarize_portfolio(
                0,
                &[Project {
                    counts: Counts {
                        overdue_milestones: Some(1),
                        ..P.counts
                    },
                    ..P
                }]
            )
            .is_err()
        );
    }
}
