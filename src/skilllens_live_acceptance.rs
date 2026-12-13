//! Explicit, isolated, owner-authorized acceptance only; never in ordinary regression.
use crate::{
    app::State,
    benchmark_store,
    context_access::Owner,
    intelligence, memory_skill,
    runs::{self, Decision, Execution, Status},
    services::{
        Message, Role,
        chatgpt::{self, runtime},
        provider::ProviderConfig,
    },
    skill_benchmark::Case,
    storage::Store,
};
use std::{
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU8, Ordering},
    time::{Duration, Instant},
};
#[test]
#[ignore = "six explicitly owner-authorized live subscription requests; isolated acceptance workspace only"]
fn owner_approved_paired_evaluation() {
    assert_eq!(
        std::env::var("TARA_OWNER_LIVE_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let dir = PathBuf::from(std::env::var_os("TARA_SKILLLENS_EVIDENCE").unwrap());
    let raw = std::fs::read(dir.join("manifest.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let cases: Vec<Case> = serde_json::from_value(manifest["cases"].clone()).unwrap();
    assert_eq!(cases.len(), 3);
    let rubric = manifest["rubric"].as_str().unwrap().to_owned();
    let skill = manifest["skill"].as_str().unwrap();
    let production = directories::BaseDirs::new()
        .unwrap()
        .home_dir()
        .join(".local/share/stillroom/stillroom.sqlite3");
    let c = rusqlite::Connection::open_with_flags(
        production,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let provider = c
        .query_row(
            "SELECT live,base_url,model,chatgpt_client FROM settings WHERE id=1",
            [],
            |r| {
                Ok(ProviderConfig {
                    live: r.get(0)?,
                    base_url: r.get(1)?,
                    model: r.get(2)?,
                    chatgpt_client: r.get(3)?,
                })
            },
        )
        .unwrap();
    drop(c);
    assert!(provider.live && !provider.model.is_empty());
    let client = provider.chatgpt_client.as_ref().unwrap();
    let expected = std::env::var("TARA_SKILLLENS_ACCOUNT").unwrap();
    let accounts = runtime::accounts().expect("Account metadata unavailable");
    assert!(
        accounts.iter().any(|a| &a.client_id == client
            && a.email
                .as_deref()
                .is_some_and(|e| e.eq_ignore_ascii_case(&expected))
            && a.signed_in
            && a.plan
            && !a.reconciliation_required),
        "Selected authorized account mismatch; no inference"
    );
    println!(
        "Verified selected owner-approved account and configured model {}",
        provider.model
    );
    let path = dir.join("isolated.sqlite3");
    assert!(!path.exists(), "Refuse replay of previous evaluation");
    let state = State::from_store(Store::open(&path).unwrap()).unwrap();
    let chat = state.current().id;
    let mut store = state.store.unwrap();
    store
        .intelligence_write(|tx| {
            tx.execute(
                "UPDATE settings SET live=?,base_url=?,model=?,chatgpt_client=? WHERE id=1",
                rusqlite::params![
                    provider.live,
                    provider.base_url,
                    provider.model,
                    provider.chatgpt_client
                ],
            )?;
            Ok(())
        })
        .unwrap();
    let mid = store
        .intelligence_write(|tx| {
            intelligence::create(tx, Owner::Agent(0), "Synthetic review method", skill, None)
        })
        .unwrap();
    let m = intelligence::get(store.connection(), mid).unwrap();
    let preview = memory_skill::preview(
        store.connection(),
        0,
        &m,
        "Evidence-first review",
        skill,
        runs::unix_now() + 300,
    )
    .unwrap();
    let pid = store
        .intelligence_write(|tx| memory_skill::save(tx, 0, &preview))
        .unwrap();
    let p = store
        .procedures(0)
        .unwrap()
        .into_iter()
        .find(|v| v.id == pid)
        .unwrap();
    let id = store
        .create_reviewed_benchmark(0, chat, &p, cases.clone(), rubric.clone())
        .unwrap();
    let mut pairs = store.benchmark_pairs(0, id).unwrap();
    pairs.sort_by_key(|r| r.run.id);
    assert_eq!(pairs.len(), 6);
    let mut log = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join("observations.jsonl"))
        .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for pair in pairs {
        let r = pair.run;
        let ctx = r.context.as_ref().unwrap();
        assert_eq!(ctx.provider, provider);
        assert!(
            ctx.memory_data.is_empty()
                && ctx.memory_trace.is_empty()
                && ctx.personal_data.is_empty()
                && ctx.resume_data.is_none()
        );
        store.decide_run(0, &r, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!("approved run not claimed")
        };
        assert_eq!(r.id, run.id);
        let ctx = run.context.as_ref().unwrap();
        let history = [Message::new(
            Role::User,
            crate::personal::contextual_prompt(&ctx.personal_data, &run.payload),
        )];
        let body =
            chatgpt::responses_body(&ctx.provider.model, &history, &ctx.instructions).unwrap();
        let started = Instant::now();
        let dispatch = AtomicU8::new(0);
        let mut output = String::new();
        let (cancel, rx) = tokio::sync::oneshot::channel::<()>();
        println!("Dispatch reviewed paired run #{} (one attempt)", run.id);
        let result=rt.block_on(async{
            let future=runtime::inference_observed(client,&body,rx,&dispatch,|part|output.push_str(&part));
            tokio::pin!(future);
            let mut interval=tokio::time::interval(Duration::from_secs(5));
            let mut cancel=Some(cancel);
            loop{tokio::select!{
                r=&mut future=>break r,
                _=interval.tick()=>{if !store.heartbeat_run(run.id,&claim).unwrap_or(false){if let Some(c)=cancel.take(){let _=c.send(());}}}
            }}
        });
        let elapsed = started.elapsed().as_millis() as u64;
        let outcome = result
            .as_ref()
            .map(|_| output.clone())
            .map_err(|e| e.clone());
        let uncertain = result.is_err() && dispatch.load(Ordering::Acquire) == 1;
        assert!(
            store
                .finish_run_observed(
                    run.id,
                    &claim,
                    &outcome,
                    uncertain,
                    Some(&benchmark_store::Observation {
                        provider: provider.clone(),
                        elapsed_ms: elapsed,
                        streamed: true
                    })
                )
                .unwrap()
        );
        let stored = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        let usage = result.as_ref().ok();
        let record = serde_json::json!({"run":run.id,"requested_model":provider.model,"terminal_metadata":usage,"elapsed_ms":elapsed,"status":stored.status.label(),"output_sha256":stored.result.as_ref().map(|v|benchmark_store::sha(v.as_bytes()))});
        writeln!(log, "{}", record).unwrap();
        log.sync_all().unwrap();
        println!("Receipt {}", record);
        assert_eq!(
            stored.status,
            Status::Completed,
            "Stop on noncompleted run; no replay."
        );
    }
    assert_eq!(
        benchmark_store::runtime_evidence(store.connection(), 0, id)
            .unwrap()
            .len(),
        6
    );
    assert!(store.skill_selections(0).unwrap().is_empty());
    println!("PASS six live paired runs, no activation; independent scoring pending.");
}
