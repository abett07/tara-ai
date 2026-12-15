//! SR-207: inert user-supplied fitness goals, plans and observations.
//!
//! Integration contract: call `migrate` in the workspace migration transaction.
//! Before EVERY operation the caller must resolve the current private personal goal
//! and optional Space, check user ownership/access and supply its current revision
//! as Scope. Scope is a binding, not authorization. No bot grant is implied.
//! Native Goals controls should edit Plan, call save with the opened revision,
//! reopen with load, record using record, and inspect progress/export_csv. Spaces
//! must use the same record and scope rather than copying private goal contents.
//! Reviewed source selection must resolve exact owned document/block revision and
//! digest before constructing a Source; save requires a source validator in its
//! transaction. The read-only validator must reject foreign/stale/unreviewed sources
//! and compare the observation values to the exact selected excerpt. Historical
//! source metadata is attribution, never permission or proof of activity.
//! Export returns bytes only; use the existing reviewed local export boundary.
//! No shared State, project store, scheduler, provider or device calls occur here.

use crate::{artifact_table::ArtifactTable, fitness_summary::MAX_WORKOUTS};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_BYTES: usize = 128 * 1024;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub goal_id: i64,
    pub goal_revision: i64,
    pub space_id: Option<i64>,
}

/// Integer quantities; conversions are exact and checked, never rounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Seconds,
    Minutes,
    Meters,
    Kilometers,
    Repetitions,
    Sessions,
}
impl Unit {
    fn canonical(self) -> (Self, i64) {
        match self {
            Self::Minutes => (Self::Seconds, 60),
            Self::Kilometers => (Self::Meters, 1000),
            u => (u, 1),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Seconds => "seconds",
            Self::Minutes => "minutes",
            Self::Meters => "meters",
            Self::Kilometers => "kilometers",
            Self::Repetitions => "repetitions",
            Self::Sessions => "sessions",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Amount {
    pub value: i64,
    pub unit: Unit,
}
impl Amount {
    fn normalize(&self, unit: Unit) -> Result<i64> {
        let (base, factor) = self.unit.canonical();
        if self.value < 0 || base != unit.canonical().0 {
            return Err("negative amount or incompatible units".into());
        }
        self.value
            .checked_mul(factor)
            .ok_or("amount overflow".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub document_id: i64,
    pub revision: i64,
    pub block_id: i64,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: String,
    pub date: String,
    pub activity: String,
    pub planned: Option<Amount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub scope: Scope,
    pub id: String,
    pub session_id: String,
    /// Actual date is independently supplied; never copied from the planned date.
    pub date: String,
    /// None means an explicitly recorded unknown, distinct from zero or no record.
    pub actual: Option<Amount>,
    pub source: Option<Source>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub scope: Scope,
    pub metric: String,
    /// Explicit cumulative target over the inclusive window, not a health outcome.
    pub target: Amount,
    pub start: String,
    pub end: String,
    pub sessions: Vec<Session>,
    pub observations: Vec<Observation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub unit: Unit,
    pub target: i64,
    pub known_planned: i64,
    pub missing_planned: usize,
    pub known_actual: i64,
    pub unrecorded_sessions: usize,
    pub unknown_observations: usize,
    /// Unknown until every planned session has an explicit known observation.
    pub complete_actual: Option<i64>,
    /// Signed numerical comparison only; never marks the personal goal complete.
    pub actual_minus_target: Option<i64>,
}

fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= max && !s.chars().any(char::is_control)
}
fn date(s: &str) -> bool {
    s.parse::<jiff::civil::Date>()
        .is_ok_and(|d| (1970..=2100).contains(&d.year()) && d.to_string() == s)
}
fn scope_valid(s: &Scope) -> bool {
    s.goal_id > 0 && s.goal_revision > 0 && s.space_id.is_none_or(|id| id > 0)
}

impl Plan {
    pub fn validate(&self) -> Result<()> {
        if !scope_valid(&self.scope)
            || !label(&self.metric, 120)
            || !date(&self.start)
            || !date(&self.end)
            || self.start > self.end
            || self.target.value <= 0
            || self.sessions.is_empty()
            || self.sessions.len() > MAX_WORKOUTS
            || self.observations.len() > self.sessions.len()
        {
            return Err("invalid goal, metric, target, window or session count".into());
        }
        self.target.normalize(self.target.unit)?;
        let mut sessions = BTreeSet::new();
        for s in &self.sessions {
            if !label(&s.id, 80)
                || !label(&s.activity, 120)
                || !date(&s.date)
                || s.date < self.start
                || s.date > self.end
                || !sessions.insert(s.id.as_str())
            {
                return Err("invalid or duplicate planned session".into());
            }
            if let Some(a) = &s.planned {
                a.normalize(self.target.unit)?;
            }
        }
        let mut ids = BTreeSet::new();
        let mut recorded = BTreeSet::new();
        let mut sources = BTreeSet::new();
        for o in &self.observations {
            if o.scope != self.scope
                || !label(&o.id, 80)
                || !sessions.contains(o.session_id.as_str())
                || !ids.insert(o.id.as_str())
                || !recorded.insert(o.session_id.as_str())
                || !date(&o.date)
                || o.date < self.start
                || o.date > self.end
            {
                return Err("foreign, duplicate or invalid dated observation".into());
            }
            if let Some(a) = &o.actual {
                a.normalize(self.target.unit)?;
            }
            if let Some(s) = &o.source {
                if s.document_id <= 0
                    || s.revision <= 0
                    || s.block_id <= 0
                    || s.digest.len() != 64
                    || !s.digest.bytes().all(|b| b.is_ascii_hexdigit())
                    || !sources.insert((s.document_id, s.revision, s.block_id))
                {
                    return Err("invalid or duplicate source block".into());
                }
            }
        }
        Ok(())
    }

    pub fn progress(&self) -> Result<Progress> {
        self.validate()?;
        let mut p = Progress {
            unit: self.target.unit.canonical().0,
            target: self.target.normalize(self.target.unit)?,
            known_planned: 0,
            missing_planned: 0,
            known_actual: 0,
            unrecorded_sessions: self.sessions.len() - self.observations.len(),
            unknown_observations: 0,
            complete_actual: None,
            actual_minus_target: None,
        };
        for s in &self.sessions {
            if let Some(a) = &s.planned {
                p.known_planned = p
                    .known_planned
                    .checked_add(a.normalize(p.unit)?)
                    .ok_or("planned total overflow")?;
            } else {
                p.missing_planned += 1;
            }
        }
        for o in &self.observations {
            if let Some(a) = &o.actual {
                p.known_actual = p
                    .known_actual
                    .checked_add(a.normalize(p.unit)?)
                    .ok_or("actual total overflow")?;
            } else {
                p.unknown_observations += 1;
            }
        }
        if p.unrecorded_sessions == 0 && p.unknown_observations == 0 {
            p.complete_actual = Some(p.known_actual);
            p.actual_minus_target = Some(
                p.known_actual
                    .checked_sub(p.target)
                    .ok_or("comparison overflow")?,
            );
        }
        Ok(p)
    }

    /// Add only; corrections use an explicit plan edit/save, never silent overwrite.
    pub fn record(&mut self, observation: Observation) -> Result<()> {
        let mut next = self.clone();
        next.observations.push(observation);
        next.progress()?;
        *self = next;
        Ok(())
    }

    /// Native Spaces projection; saving this table never replaces the typed plan.
    pub fn session_table(&self) -> Result<ArtifactTable> {
        let p = self.progress()?;
        let mut rows = Vec::new();
        for s in &self.sessions {
            let o = self.observations.iter().find(|o| o.session_id == s.id);
            rows.push(vec![
                s.id.clone(),
                s.activity.clone(),
                s.date.clone(),
                s.planned
                    .as_ref()
                    .map(|a| a.normalize(p.unit))
                    .transpose()?
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "unknown".into()),
                o.map(|o| o.id.clone()).unwrap_or_default(),
                o.map(|o| o.date.clone()).unwrap_or_default(),
                match o {
                    None => "unrecorded".into(),
                    Some(o) => o
                        .actual
                        .as_ref()
                        .map(|a| a.normalize(p.unit))
                        .transpose()?
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "unknown".into()),
                },
                p.unit.name().into(),
                o.and_then(|o| o.source.as_ref())
                    .map(|s| {
                        format!(
                            "document {} revision {} block {} sha256 {}",
                            s.document_id, s.revision, s.block_id, s.digest
                        )
                    })
                    .unwrap_or_default(),
            ]);
        }
        ArtifactTable::new(
            [
                "Session ID",
                "Activity",
                "Planned date",
                "Planned amount",
                "Observation ID",
                "Actual date",
                "Actual amount",
                "Unit",
                "Reviewed source",
            ]
            .map(String::from)
            .to_vec(),
            rows,
        )
    }

    /// Rectangular CSV retaining the explicit metric, target, window and identities.
    /// Exact original units and provenance are also retained by export_json.
    pub fn export_csv(&self) -> Result<String> {
        let p = self.progress()?;
        let mut table = self.session_table()?;
        let mut columns = [
            "Goal ID",
            "Goal revision",
            "Space ID",
            "Metric",
            "Start",
            "End",
            "Target",
        ]
        .map(String::from)
        .to_vec();
        columns.extend(table.columns);
        for row in &mut table.rows {
            let mut metadata = vec![
                self.scope.goal_id.to_string(),
                self.scope.goal_revision.to_string(),
                self.scope
                    .space_id
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                self.metric.clone(),
                self.start.clone(),
                self.end.clone(),
                p.target.to_string(),
            ];
            metadata.append(row);
            *row = metadata;
        }
        table.columns = columns;
        table.to_csv()
    }

    pub fn export_json(&self) -> Result<String> {
        self.progress()?;
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if raw.len() > MAX_BYTES {
            return Err("plan too large".into());
        }
        Ok(raw)
    }
}

pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_fitness_goal_plans(goal_id INTEGER PRIMARY KEY CHECK(goal_id>0), revision INTEGER NOT NULL CHECK(revision>0), body TEXT NOT NULL CHECK(length(body)<=131072));")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub revision: i64,
    pub plan: Plan,
}

pub fn load(c: &Connection, current: &Scope) -> Result<Option<Saved>> {
    if !scope_valid(current) {
        return Err("invalid scope".into());
    }
    let row: Option<(i64, String)> = c
        .query_row(
            "SELECT revision,body FROM local_fitness_goal_plans WHERE goal_id=?",
            [current.goal_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    row.map(|(revision, raw)| {
        if revision <= 0 || raw.len() > MAX_BYTES {
            return Err("invalid saved plan".into());
        }
        let plan: Plan = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        if &plan.scope != current {
            return Err("stale or foreign goal/Space scope".into());
        }
        plan.progress()?;
        Ok(Saved { revision, plan })
    })
    .transpose()
}

/// expected=None creates only; Some(revision) updates only that exact saved version.
/// Caller owns commit/rollback and revalidates live goal/Space/source access in tx.
pub fn save(
    tx: &Transaction<'_>,
    current: &Scope,
    expected: Option<i64>,
    plan: &Plan,
    mut verify_source: impl FnMut(&Transaction<'_>, &Scope, &Observation) -> Result<()>,
) -> Result<i64> {
    if &plan.scope != current {
        return Err("stale or foreign goal/Space scope".into());
    }
    let raw = plan.export_json()?;
    for observation in plan.observations.iter().filter(|o| o.source.is_some()) {
        verify_source(tx, current, observation)?;
    }
    let revision = match expected {
        None => {
            tx.execute(
                "INSERT INTO local_fitness_goal_plans VALUES(?,1,?)",
                params![current.goal_id, raw],
            )
            .map_err(|e| e.to_string())?;
            1
        }
        Some(old) => {
            // Also checks stored scope: an unrelated replacement cannot reuse a revision.
            let stored = load(tx, current)?.ok_or("missing plan")?;
            if old <= 0 || stored.revision != old {
                return Err("stale plan revision".into());
            }
            let next = old.checked_add(1).ok_or("revision overflow")?;
            if tx.execute("UPDATE local_fitness_goal_plans SET revision=?,body=? WHERE goal_id=? AND revision=?", params![next, raw, current.goal_id, old]).map_err(|e| e.to_string())? != 1 {
                return Err("stale plan revision".into());
            }
            next
        }
    };
    Ok(revision)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic fixtures without reviewed sources. Production supplies its exact
    // owned-source resolver to the mandatory callback on super::save.
    fn save(
        tx: &Transaction<'_>,
        scope: &Scope,
        expected: Option<i64>,
        plan: &Plan,
    ) -> Result<i64> {
        super::save(tx, scope, expected, plan, |_, _, _| {
            Err("no reviewed source selected".into())
        })
    }

    fn amount(value: i64, unit: Unit) -> Amount {
        Amount { value, unit }
    }
    fn plan() -> Plan {
        Plan {
            scope: Scope {
                goal_id: 7,
                goal_revision: 2,
                space_id: Some(3),
            },
            metric: "Walking duration supplied by user".into(),
            target: amount(2, Unit::Minutes),
            start: "2026-12-01".into(),
            end: "2026-12-31".into(),
            sessions: vec![
                Session {
                    id: "walk-a".into(),
                    date: "2026-12-02".into(),
                    activity: "Walk".into(),
                    planned: Some(amount(1, Unit::Minutes)),
                },
                Session {
                    id: "walk-b".into(),
                    date: "2026-12-03".into(),
                    activity: "Walk".into(),
                    planned: None,
                },
            ],
            observations: vec![],
        }
    }
    fn observation(id: &str, session: &str, actual: Option<Amount>) -> Observation {
        Observation {
            scope: plan().scope,
            id: id.into(),
            session_id: session.into(),
            date: "2026-12-04".into(),
            actual,
            source: None,
        }
    }

    #[test]
    fn unknown_zero_planned_and_recorded_are_distinct() {
        let mut p = plan();
        let before = p.progress().unwrap();
        assert_eq!((before.known_planned, before.missing_planned), (60, 1));
        assert_eq!(
            (
                before.known_actual,
                before.unrecorded_sessions,
                before.complete_actual
            ),
            (0, 2, None)
        );
        p.record(observation("o-a", "walk-a", Some(amount(0, Unit::Seconds))))
            .unwrap();
        p.record(observation("o-b", "walk-b", None)).unwrap();
        let unknown = p.progress().unwrap();
        assert_eq!(
            (
                unknown.unrecorded_sessions,
                unknown.unknown_observations,
                unknown.complete_actual
            ),
            (0, 1, None)
        );
        assert_eq!(unknown.actual_minus_target, None);
        // Explicit correction, not inferred from the planned amount.
        p.observations[1].actual = Some(amount(3, Unit::Minutes));
        let known = p.progress().unwrap();
        assert_eq!(
            (
                known.unit,
                known.target,
                known.complete_actual,
                known.actual_minus_target
            ),
            (Unit::Seconds, 120, Some(180), Some(60))
        );
        assert_eq!(p.sessions[1].planned, None);
        let csv = p.export_csv().unwrap();
        assert!(csv.contains("walk-a,Walk,2026-12-02,60,o-a,2026-12-04,0,seconds"));
        assert!(csv.contains("walk-b,Walk,2026-12-03,unknown,o-b,2026-12-04,180,seconds"));
        assert_eq!(
            serde_json::from_str::<Plan>(&p.export_json().unwrap()).unwrap(),
            p
        );
    }

    #[test]
    fn record_is_atomic_and_rejects_foreign_duplicate_and_invalid_dates() {
        let mut p = plan();
        for o in [
            observation("o", "foreign", Some(amount(1, Unit::Seconds))),
            Observation {
                scope: Scope {
                    goal_id: 99,
                    ..plan().scope
                },
                ..observation("o", "walk-a", None)
            },
            Observation {
                date: "2026-02-30".into(),
                ..observation("o", "walk-a", None)
            },
            Observation {
                date: "2027-01-01".into(),
                ..observation("o", "walk-a", None)
            },
            Observation {
                date: "2026-12-4".into(),
                ..observation("o", "walk-a", None)
            },
            observation("o", "walk-a", Some(amount(1, Unit::Meters))),
            observation("o", "walk-a", Some(amount(-1, Unit::Seconds))),
        ] {
            let before = p.clone();
            assert!(p.record(o).is_err());
            assert_eq!(p, before);
        }
        p.record(observation("o", "walk-a", None)).unwrap();
        let before = p.clone();
        assert!(p.record(observation("other", "walk-a", None)).is_err());
        assert!(p.record(observation("o", "walk-b", None)).is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn rejects_missing_target_bad_window_sessions_and_overflow() {
        let base = plan();
        let mut missing = serde_json::to_value(&base).unwrap();
        missing.as_object_mut().unwrap().remove("target");
        assert!(serde_json::from_value::<Plan>(missing).is_err());
        let mut unknown_unit = serde_json::to_value(&base).unwrap();
        unknown_unit["target"]["unit"] = serde_json::json!("calories");
        assert!(serde_json::from_value::<Plan>(unknown_unit).is_err());
        let mut cases = vec![];
        let mut p = base.clone();
        p.target.value = 0;
        cases.push(p);
        let mut p = base.clone();
        p.metric.clear();
        cases.push(p);
        let mut p = base.clone();
        p.start = "2026-12-32".into();
        cases.push(p);
        let mut p = base.clone();
        p.start = "2027-01-01".into();
        cases.push(p);
        let mut p = base.clone();
        p.sessions.clear();
        cases.push(p);
        let mut p = base.clone();
        p.sessions[1].id = "walk-a".into();
        cases.push(p);
        let mut p = base.clone();
        p.sessions[1].date = "2026-11-30".into();
        cases.push(p);
        let mut p = base.clone();
        p.sessions = vec![p.sessions[0].clone(); MAX_WORKOUTS + 1];
        cases.push(p);
        let mut p = base.clone();
        p.target.value = i64::MAX;
        cases.push(p);
        let mut p = base.clone();
        p.sessions[0].planned = Some(amount(i64::MAX, Unit::Seconds));
        p.sessions[1].planned = Some(amount(1, Unit::Seconds));
        cases.push(p);
        let mut p = base;
        p.observations = vec![
            observation("a", "walk-a", Some(amount(i64::MAX, Unit::Seconds))),
            observation("b", "walk-b", Some(amount(1, Unit::Seconds))),
        ];
        cases.push(p);
        for p in cases {
            assert!(p.progress().is_err());
            assert!(p.export_json().is_err());
            assert!(p.export_csv().is_err());
        }
        let mut p = plan();
        p.target = amount(1, Unit::Kilometers);
        p.sessions[0].planned = Some(amount(500, Unit::Meters));
        p.record(observation(
            "o",
            "walk-a",
            Some(amount(1, Unit::Kilometers)),
        ))
        .unwrap();
        assert_eq!(
            (
                p.progress().unwrap().known_actual,
                p.progress().unwrap().known_planned
            ),
            (1000, 500)
        );
    }

    #[test]
    fn source_block_identity_is_not_reusable_and_is_retained() {
        let mut p = plan();
        let source = Source {
            document_id: 1,
            revision: 3,
            block_id: 2,
            digest: "a".repeat(64),
        };
        p.record(Observation {
            source: Some(source.clone()),
            ..observation("a", "walk-a", None)
        })
        .unwrap();
        let before = p.clone();
        assert!(
            p.record(Observation {
                source: Some(source),
                ..observation("b", "walk-b", None)
            })
            .is_err()
        );
        assert_eq!(p, before);
        assert!(
            p.export_csv()
                .unwrap()
                .contains("document 1 revision 3 block 2 sha256")
        );
        p.observations[0].source.as_mut().unwrap().digest = "bad".into();
        assert!(p.validate().is_err());
    }

    #[test]
    fn stale_or_foreign_reviewed_sources_block_save_without_mutation() {
        let mut c = Connection::open_in_memory().unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let mut p = plan();
        save(&tx, &p.scope, None, &p).unwrap();
        let source = Source {
            document_id: 5,
            revision: 2,
            block_id: 1,
            digest: "a".repeat(64),
        };
        p.record(Observation {
            source: Some(source.clone()),
            ..observation("o", "walk-a", Some(amount(0, Unit::Seconds)))
        })
        .unwrap();
        for reason in [
            "stale source revision",
            "foreign source owner",
            "missing reviewed excerpt",
        ] {
            let mut calls = 0;
            assert!(
                super::save(&tx, &p.scope, Some(1), &p, |_, scope, received| {
                    calls += 1;
                    assert_eq!(scope, &p.scope);
                    assert_eq!(received.source.as_ref(), Some(&source));
                    Err(reason.into())
                })
                .is_err()
            );
            assert_eq!(calls, 1);
            let saved = load(&tx, &p.scope).unwrap().unwrap();
            assert_eq!(saved.revision, 1);
            assert!(saved.plan.observations.is_empty());
        }
        assert_eq!(
            super::save(&tx, &p.scope, Some(1), &p, |_, _, received| {
                if received.source.as_ref() == Some(&source) {
                    Ok(())
                } else {
                    Err("source mismatch".into())
                }
            })
            .unwrap(),
            2
        );
        assert_eq!(load(&tx, &p.scope).unwrap().unwrap().plan, p);
    }

    #[test]
    fn create_edit_save_reopen_record_inspect_export_and_stale_fences() {
        // Disposable on-disk SQLite; separate connection proves serialization/reopen.
        let path = std::env::temp_dir().join(format!(
            "tara-sr207-{}-{}.sqlite",
            std::process::id(),
            crate::library::digest(format!("{:?}", std::time::SystemTime::now()).as_bytes())
        ));
        let mut c = Connection::open(&path).unwrap();
        let mut p = plan();
        let scope = p.scope.clone();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        assert_eq!(save(&tx, &scope, None, &p).unwrap(), 1);
        tx.commit().unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        assert_eq!(
            load(&c, &scope).unwrap().unwrap(),
            Saved {
                revision: 1,
                plan: p.clone()
            }
        );
        p.target.value = 4;
        let tx = c.transaction().unwrap();
        assert!(save(&tx, &scope, None, &p).is_err());
        assert_eq!(save(&tx, &scope, Some(1), &p).unwrap(), 2);
        assert!(save(&tx, &scope, Some(1), &p).is_err());
        tx.commit().unwrap();
        p.record(observation("a", "walk-a", Some(amount(0, Unit::Seconds))))
            .unwrap();
        let tx = c.transaction().unwrap();
        assert_eq!(save(&tx, &scope, Some(2), &p).unwrap(), 3);
        tx.commit().unwrap();
        drop(c);
        let c = Connection::open(&path).unwrap();
        let saved = load(&c, &scope).unwrap().unwrap();
        assert_eq!(saved.plan, p);
        assert_eq!(saved.plan.progress().unwrap().complete_actual, None);
        assert!(saved.plan.export_csv().unwrap().contains("unrecorded"));
        assert!(
            load(
                &c,
                &Scope {
                    goal_revision: 3,
                    ..scope.clone()
                }
            )
            .is_err()
        );
        assert!(
            load(
                &c,
                &Scope {
                    space_id: Some(9),
                    ..scope.clone()
                }
            )
            .is_err()
        );
        assert!(
            load(
                &c,
                &Scope {
                    goal_id: 8,
                    ..scope.clone()
                }
            )
            .unwrap()
            .is_none()
        );
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        assert!(
            save(
                &tx,
                &Scope {
                    goal_id: 8,
                    ..scope.clone()
                },
                Some(3),
                &p
            )
            .is_err()
        );
        tx.execute("UPDATE local_fitness_goal_plans SET revision=?", [i64::MAX])
            .unwrap();
        assert!(save(&tx, &scope, Some(i64::MAX), &p).is_err());
        tx.rollback().unwrap();
        assert_eq!(load(&c, &scope).unwrap().unwrap().revision, 3);
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
}
