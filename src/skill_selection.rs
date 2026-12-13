//! Explicit, auditable preferred skill revision selection. Never executes a skill.
// Nested here so this owned slice is compiled without editing the shared module registry.
#[path = "installed_skill_invocation.rs"]
pub mod installed_skill_invocation;

/// An exact reviewed inventory choice, not procedure promotion or tool authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InstalledSelection {
    identity: crate::skill_metadata::InstalledIdentity,
    runner: LocalSkillRunner,
    authority_revision: u64,
    pause_revision: u64,
}
impl InstalledSelection {
    pub fn identity(&self) -> &crate::skill_metadata::InstalledIdentity {
        &self.identity
    }
    pub fn runner(&self) -> &LocalSkillRunner {
        &self.runner
    }
}

/// The host registers compiled, bounded, local-only implementations. These fields
/// are provenance supplied by that trusted registry, not instructions to load code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalSkillRunner {
    pub id: String,
    pub version: String,
    pub implementation_sha256: String,
}

/// Trusted host registration of one exact installed snapshot to one implementation.
/// Supporting a runner alone must never authorize every discovered skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledSupport {
    pub skill: crate::skill_metadata::InstalledIdentity,
    pub runner: LocalSkillRunner,
}

/// `None` is the default when paused, revoked, unsupported or not selected. The
/// host must increment authority_revision on every revoke/regrant and selection
/// change, including A -> B -> A, and re-read it at every invocation boundary.
/// An empty supported registry deliberately makes every installed skill inert.
pub fn select_installed(
    inventory: &[crate::skill_metadata::InstalledSkill],
    exact: &crate::skill_metadata::InstalledIdentity,
    owner: i64,
    runner: &LocalSkillRunner,
    supported: &[InstalledSupport],
    authority_revision: u64,
    pause_revision: u64,
) -> Result<InstalledSelection, &'static str> {
    let text = |s: &str| {
        !s.is_empty() && s.len() <= 128 && s.trim() == s && !s.chars().any(char::is_control)
    };
    if owner < 0
        || exact.owner != owner
        || authority_revision == 0
        || inventory.len() > crate::skill_metadata::MAX_INSTALLED_SKILLS
        || supported.len() > 32
        || supported
            .iter()
            .filter(|binding| &binding.skill == exact && &binding.runner == runner)
            .count()
            != 1
        || inventory
            .iter()
            .filter(|s| s.identity().id == exact.id)
            .count()
            != 1
        || !text(&runner.id)
        || !text(&runner.version)
        || runner.implementation_sha256.len() != 64
        || !runner
            .implementation_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || inventory.iter().filter(|s| s.identity() == exact).count() != 1
    {
        return Err("installed selection is unavailable or unsupported");
    }
    Ok(InstalledSelection {
        identity: exact.clone(),
        runner: runner.clone(),
        authority_revision,
        pause_revision,
    })
}

