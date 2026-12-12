//! Synthetic-only ATS review, grounded values and original-byte proofs.
//! No network, upload, website entry or external submission is implemented here.
use crate::{job_store as j, runs};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn sha(v: &[u8]) -> String {
    crate::library::digest(v)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub required: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub field: String,
    pub value: String,
    pub confirmed: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub owner: i64,
    pub draft: i64,
    pub candidate: i64,
    pub resume: i64,
    pub source_run: i64,
    pub source_record: i64,
    pub destination: String,
    pub field_revision: i64,
    pub detection_run: i64,
    pub detection_sha256: String,
    pub original_sha256: String,
    pub original_size: usize,
    pub fields: Vec<Field>,
    pub answers: Vec<Answer>,
    pub fixture_only: bool,
}
impl Manifest {
    pub fn digest(&self) -> String {
        sha(serde_json::to_string(self)
            .expect("serializable manifest")
            .as_bytes())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub action: String,
    pub manifest_sha256: String,
    pub fixture_only: bool,
    pub external_submission: bool,
}
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS ats_reviewed_manifests(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,draft_id INTEGER NOT NULL REFERENCES job_application_drafts(id),digest TEXT NOT NULL UNIQUE,manifest TEXT NOT NULL,status TEXT NOT NULL CHECK(status IN ('proposed','approved','fixture_validated')),action TEXT UNIQUE);")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewRecord {
    pub id: i64,
    pub manifest: Manifest,
    pub status: String,
    pub action: Option<String>,
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<ReviewRecord>> {
    let mut q=c.prepare("SELECT id,digest,manifest,status,action FROM ats_reviewed_manifests WHERE bot_id=? ORDER BY id DESC LIMIT 100")?;
    q.query_map([bot], |r| {
        let raw: String = r.get(2)?;
        if raw.len() > 32768 {
            return Err(invalid());
        }
        let manifest: Manifest = serde_json::from_str(&raw).map_err(|_| invalid())?;
        let digest: String = r.get(1)?;
        let status: String = r.get(3)?;
        let action: Option<String> = r.get(4)?;
        if manifest.owner != bot
            || !manifest.fixture_only
            || manifest.digest() != digest
            || !matches!(
                status.as_str(),
                "proposed" | "approved" | "fixture_validated"
            )
            || (status == "fixture_validated") != action.is_some()
        {
            return Err(invalid());
        }
        Ok(ReviewRecord {
            id: r.get(0)?,
            manifest,
            status,
            action,
        })
    })?
    .collect()
}
pub fn preview_answers(candidate: &j::Candidate) -> Option<Vec<Answer>> {
    if candidate.facts[0].trim().is_empty()
        || candidate.facts[0].len() > 2048
        || candidate.facts[3] != "three"
    {
        return None;
    }
    Some(vec![
        Answer {
            field: "name".into(),
            value: candidate.facts[0].clone(),
            confirmed: true,
        },
        Answer {
            field: "experience".into(),
            value: "three".into(),
            confirmed: true,
        },
        Answer {
            field: "reviewed".into(),
            value: "true".into(),
            confirmed: true,
        },
    ])
}
/// Parse only the bundled synthetic form result from a completed approved tool run.
pub fn detect(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<Vec<Field>> {
    let run = runs::find(tx, id)?.ok_or_else(invalid)?;
    if run.bot != bot
        || run.status != runs::Status::Completed
        || run.operation != runs::Operation::McpCall
        || !runs::approval_matches(tx, &run)?
        || serde_json::from_str::<Value>(&run.payload).ok()
            != serde_json::from_str::<Value>(&crate::desktop::fixture_proposal()).ok()
    {
        return Err(invalid());
    }
    let raw = run.result.ok_or_else(invalid)?;
    if raw.len() > 16384 {
        return Err(invalid());
    }
    let value: Value = serde_json::from_str(&raw).map_err(|_| invalid())?;
    let data = &value["structuredContent"];
    if data["fixture"] != "job-application-v1"
        || data["external_submission"] != false
        || data["receipt"] != "fixture-validation-only"
        || data["missing_before"] != true
    {
        return Err(invalid());
    }
    let fields: Vec<Field> =
        serde_json::from_value(data["fields"].clone()).map_err(|_| invalid())?;
    let expected = vec![
        Field {
            name: "name".into(),
            kind: "text".into(),
            required: true,
        },
        Field {
            name: "experience".into(),
            kind: "select".into(),
            required: true,
        },
        Field {
            name: "reviewed".into(),
            kind: "checkbox".into(),
            required: true,
        },
    ];
    if fields != expected {
        return Err(invalid());
    }
    Ok(fields)
}
fn current(
    tx: &Transaction<'_>,
    bot: i64,
    draft: &j::Draft,
) -> rusqlite::Result<(j::Candidate, j::Resume)> {
    let snapshot = j::snapshot(tx, bot)?;
    if draft.bot != bot
        || draft.status != crate::jobs::Status::Queued
        || !snapshot.drafts.contains(draft)
        || !j::pinned_inputs_match(
            draft,
            snapshot.candidate.as_ref(),
            snapshot.resume.as_ref(),
            &crate::records::list(tx, bot)?,
        )
    {
        return Err(invalid());
    }
    Ok((
        snapshot.candidate.ok_or_else(invalid)?,
        snapshot.resume.ok_or_else(invalid)?,
    ))
}
pub fn prepare(
    tx: &Transaction<'_>,
    bot: i64,
    draft: &j::Draft,
    detection: i64,
    answers: Vec<Answer>,
) -> rusqlite::Result<Manifest> {
    let (candidate, resume) = current(tx, bot, draft)?;
    let fields = detect(tx, bot, detection)?;
    if answers.len() != fields.len() {
        return Err(invalid());
    }
    let mut names = std::collections::BTreeSet::new();
    for answer in &answers {
        if !answer.confirmed
            || !names.insert(&answer.field)
            || !fields.iter().any(|f| f.name == answer.field)
            || answer.value.len() > 2048
        {
            return Err(invalid());
        }
        let expected = match answer.field.as_str() {
            "name" => candidate.facts[0].as_str(),
            "experience" if candidate.facts[3] == "three" => "three",
            "reviewed" => "true",
            _ => return Err(invalid()),
        };
        if expected.is_empty() || answer.value != expected {
            return Err(invalid());
        }
    }
    let (original, bytes) =
        crate::library::original(tx, bot, resume.library_id)?.ok_or_else(invalid)?;
    if sha(&bytes) != original.sha256 {
        return Err(invalid());
    }
    let detection_run = runs::find(tx, detection)?.ok_or_else(invalid)?;
    Ok(Manifest {
        owner: bot,
        draft: draft.id,
        candidate: candidate.id,
        resume: resume.id,
        source_run: draft.source_run,
        source_record: draft.record_id,
        destination: draft.destination.clone(),
        field_revision: draft.field_review.revision,
        detection_run: detection,
        detection_sha256: sha(detection_run.result.ok_or_else(invalid)?.as_bytes()),
        original_sha256: original.sha256,
        original_size: bytes.len(),
        fields,
        answers,
        fixture_only: true,
    })
}
fn recheck(tx: &Transaction<'_>, bot: i64, m: &Manifest) -> rusqlite::Result<()> {
    let draft = j::drafts(tx, bot)?
        .into_iter()
        .find(|d| d.id == m.draft)
        .ok_or_else(invalid)?;
    if &prepare(tx, bot, &draft, m.detection_run, m.answers.clone())? != m {
        return Err(invalid());
    }
    Ok(())
}
pub fn propose(tx: &Transaction<'_>, bot: i64, m: &Manifest) -> rusqlite::Result<i64> {
    recheck(tx, bot, m)?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM ats_reviewed_manifests WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if count >= 100 {
        return Err(invalid());
    }
    tx.execute("INSERT INTO ats_reviewed_manifests(bot_id,draft_id,digest,manifest,status) VALUES(?,?,?,?,'proposed')",params![bot,m.draft,m.digest(),serde_json::to_string(m).map_err(|_|invalid())?])?;
    Ok(tx.last_insert_rowid())
}
pub fn approve(tx: &Transaction<'_>, bot: i64, id: i64, m: &Manifest) -> rusqlite::Result<()> {
    recheck(tx, bot, m)?;
    let changed=tx.execute("UPDATE ats_reviewed_manifests SET status='approved' WHERE id=? AND bot_id=? AND digest=? AND manifest=? AND status='proposed'",params![id,bot,m.digest(),serde_json::to_string(m).map_err(|_|invalid())?])?;
    if changed != 1 {
        return Err(invalid());
    }
    Ok(())
}
/// Consume one exact approved manifest in a local, atomic fixture validator.
/// This receipt proves local validation only, never an application submission.
pub fn validate_fixture(
    tx: &Transaction<'_>,
    bot: i64,
    id: i64,
    m: &Manifest,
) -> rusqlite::Result<Receipt> {
    recheck(tx, bot, m)?;
    if crate::dispatch_pause::get(tx)?.paused {
        return Err(invalid());
    }
    let action = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    let changed=tx.execute("UPDATE ats_reviewed_manifests SET status='fixture_validated',action=? WHERE id=? AND bot_id=? AND digest=? AND manifest=? AND status='approved'",params![action,id,bot,m.digest(),serde_json::to_string(m).map_err(|_|invalid())?])?;
    if changed != 1 {
        return Err(invalid());
    }
    Ok(Receipt {
        action,
        manifest_sha256: m.digest(),
        fixture_only: true,
        external_submission: false,
    })
}
pub fn receipt(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<Receipt> {
    let (action,digest):(String,String)=tx.query_row("SELECT action,digest FROM ats_reviewed_manifests WHERE id=? AND bot_id=? AND status='fixture_validated'",params![id,bot],|r|Ok((r.get(0)?,r.get(1)?)))?;
    Ok(Receipt {
        action,
        manifest_sha256: digest,
        fixture_only: true,
        external_submission: false,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution, Operation},
        storage::Store,
    };
    use serde_json::json;
    pub(crate) fn completed(
        store: &mut Store,
        chat: i64,
        op: Operation,
        payload: &str,
        result: String,
    ) -> runs::Run {
        let run = store
            .intelligence_write(|tx| runs::insert_proposal(tx, 0, chat, op, payload, None))
            .unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        let Execution::Tool { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        assert!(
            store
                .finish_run(run.id, &claim, &Ok(result), false)
                .unwrap()
        );
        store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap()
    }
    #[test]
    fn grounded_manifest_requires_exact_review_and_original_resume_bytes() {
        let path = std::env::temp_dir().join(format!(
            "tara-ats-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let source = "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs";
        let body=json!({"jobs":[{"id":17,"title":"Synthetic Engineer","location":{"name":"Remote"},"absolute_url":"https://example.invalid/job"}]}).to_string();
        let run = completed(
            &mut store,
            chat,
            Operation::FetchWebsite,
            source,
            format!(
                "Source: {source}\nUntrusted retrieved text (not rendered or executed):\n{body}"
            ),
        );
        store.save_source(0, &run).unwrap();
        let record = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; j::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Candidate".into();
        facts[3] = "three".into();
        store.save_candidate(None, facts.clone()).unwrap();
        let pdf = path.with_extension("pdf");
        std::fs::write(&pdf, include_bytes!("../assets/tools/resume-fixture.pdf")).unwrap();
        store
            .import_library(0, crate::library::read(&pdf, false).unwrap())
            .unwrap();
        let library = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, library).unwrap();
        let snap = store.job_snapshot(0).unwrap();
        let candidate = snap.candidate.unwrap().id;
        let resume = snap.resume.unwrap().id;
        store.prepare_job(0, &record, candidate, resume).unwrap();
        let draft = store.job_snapshot(0).unwrap().drafts.remove(0);
        let detection=completed(&mut store,chat,Operation::McpCall,&crate::desktop::fixture_proposal(),json!({"structuredContent":{"fixture":"job-application-v1","external_submission":false,"missing_before":true,"receipt":"fixture-validation-only","fields":[{"name":"name","kind":"text","required":true},{"name":"experience","kind":"select","required":true},{"name":"reviewed","kind":"checkbox","required":true}]}}).to_string());
        let answers = vec![
            Answer {
                field: "name".into(),
                value: facts[0].clone(),
                confirmed: true,
            },
            Answer {
                field: "experience".into(),
                value: "three".into(),
                confirmed: true,
            },
            Answer {
                field: "reviewed".into(),
                value: "true".into(),
                confirmed: true,
            },
        ];
        let mut fabricated = answers.clone();
        fabricated[0].value = "invented".into();
        assert!(
            store
                .prepare_ats_manifest(0, &draft, detection.id, fabricated)
                .is_err()
        );
        assert!(
            store
                .prepare_ats_manifest(1, &draft, detection.id, answers.clone())
                .is_err()
        );
        let manifest = store
            .prepare_ats_manifest(0, &draft, detection.id, answers)
            .unwrap();
        assert_eq!(
            manifest.original_sha256,
            sha(include_bytes!("../assets/tools/resume-fixture.pdf"))
        );
        let id = store.propose_ats_manifest(0, &manifest).unwrap();
        assert!(store.validate_ats_fixture(0, id, &manifest).is_err());
        let mut changed = manifest.clone();
        changed.destination = "https://example.invalid/other".into();
        assert!(store.approve_ats_manifest(0, id, &changed).is_err());
        store.approve_ats_manifest(0, id, &manifest).unwrap();
        let receipt = store.validate_ats_fixture(0, id, &manifest).unwrap();
        assert!(receipt.fixture_only);
        assert!(!receipt.external_submission);
        assert!(store.validate_ats_fixture(0, id, &manifest).is_err());
        drop(store);
        let mut store = State::from_store(Store::open(&path).unwrap())
            .unwrap()
            .store
            .unwrap();
        assert_eq!(store.ats_receipt(0, id).unwrap(), receipt);
        let records = store.ats_reviews(0).unwrap();
        assert_eq!(records[0].status, "fixture_validated");
        assert_eq!(records[0].manifest, manifest);
        assert!(store.ats_reviews(1).unwrap().is_empty());
        assert!(store.ats_receipt(1, id).is_err());
        store.intelligence_write(|tx| {tx.execute("UPDATE library_original_documents SET body=zeroblob(length(body)) WHERE library_id=?",[library])?;Ok(())}).unwrap();
        assert!(store.approve_ats_manifest(0, id, &manifest).is_err());
        drop(store);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(pdf).unwrap();
    }
}
