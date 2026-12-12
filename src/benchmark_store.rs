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
 CREATE TABLE IF NOT EXISTS controlled_benchmark_activations(benchmark_id INTEGER NOT NULL REFERENCES controlled_benchmarks(id),event_id INTEGER NOT NULL UNIQUE REFERENCES skill_selection_events(id));
 CREATE TABLE IF NOT EXISTS controlled_benchmark_reviews(benchmark_id INTEGER NOT NULL REFERENCES controlled_benchmarks(id),run_id INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),review TEXT NOT NULL);")
}
/// Observed client-side execution, not provider-reported model identity or
/// token usage. Written in the same transaction as a completed run.
#[derive(Clone, Debug)]
pub struct Observation {
    pub provider: crate::services::provider::ProviderConfig,
    pub elapsed_ms: u64,
    pub streamed: bool,
}
pub fn migrate_observations(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS benchmark_execution_observations(run_id INTEGER PRIMARY KEY REFERENCES agent_runs(id),provider_hash TEXT NOT NULL,live INTEGER NOT NULL CHECK(live IN(0,1)),streamed INTEGER NOT NULL CHECK(streamed IN(0,1)),elapsed_ms INTEGER NOT NULL CHECK(elapsed_ms>=0),output_hash TEXT NOT NULL);")
}
fn provider_hash(p: &crate::services::provider::ProviderConfig) -> String {
    sha(serde_json::json!({"live":p.live,"base_url":p.base_url,"model":p.model,"registration":p.chatgpt_client}).to_string().as_bytes())
}
pub fn record_observation(
    tx: &Transaction<'_>,
    r: &runs::Run,
    o: &Observation,
) -> rusqlite::Result<()> {
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM controlled_benchmark_pairs WHERE baseline=? OR assisted=?)",
        params![r.id, r.id],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    if r.status != runs::Status::Completed
        || r.operation != runs::Operation::Reason
        || o.elapsed_ms > 86_400_000
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO benchmark_execution_observations VALUES(?,?,?,?,?,?)",
        params![
            r.id,
            provider_hash(&o.provider),
            o.provider.live,
            o.streamed,
            o.elapsed_ms,
            sha(r.result.as_ref().ok_or_else(invalid)?.as_bytes())
        ],
    )?;
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeEvidence {
    pub run: i64,
    pub live: bool,
    pub streamed: bool,
    pub elapsed_ms: u64,
    pub matches_reviewed_provider: bool,
}
pub fn runtime_evidence(
    c: &Connection,
    bot: i64,
    id: i64,
) -> rusqlite::Result<Vec<RuntimeEvidence>> {
    let mut q=c.prepare("SELECT o.run_id,o.provider_hash,o.live,o.streamed,o.elapsed_ms,o.output_hash FROM benchmark_execution_observations o JOIN agent_runs r ON r.id=o.run_id JOIN controlled_benchmark_pairs p ON p.baseline=r.id OR p.assisted=r.id JOIN controlled_benchmarks b ON b.id=p.benchmark_id WHERE b.bot_id=? AND b.id=? AND r.bot_id=? ORDER BY o.run_id LIMIT 100")?;
    let raw = q
        .query_map(params![bot, id, bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, bool>(3)?,
                r.get::<_, u64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (run, hash, live, streamed, elapsed_ms, output) in raw {
        let r = runs::find(c, run)?.ok_or_else(invalid)?;
        if r.status != runs::Status::Completed
            || sha(r.result.as_ref().ok_or_else(invalid)?.as_bytes()) != output
            || elapsed_ms > 86_400_000
        {
            return Err(invalid());
        }
        out.push(RuntimeEvidence {
            run,
            live,
            streamed,
            elapsed_ms,
            matches_reviewed_provider: r
                .context
                .as_ref()
                .is_some_and(|v| provider_hash(&v.provider) == hash && v.provider.live == live),
        });
    }
    Ok(out)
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
    let derived = crate::memory_skill::source(tx, p)?;
    if derived.as_ref().is_some_and(|s| !s.current) {
        return Err(invalid());
    }
    if derived.is_some()
        && (rubric_text.is_none()
            || cases.iter().any(|c| {
                !crate::intelligence::safe_text(&c.input)
                    || !crate::intelligence::safe_text(&c.source)
                    || !crate::intelligence::safe_text(&c.label)
            })
            || rubric_text
                .as_ref()
                .is_some_and(|r| !crate::intelligence::safe_text(r)))
    {
        return Err(invalid());
    }
    // A target skill already selected in common context would contaminate the baseline.
    if crate::skill_selection::current(tx, bot)?
        .values()
        .any(|v| v.active && v.procedure == p.id)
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
        let (baseline, skill) = if derived.is_some() {
            let a = runs::insert_isolated_reason(tx, bot, chat, &case.input)?;
            let z = runs::insert_isolated_reason(tx, bot, chat, &assisted)?;
            crate::memory_skill::bind_run(tx, p, &a, None)?;
            crate::memory_skill::bind_run(tx, p, &z, None)?;
            (a, z)
        } else {
            (
                runs::insert_proposal(tx, bot, chat, runs::Operation::Reason, &case.input, None)?,
                runs::insert_proposal(tx, bot, chat, runs::Operation::Reason, &assisted, None)?,
            )
        };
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
    pub runtime: Vec<RuntimeEvidence>,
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
            runtime: runtime_evidence(c, bot, id)?,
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
    let r = runs::find(tx, review.run_id)?.ok_or_else(invalid)?;
    if !crate::memory_skill::can_dispatch(tx, &r)? {
        return Err(invalid());
    }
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
                    .finish_run_observed(
                        run.id,
                        &claim,
                        &Ok("synthetic paired output".into()),
                        false,
                        Some(&Observation {
                            provider: run.context.as_ref().unwrap().provider.clone(),
                            elapsed_ms: 3,
                            streamed: false
                        })
                    )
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
        assert_eq!(records[0].runtime.len(), 2);
        assert!(
            records[0]
                .runtime
                .iter()
                .all(|v| !v.live && v.matches_reviewed_provider)
        );
        assert!(store.controlled_benchmarks(1).unwrap().is_empty());
        drop(store);
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.benchmark_summary(0, id).unwrap(), result);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}

#[derive(Clone, Debug)]
pub struct PairRun {
    pub case: String,
    pub arm: String,
    pub run: runs::Run,
    pub output_hash: Option<String>,
    pub rubric: String,
}
pub fn pairs(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<Vec<PairRun>> {
    load(tx, bot, id)?;
    let raw: String = tx.query_row(
        "SELECT spec FROM controlled_benchmarks WHERE id=? AND bot_id=?",
        params![id, bot],
        |r| r.get(0),
    )?;
    let spec: Spec = serde_json::from_str(&raw).map_err(|_| invalid())?;
    let mut q=tx.prepare("SELECT case_id,baseline,assisted FROM controlled_benchmark_pairs WHERE benchmark_id=? ORDER BY case_id")?;
    let mut rows = Vec::new();
    for row in q.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (case, a, b) = row?;
        for (id, arm) in [(a, "Baseline"), (b, "Skill")] {
            let run = runs::find(tx, id)?.ok_or_else(invalid)?;
            rows.push(PairRun {
                case: case.clone(),
                arm: arm.into(),
                output_hash: run.result.as_ref().map(|s| sha(s.as_bytes())),
                run,
                rubric: spec.rubric.clone(),
            });
        }
    }
    Ok(rows)
}
#[derive(Clone, Debug, PartialEq)]
pub struct Activation {
    pub benchmark: i64,
    pub procedure: Procedure,
    pub scores: String,
    pub expected: Option<crate::skill_selection::Selection>,
    pub policy: crate::skill_selection::Policy,
}
pub fn activation(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<Activation> {
    let benchmark = load(tx, bot, id)?;
    let raw: String = tx.query_row(
        "SELECT spec FROM controlled_benchmarks WHERE id=? AND bot_id=?",
        params![id, bot],
        |r| r.get(0),
    )?;
    let spec: Spec = serde_json::from_str(&raw).map_err(|_| invalid())?;
    let procedure = crate::team_registry::list(tx, bot)?
        .into_iter()
        .find(|p| {
            p.id == spec.skill.id
                && p.revision == spec.skill.revision
                && sha(p.body.as_bytes()) == spec.skill.body_hash
        })
        .ok_or_else(invalid)?;
    if !crate::memory_skill::available(tx, &procedure)? {
        return Err(invalid());
    }
    if crate::memory_skill::source(tx, &procedure)?.is_some() {
        for pair in pairs(tx, bot, id)? {
            if !crate::memory_skill::linked(tx, pair.run.id)?
                || !crate::memory_skill::can_dispatch(tx, &pair.run)?
            {
                return Err(invalid());
            }
        }
    }
    let evidence = runtime_evidence(tx, bot, id)?;
    if evidence.len() != spec.cases.len() * 2
        || evidence
            .iter()
            .any(|v| !v.live || !v.streamed || !v.matches_reviewed_provider)
    {
        return Err(invalid());
    }
    let rows = benchmark.explicit_pairs().map_err(|_| invalid())?;
    let values=rows.iter().enumerate().map(|(i,(_,a,b))|serde_json::json!({"case_id":i+1,"baseline":f64::from(*a)/100.0,"skill":f64::from(*b)/100.0})).collect::<Vec<_>>();
    let scores = serde_json::to_string(&values).map_err(|_| invalid())?;
    let policy = crate::skill_selection::Policy {
        minimum_complete_pairs: 3,
        minimum_mean_improvement: 5.0,
        maximum_losses: 0,
    };
    let evidence = crate::skill_selection::Evidence {
        id: 1,
        raw: scores.clone(),
    };
    if !crate::skill_selection::eligibility(&evidence, &policy).is_ok_and(|e| e.is_eligible()) {
        return Err(invalid());
    }
    let expected = crate::skill_selection::current(tx, bot)?
        .get(&procedure.name)
        .cloned();
    Ok(Activation {
        benchmark: id,
        procedure,
        scores,
        expected,
        policy,
    })
}
pub fn activate(tx: &Transaction<'_>, bot: i64, expected: &Activation) -> rusqlite::Result<()> {
    if activation(tx, bot, expected.benchmark)? != *expected {
        return Err(invalid());
    }
    crate::team_registry::save_evaluation(tx, bot, &expected.procedure, &expected.scores)?;
    let evidence = crate::skill_selection::evidence(tx, bot)?
        .remove(&expected.procedure.id)
        .ok_or_else(invalid)?;
    crate::skill_selection::change_controlled(
        tx,
        bot,
        &expected.procedure,
        expected.expected.as_ref(),
        crate::skill_selection::Action::Promote,
        Some((&evidence, &expected.policy)),
    )?;
    let event = crate::skill_selection::current(tx, bot)?[&expected.procedure.name].event;
    tx.execute(
        "INSERT INTO controlled_benchmark_activations VALUES(?,?)",
        params![expected.benchmark, event],
    )?;
    Ok(())
}
impl crate::storage::Store {
    pub fn benchmark_pairs(&mut self, bot: i64, id: i64) -> rusqlite::Result<Vec<PairRun>> {
        let tx = self.connection().unchecked_transaction()?;
        pairs(&tx, bot, id)
    }
}
impl crate::storage::Store {
    pub fn preview_benchmark_activation(&self, bot: i64, id: i64) -> rusqlite::Result<Activation> {
        let tx = self.connection().unchecked_transaction()?;
        activation(&tx, bot, id)
    }
    pub fn activate_benchmark(&mut self, bot: i64, p: &Activation) -> rusqlite::Result<()> {
        self.intelligence_write(|tx| activate(tx, bot, p))
    }
    pub fn benchmark_ids(&self, bot: i64) -> rusqlite::Result<Vec<i64>> {
        let mut q = self.connection().prepare(
            "SELECT id FROM controlled_benchmarks WHERE bot_id=? ORDER BY id DESC LIMIT 100",
        )?;
        q.query_map([bot], |r| r.get(0))?.collect()
    }
}

#[cfg(test)]
mod activation_tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution, Operation},
        storage::Store,
    };
    #[test]
    fn synthetic_scores_without_observed_live_execution_cannot_activate() {
        let path = std::env::temp_dir().join(format!(
            "tara-controlled-activation-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let source = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, Operation::Reason, "synthetic experience", None)
            })
            .unwrap();
        store.decide_run(0, &source, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        store
            .finish_run(run.id, &claim, &Ok("fixture experience".into()), false)
            .unwrap();
        let source = store.runs().unwrap().remove(0);
        store
            .save_skill(
                0,
                &source,
                "Controlled fixture skill",
                "Read the exact input.",
            )
            .unwrap();
        let skill = store.procedures(0).unwrap().remove(0);
        let cases = (1..=3)
            .map(|n| b::Case {
                label: format!("fixture {n}"),
                input: format!("synthetic input {n}"),
                source: format!("synthetic:v1/{n}"),
            })
            .collect();
        let rubric = "a".repeat(64);
        let id = store
            .create_benchmark(0, chat, &skill, cases, rubric.clone())
            .unwrap();
        assert!(store.preview_benchmark_activation(0, id).is_err());
        for pair in store.benchmark_pairs(0, id).unwrap() {
            store.decide_run(0, &pair.run, Decision::Approve).unwrap();
            let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
                panic!()
            };
            store
                .finish_run(run.id, &claim, &Ok("synthetic output".into()), false)
                .unwrap();
            store
                .score_benchmark(
                    0,
                    id,
                    b::Review {
                        run_id: run.id,
                        output_hash: sha(b"synthetic output"),
                        rubric_hash: rubric.clone(),
                        reviewer: "synthetic independent reviewer".into(),
                        evidence: "synthetic scoring fixture only".into(),
                        score: if pair.arm == "Baseline" { 6000 } else { 8000 },
                    },
                )
                .unwrap();
        }
        assert!(store.skill_selections(0).unwrap().is_empty());
        assert!(store.preview_benchmark_activation(0, id).is_err());
        assert!(store.skill_selections(0).unwrap().is_empty());
        drop(store);
        let store = Store::open(&path).unwrap();
        assert!(store.preview_benchmark_activation(0, id).is_err());
        assert!(store.skill_selections(0).unwrap().is_empty());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