use crate::{
    skill_promotion_check::{self, EvaluationEvidence, EvidenceThresholds},
    team_registry::{self, Procedure},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS skill_selection_events(
        id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id INTEGER NOT NULL, name TEXT NOT NULL,
        procedure_id INTEGER NOT NULL REFERENCES reusable_procedures(id),
        evaluation_id INTEGER REFERENCES skill_evaluations(id),
        action TEXT NOT NULL CHECK(action IN ('promote','restore','deactivate')),
        policy TEXT NOT NULL, previous_event INTEGER REFERENCES skill_selection_events(id)
    );",
    )
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub minimum_complete_pairs: usize,
    pub minimum_mean_improvement: f64,
    pub maximum_losses: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub event: i64,
    pub procedure: i64,
    pub active: bool,
    pub evaluation: Option<i64>,
}
pub fn current(
    c: &Connection,
    bot: i64,
) -> rusqlite::Result<std::collections::HashMap<String, Selection>> {
    let mut q=c.prepare("SELECT e.name,e.id,e.procedure_id,e.action,e.evaluation_id FROM skill_selection_events e WHERE e.bot_id=? AND e.id=(SELECT max(x.id) FROM skill_selection_events x WHERE x.bot_id=e.bot_id AND x.name=e.name)")?;
    q.query_map([bot], |r| {
        Ok((
            r.get(0)?,
            Selection {
                event: r.get(1)?,
                procedure: r.get(2)?,
                active: r.get::<_, String>(3)? != "deactivate",
                evaluation: r.get(4)?,
            },
        ))
    })?
    .collect()
}
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    pub id: i64,
    pub raw: String,
}
pub fn evidence(
    c: &Connection,
    bot: i64,
) -> rusqlite::Result<std::collections::HashMap<i64, Evidence>> {
    let mut q=c.prepare("SELECT p.id,e.id,e.cases FROM reusable_procedures p JOIN skill_evaluations e ON e.procedure_id=p.id WHERE p.bot_id=? AND p.kind='skill' AND e.id=(SELECT max(id) FROM skill_evaluations WHERE procedure_id=p.id)")?;
    q.query_map([bot], |r| {
        Ok((
            r.get(0)?,
            Evidence {
                id: r.get(1)?,
                raw: r.get(2)?,
            },
        ))
    })?
    .collect()
}
pub fn eligibility(
    e: &Evidence,
    policy: &Policy,
) -> Result<skill_promotion_check::EvidenceEligibility, String> {
    let v = team_registry::evaluate(&e.raw)?;
    skill_promotion_check::check_evidence(
        EvaluationEvidence {
            total_cases: v.wins + v.ties + v.losses + v.missing_pairs,
            wins: v.wins,
            ties: v.ties,
            losses: v.losses,
            missing_pairs: v.missing_pairs,
            mean_improvement: v.mean_paired_difference,
        },
        EvidenceThresholds {
            minimum_complete_pairs: policy.minimum_complete_pairs,
            minimum_mean_improvement: policy.minimum_mean_improvement,
            maximum_losses: policy.maximum_losses,
        },
    )
    .map_err(str::to_owned)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Promote,
    Restore,
    Deactivate,
}
pub fn change(
    tx: &Transaction<'_>,
    bot: i64,
    p: &Procedure,
    expected: Option<&Selection>,
    action: Action,
    review: Option<(&Evidence, &Policy)>,
) -> rusqlite::Result<()> {
    change_inner(tx, bot, p, expected, action, review, false)
}
pub(crate) fn change_controlled(
    tx: &Transaction<'_>,
    bot: i64,
    p: &Procedure,
    expected: Option<&Selection>,
    action: Action,
    review: Option<(&Evidence, &Policy)>,
) -> rusqlite::Result<()> {
    change_inner(tx, bot, p, expected, action, review, true)
}
fn change_inner(
    tx: &Transaction<'_>,
    bot: i64,
    p: &Procedure,
    expected: Option<&Selection>,
    action: Action,
    review: Option<(&Evidence, &Policy)>,
    controlled: bool,
) -> rusqlite::Result<()> {
    if p.bot != bot || p.kind != "skill" || !team_registry::list(tx, bot)?.contains(p) {
        return Err(invalid());
    }
    if let Some(source) = crate::memory_skill::source(tx, p)? {
        if action != Action::Deactivate && !source.current {
            return Err(invalid());
        }
        if action == Action::Promote && !controlled {
            return Err(invalid());
        }
    }
    let active = current(tx, bot)?;
    let before = active.get(&p.name);
    if before != expected {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM skill_selection_events WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if count >= 1000 {
        return Err(invalid());
    }
    let (kind, eval, policy) = match action {
        Action::Promote => {
            let (e, policy) = review.ok_or_else(invalid)?;
            if before.is_some_and(|s| s.active && s.procedure == p.id)
                || evidence(tx, bot)?.get(&p.id) != Some(e)
                || !eligibility(e, policy).is_ok_and(|v| v.is_eligible())
            {
                return Err(invalid());
            }
            (
                "promote",
                Some(e.id),
                serde_json::to_string(policy).map_err(|_| invalid())?,
            )
        }
        Action::Restore => {
            if review.is_some() || before.is_some_and(|s| s.active && s.procedure == p.id) {
                return Err(invalid());
            }
            let (e,policy):(i64,String)=tx.query_row("SELECT evaluation_id,policy FROM skill_selection_events WHERE bot_id=? AND name=? AND procedure_id=? AND action='promote' ORDER BY id DESC LIMIT 1",params![bot,p.name,p.id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(invalid)?;
            ("restore", Some(e), policy)
        }
        Action::Deactivate => {
            if review.is_some() || !before.is_some_and(|s| s.active && s.procedure == p.id) {
                return Err(invalid());
            }
            ("deactivate", None, String::new())
        }
    };
    tx.execute("INSERT INTO skill_selection_events(bot_id,name,procedure_id,evaluation_id,action,policy,previous_event) VALUES(?,?,?,?,?,?,?)",params![bot,p.name,p.id,eval,kind,policy,before.map(|s|s.event)])?;
    Ok(())
}
pub fn promoted(c: &Connection, bot: i64) -> rusqlite::Result<Vec<i64>> {
    let mut q=c.prepare("SELECT DISTINCT procedure_id FROM skill_selection_events WHERE bot_id=? AND action='promote' ORDER BY procedure_id")?;
    q.query_map([bot], |r| r.get(0))?.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_evidence_and_revision_history_survive_restart() {
        use crate::{
            app::State,
            runs::{self, Decision, Execution, Operation},
            storage::Store,
        };
        let path = std::env::temp_dir().join(format!(
            "tara-skill-selection-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let r = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, Operation::Reason, "Synthetic experience", None)
            })
            .unwrap();
        store.decide_run(0, &r, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!("expected claim")
        };
        store
            .finish_run(run.id, &claim, &Ok("Synthetic result".into()), false)
            .unwrap();
        let completed = store.runs().unwrap().remove(0);
        store
            .save_skill(0, &completed, "Review", "Read the evidence.")
            .unwrap();
        let p1 = store.procedures(0).unwrap().remove(0);
        store
            .save_skill(0, &completed, "Review", "Read and compare the evidence.")
            .unwrap();
        let p2 = store.procedures(0).unwrap().remove(0);
        assert_eq!(p2.revision, 2);
        let scores = r#"[{"case_id":1,"baseline":60,"skill":80},{"case_id":2,"baseline":70,"skill":85},{"case_id":3,"baseline":90,"skill":90}]"#;
        let policy = Policy {
            minimum_complete_pairs: 3,
            minimum_mean_improvement: 5.0,
            maximum_losses: 0,
        };
        for p in [&p1, &p2] {
            store.save_skill_evaluation(0, p, scores).unwrap();
        }
        let e1 = store.skill_evidence(0).unwrap()[&p1.id].clone();
        let e2 = store.skill_evidence(0).unwrap()[&p2.id].clone();
        assert!(
            store
                .change_skill_selection(1, &p1, None, Action::Promote, Some((&e1, &policy)))
                .is_err()
        );
        assert!(
            store
                .change_skill_selection(0, &p1, None, Action::Restore, None)
                .is_err()
        );
        let strict = Policy {
            minimum_complete_pairs: 4,
            ..policy.clone()
        };
        assert!(
            store
                .change_skill_selection(0, &p1, None, Action::Promote, Some((&e1, &strict)))
                .is_err()
        );
        store
            .change_skill_selection(0, &p1, None, Action::Promote, Some((&e1, &policy)))
            .unwrap();
        let first = store.skill_selections(0).unwrap()[&p1.name].clone();
        assert!(
            store
                .change_skill_selection(0, &p2, None, Action::Promote, Some((&e2, &policy)))
                .is_err()
        );
        store.save_skill_evaluation(0, &p2, scores).unwrap();
        assert!(
            store
                .change_skill_selection(0, &p2, Some(&first), Action::Promote, Some((&e2, &policy)))
                .is_err()
        );
        let e2 = store.skill_evidence(0).unwrap()[&p2.id].clone();
        store
            .change_skill_selection(0, &p2, Some(&first), Action::Promote, Some((&e2, &policy)))
            .unwrap();
        let second = store.skill_selections(0).unwrap()[&p2.name].clone();
        assert_eq!(second.procedure, p2.id);
        store
            .change_skill_selection(0, &p1, Some(&second), Action::Restore, None)
            .unwrap();
        let restored = store.skill_selections(0).unwrap()[&p1.name].clone();
        assert_eq!(restored.procedure, p1.id);
        store
            .change_skill_selection(0, &p1, Some(&restored), Action::Deactivate, None)
            .unwrap();
        assert!(!store.skill_selections(0).unwrap()[&p1.name].active);
        assert!(store.skill_selections(1).unwrap().is_empty());
        assert_eq!(store.runs().unwrap().len(), 1);
        drop(store);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = s.store.unwrap();
        assert!(!store.skill_selections(0).unwrap()[&p1.name].active);
        assert_eq!(store.promoted_skills(0).unwrap(), [p1.id, p2.id]);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
