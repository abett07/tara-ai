//! Durable paired runs through the existing review queue. Never grants approvals.
use crate::{runs, skill_benchmark as b, team_registry::Procedure};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn sha(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
#[derive(Serialize, Deserialize)]
struct Spec {
    cases: Vec<b::Case>,
    skill: b::Skill,
    config: String,
    rubric: String,
    #[serde(default)]
    rubric_text: Option<String>,
}
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS controlled_benchmarks(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,manifest TEXT NOT NULL UNIQUE,spec TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS controlled_benchmark_pairs(benchmark_id INTEGER NOT NULL REFERENCES controlled_benchmarks(id),case_id TEXT NOT NULL,baseline INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),assisted INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),PRIMARY KEY(benchmark_id,case_id));
 CREATE TABLE IF NOT EXISTS controlled_benchmark_reviews(benchmark_id INTEGER NOT NULL REFERENCES controlled_benchmarks(id),run_id INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),review TEXT NOT NULL);")
}
pub fn create(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    p: &Procedure,
    cases: Vec<b::Case>,
    rubric: String,
) -> rusqlite::Result<i64> {
    create_inner(tx, bot, chat, p, cases, rubric, None)
}
pub fn create_reviewed(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    p: &Procedure,
    cases: Vec<b::Case>,
    rubric: String,
) -> rusqlite::Result<i64> {
    if rubric.trim().is_empty() || rubric.len() > 2048 || rubric.contains('\0') {
        return Err(invalid());
    }
    create_inner(
        tx,
        bot,
        chat,
        p,
        cases,
        sha(rubric.as_bytes()),
        Some(rubric),
    )
}
fn create_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    p: &Procedure,
    cases: Vec<b::Case>,
    rubric: String,
    rubric_text: Option<String>,
) -> rusqlite::Result<i64> {
    if p.bot != bot
        || p.kind != "skill"
        || !crate::team_registry::list(tx, bot)?.contains(p)
        || cases.len() > 50
    {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM controlled_benchmarks WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if count >= 100 {
        return Err(invalid());
    }
    let mut pairs = Vec::new();
    let mut contexts = Vec::new();
    for case in &cases {
        let assisted = format!(
            "Reviewed skill revision {} (reference only):\n{}\n\nCase input:\n{}",
            p.revision, p.body, case.input
        );
        let baseline =
            runs::insert_proposal(tx, bot, chat, runs::Operation::Reason, &case.input, None)?;
        let skill = runs::insert_proposal(tx, bot, chat, runs::Operation::Reason, &assisted, None)?;
        // Identical context is required; query-dependent retrieval must not confound a pair.
        if baseline.context != skill.context {
            return Err(invalid());
        }
        contexts.push(baseline.context.as_ref().ok_or_else(invalid)?.encode());
        pairs.push((case.id(), baseline.id, skill.id));
    }
    contexts.sort();
    let spec = Spec {
        cases,
        skill: b::Skill {
            id: p.id,
            revision: p.revision,
            body_hash: sha(p.body.as_bytes()),
        },
        config: sha(serde_json::to_string(&contexts)
            .map_err(|_| invalid())?
            .as_bytes()),
        rubric,
        rubric_text,
    };
    let benchmark = b::Benchmark::new(
        spec.cases.clone(),
        spec.skill.clone(),
        spec.config.clone(),
        spec.rubric.clone(),
    )
    .map_err(|_| invalid())?;
    tx.execute(
        "INSERT INTO controlled_benchmarks(bot_id,manifest,spec) VALUES(?,?,?)",
        params![
            bot,
            benchmark.manifest_hash(),
            serde_json::to_string(&spec).map_err(|_| invalid())?
        ],
    )?;
    let id = tx.last_insert_rowid();
    for (case, a, z) in pairs {
        tx.execute(
            "INSERT INTO controlled_benchmark_pairs VALUES(?,?,?,?)",
            params![id, case, a, z],
        )?;
    }
    Ok(id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub bot: i64,
    pub skill: i64,
    pub revision: i64,
    pub rubric_hash: String,
    pub rubric: Option<String>,
    pub pairs: Vec<(String, i64, i64)>,
    pub scored: Vec<i64>,
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Record>> {
    let mut q = c.prepare(
        "SELECT id,spec FROM controlled_benchmarks WHERE bot_id=? ORDER BY id DESC LIMIT 100",
    )?;
    let mut records = Vec::new();
    for row in q.query_map([bot], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, raw) = row?;
        if raw.len() > 2 * 1024 * 1024 {
            return Err(invalid());
        }
        let spec: Spec = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if spec
            .rubric_text
            .as_ref()
            .is_some_and(|s| s.len() > 2048 || sha(s.as_bytes()) != spec.rubric)
        {
            return Err(invalid());
        }
        let mut pairs=c.prepare("SELECT case_id,baseline,assisted FROM controlled_benchmark_pairs WHERE benchmark_id=? ORDER BY case_id LIMIT 51")?;
        let pairs = pairs
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if pairs.len() != spec.cases.len() || pairs.len() > 50 {
            return Err(invalid());
        }
        let pairs = pairs
            .into_iter()
            .map(|(cid, a, z)| {
                let label = spec
                    .cases
                    .iter()
                    .find(|c| c.id() == cid)
                    .ok_or_else(invalid)?
                    .label
                    .clone();
                Ok((label, a, z))
            })
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut scores=c.prepare("SELECT run_id FROM controlled_benchmark_reviews WHERE benchmark_id=? ORDER BY run_id LIMIT 101")?;
        let scored = scores
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        if scored.len() > 100 {
            return Err(invalid());
        }
        records.push(Record {
            id,
            bot,
            skill: spec.skill.id,
            revision: spec.skill.revision,
            rubric_hash: spec.rubric,
            rubric: spec.rubric_text,
            pairs,
            scored,
        });
    }
    Ok(records)
}
fn load(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<b::Benchmark> {
    let raw: String = tx.query_row(
        "SELECT spec FROM controlled_benchmarks WHERE id=? AND bot_id=?",
        params![id, bot],
        |r| r.get(0),
    )?;
    if raw.len() > 2 * 1024 * 1024 {
        return Err(invalid());
    }
    let spec: Spec = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if spec
        .rubric_text
        .as_ref()
        .is_some_and(|s| s.len() > 2048 || sha(s.as_bytes()) != spec.rubric)
    {
        return Err(invalid());
    }
    let mut bench = b::Benchmark::new(
        spec.cases.clone(),
        spec.skill.clone(),
        spec.config.clone(),
        spec.rubric.clone(),
    )
    .map_err(|_| invalid())?;
    let mut observed_contexts = Vec::new();
    let mut q=tx.prepare("SELECT case_id,baseline,assisted FROM controlled_benchmark_pairs WHERE benchmark_id=? ORDER BY case_id")?;
    for row in q.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (case, a, z) = row?;
        let baseline = runs::find(tx, a)?.ok_or_else(invalid)?;
        let assisted = runs::find(tx, z)?.ok_or_else(invalid)?;
        if baseline.context != assisted.context {
            return Err(invalid());
        }
        observed_contexts.push(baseline.context.as_ref().ok_or_else(invalid)?.encode());

        let input = spec
            .cases
            .iter()
            .find(|c| c.id() == case)
            .ok_or_else(invalid)?;
        for (run_id, arm) in [(a, b::Arm::Baseline), (z, b::Arm::Skill)] {
            let run = runs::find(tx, run_id)?.ok_or_else(invalid)?;
            if run.bot != bot || run.operation != runs::Operation::Reason {
                return Err(invalid());
            }
            let outcome = match run.status {
                runs::Status::Completed if runs::approval_matches(tx, &run)? => {
                    b::Outcome::Completed {
                        output_hash: sha(run.result.as_ref().ok_or_else(invalid)?.as_bytes()),
                        evidence: format!("agent_run:{run_id}"),
                    }
                }
                runs::Status::OutcomeUnknown => b::Outcome::Unknown,
                runs::Status::Failed => b::Outcome::Failed,
                runs::Status::Denied | runs::Status::Revoked | runs::Status::Cancelled => {
                    b::Outcome::Missing
                }
                _ => b::Outcome::Pending,
            };
            let expected = if arm == b::Arm::Baseline {
                input.input.clone()
            } else {
                let body:String=tx.query_row("SELECT body FROM reusable_procedures WHERE id=? AND revision=? AND bot_id=? AND kind='skill'",params![spec.skill.id,spec.skill.revision,bot],|r|r.get(0))?;
                if sha(body.as_bytes()) != spec.skill.body_hash {
                    return Err(invalid());
                }
                format!(
                    "Reviewed skill revision {} (reference only):\n{}\n\nCase input:\n{}",
                    spec.skill.revision, body, input.input
                )
            };
            if run.payload != expected {
                return Err(invalid());
            }
            bench
                .attach(b::Run {
                    id: run_id,
                    executor: "approved-runtime".into(),
                    case_id: case.clone(),
                    input_hash: input.input_hash(),
                    config_hash: spec.config.clone(),
                    arm,
                    skill: if arm == b::Arm::Skill {
                        Some(spec.skill.clone())
                    } else {
                        None
                    },
                    outcome,
                })
                .map_err(|_| invalid())?;
        }
    }
    observed_contexts.sort();
    if sha(serde_json::to_string(&observed_contexts)
        .map_err(|_| invalid())?
        .as_bytes())
        != spec.config
    {
        return Err(invalid());
    }
    let mut q = tx.prepare(
        "SELECT review FROM controlled_benchmark_reviews WHERE benchmark_id=? ORDER BY run_id",
    )?;
    for raw in q.query_map([id], |r| r.get::<_, String>(0))? {
        let raw = raw?;
        if raw.len() > 4096 {
            return Err(invalid());
        }
        bench
            .review(serde_json::from_str(&raw).map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
    }
    Ok(bench)
}
pub fn summary(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<b::Summary> {
    Ok(load(tx, bot, id)?.summarize())
}
pub fn score(tx: &Transaction<'_>, bot: i64, id: i64, review: b::Review) -> rusqlite::Result<()> {
    let mut benchmark = load(tx, bot, id)?;
    benchmark.review(review.clone()).map_err(|_| invalid())?;
    tx.execute(
        "INSERT INTO controlled_benchmark_reviews VALUES(?,?,?)",
        params![
            id,
            review.run_id,
            serde_json::to_string(&review).map_err(|_| invalid())?
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution, Operation},
        storage::Store,
    };
    #[test]
    fn reviewed_pairs_are_durable_separately_approved_and_scores_are_explicit() {
        let path = std::env::temp_dir().join(format!(
            "tara-bench-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let source = store
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    0,
                    chat,
                    Operation::Reason,
                    "synthetic skill source",
                    None,
                )
            })
            .unwrap();
        store.decide_run(0, &source, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        assert!(
            store
                .finish_run(run.id, &claim, &Ok("synthetic source".into()), false)
                .unwrap()
        );
        let source = store.runs().unwrap().remove(0);
        store
            .save_skill(0, &source, "Case skill", "Read the supplied case.")
            .unwrap();
        let procedure = store.procedures(0).unwrap().remove(0);
        let cases = vec![b::Case {
            label: "fixture case".into(),
            input: "Compare these synthetic values.".into(),
            source: "synthetic:fixture-v1".into(),
        }];
        assert!(
            store
                .create_benchmark(1, chat, &procedure, cases.clone(), "d".repeat(64))
                .is_err()
        );
        let id = store
            .create_reviewed_benchmark(0, chat, &procedure, cases, "Compare accuracy".into())
            .unwrap();
        assert_eq!(store.benchmark_summary(0, id).unwrap().missing_pairs, 1);
        assert!(store.benchmark_summary(1, id).is_err());
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        let mut pair = store
            .runs()
            .unwrap()
            .into_iter()
            .filter(|r| r.id != source.id)
            .collect::<Vec<_>>();
        pair.sort_by_key(|r| r.id);
        assert_eq!(pair.len(), 2);
        for r in &pair {
            assert_eq!(r.status, runs::Status::AwaitingApproval);
            store.decide_run(0, r, Decision::Approve).unwrap();
            let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
                panic!()
            };
            assert_eq!(run.id, r.id);
            assert!(
                store
                    .finish_run(run.id, &claim, &Ok("synthetic paired output".into()), false)
                    .unwrap()
            );
        }
        assert_eq!(store.benchmark_summary(0, id).unwrap().unreviewed_pairs, 1);
        for r in &pair {
            let review = b::Review {
                run_id: r.id,
                output_hash: sha(b"synthetic paired output"),
                rubric_hash: sha(b"Compare accuracy"),
                reviewer: "owner-reviewer".into(),
                evidence: "synthetic test scoring only".into(),
                score: 5000,
            };
            let mut bad = review.clone();
            bad.reviewer = "approved-runtime".into();
            assert!(store.score_benchmark(0, id, bad).is_err());
            store.score_benchmark(0, id, review).unwrap();
        }
        let result = store.benchmark_summary(0, id).unwrap();
        assert_eq!(result.paired, 1);
        assert_eq!(result.ties, 1);
        let records = store.controlled_benchmarks(0).unwrap();
        assert_eq!(records[0].rubric.as_deref(), Some("Compare accuracy"));
        assert_eq!(records[0].scored.len(), 2);
        assert!(store.controlled_benchmarks(1).unwrap().is_empty());
        drop(store);
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.benchmark_summary(0, id).unwrap(), result);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
