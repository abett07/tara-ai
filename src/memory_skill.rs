//! Explicit memory-to-skill conversion. No model calls or new authority.
//! The source link remains authoritative for every later evaluation or use.
use crate::{
    context_access::Owner,
    intelligence::{self, Memory},
    runs::{self, Run},
    team_registry::{self, Procedure},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS memory_skill_sources(procedure_id INTEGER PRIMARY KEY REFERENCES reusable_procedures(id),owner INTEGER NOT NULL,memory_id INTEGER NOT NULL REFERENCES memories(id),memory_revision INTEGER NOT NULL,memory_hash TEXT NOT NULL CHECK(length(memory_hash)=64),skill_hash TEXT NOT NULL CHECK(length(skill_hash)=64));
    CREATE TABLE IF NOT EXISTS memory_skill_runs(run_id INTEGER PRIMARY KEY REFERENCES agent_runs(id),procedure_id INTEGER NOT NULL REFERENCES memory_skill_sources(procedure_id),payload_hash TEXT NOT NULL CHECK(length(payload_hash)=64),selection_event INTEGER REFERENCES skill_selection_events(id));")
}
fn hash(s: &str) -> String {
    crate::benchmark_store::sha(s.as_bytes())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub memory: i64,
    pub revision: i64,
    pub owner: i64,
    pub current: bool,
}
fn link(c: &Connection, id: i64) -> rusqlite::Result<Option<(i64, i64, i64, String, String)>> {
    c.query_row("SELECT owner,memory_id,memory_revision,memory_hash,skill_hash FROM memory_skill_sources WHERE procedure_id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()
}
pub fn source(c: &Connection, p: &Procedure) -> rusqlite::Result<Option<Source>> {
    let Some((owner, id, revision, digest, skill)) = link(c, p.id)? else {
        return Ok(None);
    };
    let current = owner == p.bot
        && p.kind == "skill"
        && p.source == id
        && hash(&p.body) == skill
        && intelligence::get(c, id).is_ok_and(|m| {
            m.owner == Owner::Agent(owner)
                && m.revision == revision
                && hash(&m.body) == digest
                && intelligence::skill_source_current(c, &m).unwrap_or(false)
        });
    Ok(Some(Source {
        memory: id,
        revision,
        owner,
        current,
    }))
}
pub fn available(c: &Connection, p: &Procedure) -> rusqlite::Result<bool> {
    Ok(source(c, p)?.is_none_or(|s| s.current))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub memory: Memory,
    pub name: String,
    pub body: String,
    revision: i64,
    expires: u64,
}
pub fn preview(
    c: &Connection,
    owner: i64,
    m: &Memory,
    name: &str,
    body: &str,
    expires: u64,
) -> rusqlite::Result<Preview> {
    let pause = crate::dispatch_pause::get(c)?;
    let now = runs::unix_now();
    if pause.paused
        || expires <= now
        || expires - now > 300
        || owner < 0
        || m.owner != Owner::Agent(owner)
        || intelligence::get(c, m.id)? != *m
        || !intelligence::skill_source_current(c, m)?
        || name.trim() != name
        || !intelligence::safe_text(name)
        || !intelligence::safe_text(body)
        || name.chars().any(|ch| ch.is_control())
        || body.chars().any(|ch| ch.is_control() && ch != '\n')
    {
        return Err(invalid());
    }
    crate::skill_metadata::validate_skill(&crate::skill_metadata::SkillMetadata {
        name,
        revision: 1,
        instructions: &body.lines().collect::<Vec<_>>(),
        constraints: &[],
        source_ids: &[m.id],
    })
    .map_err(|_| invalid())?;
    // A memory-derived name cannot silently replace an unrelated skill lineage.
    for p in team_registry::list(c, owner)?
        .iter()
        .filter(|p| p.kind == "skill" && p.name == name)
    {
        if !link(c, p.id)?.is_some_and(|(o, id, _, _, _)| o == owner && id == m.id) {
            return Err(invalid());
        }
    }
    Ok(Preview {
        memory: m.clone(),
        name: name.into(),
        body: body.into(),
        revision: pause.revision,
        expires,
    })
}
pub fn save(tx: &Transaction<'_>, owner: i64, r: &Preview) -> rusqlite::Result<i64> {
    if preview(tx, owner, &r.memory, &r.name, &r.body, r.expires)? != *r {
        return Err(invalid());
    }
    let previous = team_registry::list(tx, owner)?
        .into_iter()
        .find(|p| p.kind == "skill" && p.name == r.name);
    if previous.as_ref().is_some_and(|p| {
        p.body == r.body
            && source(tx, p)
                .is_ok_and(|v| v.is_some_and(|s| s.current && s.revision == r.memory.revision))
    }) {
        return Err(invalid());
    }
    // Same content under a new memory revision still requires a new skill revision.
    let id = team_registry::save_memory_skill(tx, owner, &r.name, &r.body, r.memory.id)?;
    if previous.is_some_and(|p| p.id == id) {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO memory_skill_sources VALUES(?,?,?,?,?,?)",
        params![
            id,
            owner,
            r.memory.id,
            r.memory.revision,
            hash(&r.memory.body),
            hash(&r.body)
        ],
    )?;
    Ok(id)
}
fn selected(c: &Connection, p: &Procedure) -> rusqlite::Result<Option<i64>> {
    let current = crate::skill_selection::current(c, p.bot)?;
    let Some(s) = current
        .get(&p.name)
        .filter(|s| s.active && s.procedure == p.id)
    else {
        return Ok(None);
    };
    Ok(Some(s.event))
}
pub fn bind_run(
    tx: &Transaction<'_>,
    p: &Procedure,
    run: &Run,
    selection: Option<i64>,
) -> rusqlite::Result<()> {
    if !source(tx, p)?.is_some_and(|s| s.current)
        || run.bot != p.bot
        || run.operation != runs::Operation::Reason
        || run.status != runs::Status::AwaitingApproval
        || selection.is_some() && selected(tx, p)? != selection
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO memory_skill_runs VALUES(?,?,?,?)",
        params![run.id, p.id, hash(&run.payload), selection],
    )?;
    Ok(())
}
pub fn linked(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM memory_skill_runs WHERE run_id=?)",
        [id],
        |r| r.get(0),
    )
}
pub fn can_dispatch(c: &Connection, r: &Run) -> rusqlite::Result<bool> {
    let binding:Option<(i64,String,Option<i64>)>=c.query_row("SELECT procedure_id,payload_hash,selection_event FROM memory_skill_runs WHERE run_id=?",[r.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    let Some((id, digest, event)) = binding else {
        return Ok(true);
    };
    let Some(p) = team_registry::list(c, r.bot)?
        .into_iter()
        .find(|p| p.id == id)
    else {
        return Ok(false);
    };
    Ok(r.operation == runs::Operation::Reason
        && hash(&r.payload) == digest
        && source(c, &p)?.is_some_and(|s| s.current)
        && (event.is_none() || selected(c, &p)? == event))
}
pub fn propose_reuse(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    p: &Procedure,
    task: &str,
) -> rusqlite::Result<Run> {
    if p.bot != owner
        || !team_registry::list(tx, owner)?.contains(p)
        || !source(tx, p)?.is_some_and(|s| s.current)
        || task.trim().is_empty()
        || !intelligence::safe_text(task)
        || crate::dispatch_pause::get(tx)?.paused
    {
        return Err(invalid());
    }
    let event = selected(tx, p)?.ok_or_else(invalid)?;
    let payload = format!(
        "Reviewed skill revision {} (reference only):\n{}\n\nTask:\n{}",
        p.revision, p.body, task
    );
    let r = runs::insert_isolated_reason(tx, owner, chat, &payload)?;
    bind_run(tx, p, &r, Some(event))?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution, Status},
        skill_benchmark as b,
        skill_selection::{Action, Policy},
        storage::Store,
    };
    fn fixture() -> (std::path::PathBuf, Store, i64) {
        let path = std::env::temp_dir().join(format!(
            "tara-memory-skill-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        (path, s.store.unwrap(), chat)
    }
    fn mem(s: &mut Store, owner: Owner, topic: &str, body: &str) -> Memory {
        let id = s
            .intelligence_write(|tx| intelligence::create(tx, owner, topic, body, None))
            .unwrap();
        intelligence::get(s.connection(), id).unwrap()
    }
    fn candidate(s: &mut Store, m: &Memory) -> Procedure {
        let r = preview(
            s.connection(),
            0,
            m,
            "Compare evidence",
            "Check the supplied evidence.\nState uncertainty.",
            runs::unix_now() + 300,
        )
        .unwrap();
        let id = s.intelligence_write(|tx| save(tx, 0, &r)).unwrap();
        assert!(s.intelligence_write(|tx| save(tx, 0, &r)).is_err());
        s.procedures(0)
            .unwrap()
            .into_iter()
            .find(|p| p.id == id)
            .unwrap()
    }
    fn cases() -> Vec<b::Case> {
        (1..=3)
            .map(|n| b::Case {
                label: format!("Fixture case {n}"),
                input: format!("Compare the supplied evidence, synthetic item {n}."),
                source: format!("fixture:v1/{n}"),
            })
            .collect()
    }
    #[test]
    fn native_conversion_review_and_shared_source_suppression() {
        let (path, mut store, chat) = fixture();
        let a = store
            .intelligence_write(|tx| {
                intelligence::suggest(
                    tx,
                    Owner::Agent(0),
                    "evidence",
                    "Check values.",
                    chat,
                    "Synthetic shared source",
                    50,
                )
            })
            .unwrap();
        let b = store
            .intelligence_write(|tx| {
                intelligence::suggest(
                    tx,
                    Owner::Agent(0),
                    "other",
                    "State uncertainty.",
                    chat,
                    "Synthetic shared source",
                    50,
                )
            })
            .unwrap();
        let m = intelligence::get(store.connection(), a).unwrap();
        store
            .intelligence_write(|tx| intelligence::review(tx, a, m.revision, true))
            .unwrap();
        let mut state = State::from_store(store).unwrap();
        state.open_memories();
        let m = state
            .intelligence
            .memories
            .iter()
            .find(|m| m.id == a)
            .unwrap()
            .clone();
        state.begin_memory_skill(&m);
        state
            .intelligence
            .skill_name
            .replace_text("Synthetic native candidate");
        state.intelligence.skill_body.replace_text("Check values.");
        state.preview_memory_skill();
        assert!(state.intelligence.skill_review.is_some());
        state
            .intelligence
            .skill_body
            .replace_text("Changed after review.");
        state.save_memory_skill();
        assert!(state.procedures.is_empty());
        state.intelligence.skill_body.replace_text("Check values.");
        state.preview_memory_skill();
        state.save_memory_skill();
        let p = state.procedures[0].clone();
        assert!(state.memory_skill_sources[&p.id].current);
        assert!(state.skill_selections.is_empty());
        // Save a copy of this synthetic pre-suppression workspace only when explicitly requested for native QA.
        if let Some(target) = std::env::var_os("TARA_MEMORY_SKILL_FIXTURE_DB") {
            let out = std::path::PathBuf::from(target);
            assert!(!out.exists());
            let conn = state.store.as_ref().unwrap().connection();
            conn.execute("VACUUM INTO ?", [out.to_str().unwrap()])
                .unwrap();
        }
        let other = intelligence::get(state.store.as_ref().unwrap().connection(), b).unwrap();
        state.review_memory(b, other.revision, false);
        assert!(!state.memory_skill_sources[&p.id].current);
        let store = state.store.as_ref().unwrap();
        assert_eq!(intelligence::get(store.connection(), a).unwrap(), m);
        assert!(
            preview(
                store.connection(),
                0,
                &m,
                "Different name",
                "Check values.",
                runs::unix_now() + 300
            )
            .is_err()
        );
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn preview_is_exact_owned_accepted_unsuppressed_and_pause_fenced() {
        let (path, mut s, chat) = fixture();
        let personal = mem(&mut s, Owner::User, "personal", "Synthetic personal fact");
        let m = mem(
            &mut s,
            Owner::Agent(0),
            "evidence",
            "Check the supplied evidence.",
        );
        let pending = s
            .intelligence_write(|tx| {
                intelligence::suggest(
                    tx,
                    Owner::Agent(0),
                    "pending",
                    "Synthetic inference",
                    chat,
                    "Synthetic pending source",
                    50,
                )
            })
            .unwrap();
        let pending = intelligence::get(s.connection(), pending).unwrap();
        let prep = |s: &Store, m: &Memory| {
            preview(
                s.connection(),
                0,
                m,
                "Compare evidence",
                "Read supplied values.",
                runs::unix_now() + 300,
            )
        };
        assert!(prep(&s, &personal).is_err());
        assert!(prep(&s, &pending).is_err());
        assert!(
            preview(
                s.connection(),
                1,
                &m,
                "Foreign",
                "Read values.",
                runs::unix_now() + 300
            )
            .is_err()
        );
        assert!(
            preview(
                s.connection(),
                0,
                &m,
                "Compare evidence",
                "password=synthetic",
                runs::unix_now() + 300
            )
            .is_err()
        );
        let r = prep(&s, &m).unwrap();
        let p = s.dispatch_pause().unwrap();
        s.set_dispatch_pause(p, true).unwrap();
        let p = s.dispatch_pause().unwrap();
        s.set_dispatch_pause(p, false).unwrap();
        assert!(s.intelligence_write(|tx| save(tx, 0, &r)).is_err());
        let r = prep(&s, &m).unwrap();
        s.intelligence_write(|tx| {
            intelligence::edit(tx, m.id, m.revision, "evidence", "Updated synthetic source")
        })
        .unwrap();
        assert!(s.intelligence_write(|tx| save(tx, 0, &r)).is_err());
        let current = intelligence::get(s.connection(), m.id).unwrap();
        let p = candidate(&mut s, &current);
        assert!(source(s.connection(), &p).unwrap().unwrap().current);
        assert!(s.procedures(1).unwrap().is_empty());
        assert!(s.skill_selections(0).unwrap().is_empty());
        s.intelligence_write(|tx| intelligence::forget(tx, current.id, current.revision))
            .unwrap();
        assert!(!source(s.connection(), &p).unwrap().unwrap().current);
        drop(s);
        let s = Store::open(&path).unwrap();
        assert!(!source(s.connection(), &p).unwrap().unwrap().current);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn benchmark_arms_exclude_private_context_and_source_change_cancels_approved_arm() {
        let (path, mut s, chat) = fixture();
        let m = mem(
            &mut s,
            Owner::Agent(0),
            "evidence",
            "Check the supplied evidence.",
        );
        let p = candidate(&mut s, &m);
        let id = s
            .create_reviewed_benchmark(0, chat, &p, cases(), "Accuracy and uncertainty".into())
            .unwrap();
        let rows = s.benchmark_pairs(0, id).unwrap();
        assert_eq!(rows.len(), 6);
        for pair in &rows {
            let ctx = pair.run.context.as_ref().unwrap();
            assert!(
                ctx.memory_data.is_empty()
                    && ctx.personal_data.is_empty()
                    && ctx.memory_trace.is_empty()
            );
            assert!(linked(s.connection(), pair.run.id).unwrap());
        }
        let first = rows.iter().min_by_key(|r| r.run.id).unwrap();
        s.decide_run(0, &first.run, Decision::Approve).unwrap();
        s.intelligence_write(|tx| {
            intelligence::edit(
                tx,
                m.id,
                m.revision,
                "evidence",
                "Corrected synthetic source",
            )
        })
        .unwrap();
        assert!(matches!(s.execute_run().unwrap(), Execution::Changed));
        assert_eq!(
            s.runs()
                .unwrap()
                .into_iter()
                .find(|r| r.id == first.run.id)
                .unwrap()
                .status,
            Status::Cancelled
        );
        for pair in rows.iter().filter(|r| r.run.id != first.run.id) {
            assert!(s.decide_run(0, &pair.run, Decision::Approve).is_err());
        }
        assert!(
            s.create_reviewed_benchmark(0, chat, &p, cases(), "Accuracy".into())
                .is_err()
        );
        assert!(s.preview_benchmark_activation(0, id).is_err());
        assert_eq!(s.benchmark_summary(0, id).unwrap().missing_pairs, 3);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn manual_promotion_cannot_bypass_live_evidence_and_controlled_reuse_is_revocable() {
        let (path, mut s, chat) = fixture();
        let m = mem(
            &mut s,
            Owner::Agent(0),
            "evidence",
            "Check the supplied evidence.",
        );
        let p = candidate(&mut s, &m);
        let scores = r#"[{"case_id":1,"baseline":60,"skill":80},{"case_id":2,"baseline":60,"skill":80},{"case_id":3,"baseline":60,"skill":80}]"#;
        s.save_skill_evaluation(0, &p, scores).unwrap();
        let e = s.skill_evidence(0).unwrap()[&p.id].clone();
        let policy = Policy {
            minimum_complete_pairs: 3,
            minimum_mean_improvement: 5.,
            maximum_losses: 0,
        };
        assert!(
            s.change_skill_selection(0, &p, None, Action::Promote, Some((&e, &policy)))
                .is_err()
        );
        assert!(
            s.intelligence_write(|tx| propose_reuse(tx, 0, chat, &p, "Synthetic task"))
                .is_err()
        );
        let id = s
            .create_reviewed_benchmark(0, chat, &p, cases(), "Accuracy and uncertainty".into())
            .unwrap();
        for row in s.benchmark_pairs(0, id).unwrap() {
            s.decide_run(0, &row.run, Decision::Approve).unwrap();
            let Execution::Reason { run, claim } = s.execute_run().unwrap() else {
                panic!()
            };
            s.finish_run_observed(
                run.id,
                &claim,
                &Ok("Synthetic offline output".into()),
                false,
                Some(&crate::benchmark_store::Observation {
                    provider: run.context.as_ref().unwrap().provider.clone(),
                    elapsed_ms: 2,
                    streamed: false,
                }),
            )
            .unwrap();
            s.score_benchmark(
                0,
                id,
                b::Review {
                    run_id: run.id,
                    output_hash: hash("Synthetic offline output"),
                    rubric_hash: hash("Accuracy and uncertainty"),
                    reviewer: "fixture-reviewer".into(),
                    evidence: "Synthetic score only".into(),
                    score: if row.arm == "Baseline" { 6000 } else { 8000 },
                },
            )
            .unwrap();
        }
        assert!(s.preview_benchmark_activation(0, id).is_err());
        // Exercise the positive transition using explicitly synthetic observation
        // fixtures. No provider.start or actual network request is performed.
        s.intelligence_write(|tx|{tx.execute("UPDATE settings SET live=1,base_url='https://api.openai.com/v1',model='synthetic-fixture-only',chatgpt_client=NULL WHERE id=1",[])?;Ok(())}).unwrap();
        let id = s
            .create_reviewed_benchmark(0, chat, &p, cases(), "Fixture alternate scoring".into())
            .unwrap();
        for row in s.benchmark_pairs(0, id).unwrap() {
            s.decide_run(0, &row.run, Decision::Approve).unwrap();
            let Execution::Reason { run, claim } = s.execute_run().unwrap() else {
                panic!()
            };
            s.finish_run_observed(
                run.id,
                &claim,
                &Ok("Synthetic observed fixture output".into()),
                false,
                Some(&crate::benchmark_store::Observation {
                    provider: run.context.as_ref().unwrap().provider.clone(),
                    elapsed_ms: 3,
                    streamed: true,
                }),
            )
            .unwrap();
            s.score_benchmark(
                0,
                id,
                b::Review {
                    run_id: run.id,
                    output_hash: hash("Synthetic observed fixture output"),
                    rubric_hash: hash("Fixture alternate scoring"),
                    reviewer: "fixture-reviewer".into(),
                    evidence: "Synthetic transition test only".into(),
                    score: if row.arm == "Baseline" { 6000 } else { 8000 },
                },
            )
            .unwrap();
        }
        let activation = s.preview_benchmark_activation(0, id).unwrap();
        s.activate_benchmark(0, &activation).unwrap();
        assert!(s.activate_benchmark(0, &activation).is_err());
        let reuse = s
            .intelligence_write(|tx| propose_reuse(tx, 0, chat, &p, "Synthetic task"))
            .unwrap();
        assert_eq!(reuse.status, Status::AwaitingApproval);
        s.decide_run(0, &reuse, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = s.execute_run().unwrap() else {
            panic!()
        };
        assert_eq!(run.id, reuse.id);
        s.intelligence_write(|tx| intelligence::forget(tx, m.id, m.revision))
            .unwrap();
        assert!(!s.heartbeat_run(run.id, &claim).unwrap());
        s.finish_run(run.id, &claim, &Ok("Late synthetic result".into()), false)
            .unwrap();
        let stored = s
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        assert_eq!(stored.status, Status::OutcomeUnknown);
        assert!(stored.result.is_none());
        assert!(
            s.intelligence_write(|tx| propose_reuse(tx, 0, chat, &p, "Synthetic task"))
                .is_err()
        );
        let selection = s.skill_selections(0).unwrap()[&p.name].clone();
        s.change_skill_selection(0, &p, Some(&selection), Action::Deactivate, None)
            .unwrap();
        let selection = s.skill_selections(0).unwrap()[&p.name].clone();
        assert!(
            s.change_skill_selection(0, &p, Some(&selection), Action::Restore, None)
                .is_err()
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
