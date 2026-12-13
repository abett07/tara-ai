//! Owner-reviewed local ATS transfers. Never accepts employer URLs or automatically retries.
use crate::{job_store, library, native_session_auth};
use base64::Engine;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
const ORIGIN: &str = "http://ats-fixture:8090";
pub const NAMES: [&str; 10] = [
    "first_name",
    "last_name",
    "email",
    "phone",
    "location",
    "linkedin",
    "years_experience",
    "work_authorization",
    "sponsorship",
    "cover_letter",
];
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub value: String,
    pub user_revision: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftLink {
    pub draft: i64,
    pub source_record: i64,
    pub source_run: i64,
    pub field_revision: i64,
    pub fields_sha256: String,
}
pub fn draft_link(c: &Connection, owner: i64, d: &job_store::Draft) -> rusqlite::Result<DraftLink> {
    let current = job_store::current_draft(c, owner, d.id)?;
    let snap = job_store::snapshot(c, owner)?;
    if current != *d
        || d.status != crate::jobs::Status::Queued
        || !d.field_review.reviewed
        || !crate::job_saved::visible(c, owner, d.record_id)?
        || !job_store::pinned_inputs_match(
            d,
            snap.candidate.as_ref(),
            snap.resume.as_ref(),
            &crate::records::list(c, owner)?,
        )
    {
        return Err(invalid());
    }
    Ok(DraftLink {
        draft: d.id,
        source_record: d.record_id,
        source_run: d.source_run,
        field_revision: d.field_review.revision,
        fields_sha256: job_store::field_digest(d),
    })
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub owner: i64,
    pub chat: i64,
    pub candidate: i64,
    pub resume: i64,
    pub library: i64,
    pub observation: String,
    pub session_sha256: String,
    pub name: String,
    pub original_sha256: String,
    pub original_size: usize,
    pub answers: BTreeMap<String, Answer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_link: Option<DraftLink>,
}
impl Manifest {
    pub fn digest(&self) -> String {
        library::digest(serde_json::to_string(self).expect("manifest").as_bytes())
    }
    pub fn fields(&self) -> BTreeMap<String, String> {
        self.answers
            .iter()
            .map(|(k, v)| (k.clone(), v.value.clone()))
            .collect()
    }
}
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    const PARENT: &str = "CREATE TABLE IF NOT EXISTS local_ats_transfers(id INTEGER PRIMARY KEY,owner INTEGER NOT NULL,digest TEXT NOT NULL UNIQUE,intent TEXT NOT NULL,manifest TEXT NOT NULL,status TEXT NOT NULL CHECK(status IN ('proposed','review_approved','review_claimed','reviewed','submit_approved','submit_claimed','submitted','unknown','cancelled')),review TEXT,receipt TEXT);";
    const CHILD: &str = "CREATE TABLE IF NOT EXISTS local_ats_actions(transfer INTEGER NOT NULL REFERENCES local_ats_transfers(id),action TEXT NOT NULL CHECK(action IN ('review','submit')),request TEXT NOT NULL UNIQUE,status TEXT NOT NULL CHECK(status IN ('claimed','completed','unknown')),receipt TEXT,PRIMARY KEY(transfer,action));";
    c.execute_batch(PARENT)?;
    c.execute_batch(CHILD)?;
    let schema: String = c.query_row(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='local_ats_transfers'",
        [],
        |r| r.get(0),
    )?;
    if !schema.contains("'cancelled'") {
        // Preserve both parent and child history while upgrading this branch's earlier schema.
        // Store owns the migration transaction; foreign_keys remains ON throughout.
        c.execute_batch(&PARENT.replace("local_ats_transfers", "next_local_ats_transfers"))?;
        c.execute_batch(
            &CHILD
                .replace("local_ats_actions", "next_local_ats_actions")
                .replace("local_ats_transfers", "next_local_ats_transfers"),
        )?;
        c.execute_batch("INSERT INTO next_local_ats_transfers SELECT id,owner,digest,intent,manifest,status,review,receipt FROM local_ats_transfers;INSERT INTO next_local_ats_actions SELECT transfer,action,request,status,receipt FROM local_ats_actions;DROP TABLE local_ats_actions;DROP TABLE local_ats_transfers;ALTER TABLE next_local_ats_transfers RENAME TO local_ats_transfers;ALTER TABLE next_local_ats_actions RENAME TO local_ats_actions;")?;
    }
    c.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS local_ats_active_intent ON local_ats_transfers(intent) WHERE status!='cancelled';CREATE TABLE IF NOT EXISTS local_ats_schema_v2(id INTEGER PRIMARY KEY CHECK(id=1));INSERT OR IGNORE INTO local_ats_schema_v2 VALUES(1);")
}
/// Only after a verified native close; never releases a submitted or uncertain intent.
pub fn cancel_closed(
    tx: &Transaction<'_>,
    id: i64,
    m: &Manifest,
    rid: &str,
    result: &Value,
) -> rusqlite::Result<()> {
    verify_transport(result, rid, "close", m.owner).map_err(|_| invalid())?;
    if result["closed"] != true {
        return Err(invalid());
    }
    let (state, _) = record(tx, id, m)?;
    if !matches!(
        state.as_str(),
        "proposed" | "review_approved" | "reviewed" | "submit_approved"
    ) {
        return Err(invalid());
    }
    let submissions: i64 = tx.query_row(
        "SELECT count(*) FROM local_ats_actions WHERE transfer=? AND action='submit'",
        [id],
        |r| r.get(0),
    )?;
    if submissions != 0 {
        return Err(invalid());
    }
    tx.execute(
        "UPDATE local_ats_transfers SET status='cancelled' WHERE id=?",
        [id],
    )?;
    Ok(())
}
fn validate(m: &Manifest) -> rusqlite::Result<()> {
    let meta = crate::browser_transfer_meta::TransferMetadata {
        source_id: m.library,
        direction: crate::browser_transfer_meta::TransferDirection::Upload,
        basename: &m.name,
        byte_size: m.original_size as u64,
        sha256: &m.original_sha256,
    };
    crate::browser_transfer_card::transfer_card(
        &meta,
        &meta,
        crate::browser_transfer_card::TransferStatus::AwaitingReview,
    )
    .map_err(|_| invalid())?;
    if !hex(&m.observation, 64)
        || !hex(&m.session_sha256, 64)
        || !hex(&m.original_sha256, 64)
        || m.name.len() > 120
        || m.name.is_empty()
        || m.name.chars().any(|c| c.is_control() || "/\\:".contains(c))
        || !(m.name.to_lowercase().ends_with(".pdf") || m.name.to_lowercase().ends_with(".docx"))
        || !(1..=5 * 1024 * 1024).contains(&m.original_size)
        || m.answers.len() != 10
    {
        return Err(invalid());
    }
    for key in NAMES {
        let a = m.answers.get(key).ok_or_else(invalid)?;
        if !hex(&a.user_revision, 64)
            || a.value.len() > 2048
            || a.value.trim() != a.value
            || a.value
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
            || ([
                "first_name",
                "last_name",
                "email",
                "work_authorization",
                "sponsorship",
            ]
            .contains(&key)
                && a.value.is_empty())
        {
            return Err(invalid());
        }
    }
    Ok(())
}
fn recheck(tx: &Transaction<'_>, m: &Manifest) -> rusqlite::Result<Vec<u8>> {
    validate(m)?;
    if !crate::runs::owner_exists(tx, m.owner, m.chat)? {
        return Err(invalid());
    }
    let s = job_store::snapshot(tx, m.owner)?;
    if s.candidate.as_ref().map(|v| v.id) != Some(m.candidate)
        || !s
            .resume
            .as_ref()
            .is_some_and(|v| v.id == m.resume && v.library_id == m.library)
    {
        return Err(invalid());
    }
    if let Some(link) = &m.draft_link {
        let draft = job_store::current_draft(tx, m.owner, link.draft)?;
        if draft_link(tx, m.owner, &draft)? != *link
            || draft.candidate_version != m.candidate
            || draft.resume_version != m.resume
            || tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
                [m.chat],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid());
        }
    }
    let (info, bytes) = library::original(tx, m.owner, m.library)?.ok_or_else(invalid)?;
    if info.name != m.name
        || bytes.len() != m.original_size
        || info.sha256 != m.original_sha256
        || library::digest(&bytes) != m.original_sha256
    {
        return Err(invalid());
    }
    Ok(bytes)
}
/// Every field is an explicit reviewed answer revision; sensitive answers are never inferred.
pub fn prepare(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    detection: &Value,
    answers: BTreeMap<String, Answer>,
) -> rusqlite::Result<Manifest> {
    if detection["receipt"]["action"] != "detect"
        || detection["receipt"]["agent"] != owner
        || detection["receipt"]["fixture_only"] != true
        || detection["destination"] != format!("{ORIGIN}/review")
    {
        return Err(invalid());
    }
    let session = detection["session"]
        .as_str()
        .filter(|v| hex(v, 64))
        .ok_or_else(invalid)?;
    let fields = detection["fields"].as_array().ok_or_else(invalid)?;
    if fields.len() != 11
        || fields.iter().take(10).zip(NAMES).any(|(f, n)| f["id"] != n)
        || fields[10]["id"] != "resume"
    {
        return Err(invalid());
    }
    let expected: Value =
        serde_json::from_str(include_str!("../assets/tools/local-ats-catalog.json"))
            .map_err(|_| invalid())?;
    if detection["fields"] != expected {
        return Err(invalid());
    }
    let observation = detection["observation"]
        .as_str()
        .ok_or_else(invalid)?
        .to_owned();
    // JS catalog insertion order is id,label,kind,required. Reconstruct it exactly.
    let catalog = fields
        .iter()
        .map(|f| {
            format!(
                "{{\"id\":{},\"label\":{},\"kind\":{},\"required\":{}}}",
                f["id"], f["label"], f["kind"], f["required"]
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    if library::digest(format!("[{catalog}]").as_bytes()) != observation {
        return Err(invalid());
    }
    let s = job_store::snapshot(tx, owner)?;
    let candidate = s.candidate.ok_or_else(invalid)?;
    let resume = s.resume.ok_or_else(invalid)?;
    let (info, bytes) = library::original(tx, owner, resume.library_id)?.ok_or_else(invalid)?;
    let m = Manifest {
        owner,
        chat,
        candidate: candidate.id,
        resume: resume.id,
        library: resume.library_id,
        observation,
        session_sha256: library::digest(session.as_bytes()),
        name: info.name,
        original_sha256: info.sha256,
        original_size: bytes.len(),
        answers,
        draft_link: None,
    };
    recheck(tx, &m)?;
    Ok(m)
}
pub fn bind_draft(
    tx: &Transaction<'_>,
    m: &mut Manifest,
    d: &job_store::Draft,
) -> rusqlite::Result<()> {
    if m.draft_link.is_some() || d.candidate_version != m.candidate || d.resume_version != m.resume
    {
        return Err(invalid());
    }
    m.draft_link = Some(draft_link(tx, m.owner, d)?);
    recheck(tx, m)?;
    Ok(())
}
/// Digest-checked bounded history; malformed rows are errors, never unrelated.
fn transfer_rows(c: &Connection, owner: i64) -> rusqlite::Result<Vec<(i64, String, Manifest)>> {
    let mut q=c.prepare("SELECT id,status,manifest,digest FROM local_ats_transfers WHERE owner=? ORDER BY id DESC LIMIT 101")?;
    let rows = q
        .query_map([owner], |r| {
            let raw: String = r.get(2)?;
            if raw.len() > 32768 {
                return Err(invalid());
            }
            let m: Manifest = serde_json::from_str(&raw).map_err(|_| invalid())?;
            if m.owner != owner || m.digest() != r.get::<_, String>(3)? {
                return Err(invalid());
            }
            validate(&m)?;
            Ok((r.get(0)?, r.get(1)?, m))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 100 {
        return Err(invalid());
    }
    Ok(rows)
}
pub fn blocks_draft(
    c: &Connection,
    owner: i64,
    draft: i64,
    include_cancelled: bool,
) -> rusqlite::Result<bool> {
    Ok(transfer_rows(c, owner)?.iter().any(|(_, status, m)| {
        (include_cancelled || status != "cancelled")
            && m.draft_link.as_ref().is_none_or(|l| l.draft == draft)
    }))
}
pub fn propose(tx: &Transaction<'_>, m: &Manifest) -> rusqlite::Result<i64> {
    recheck(tx, m)?;
    if let Some(link) = &m.draft_link {
        if blocks_draft(tx, m.owner, link.draft, false)? {
            return Err(invalid());
        }
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM local_ats_transfers WHERE owner=?",
        [m.owner],
        |r| r.get(0),
    )?;
    if count >= 100 {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO local_ats_transfers(owner,digest,intent,manifest,status) VALUES(?,?,?,?,'proposed')",
        params![
            m.owner,
            m.digest(),
            library::digest(serde_json::to_string(&(m.owner,m.chat,&m.original_sha256,m.fields())).map_err(|_|invalid())?.as_bytes()),
            serde_json::to_string(m).map_err(|_| invalid())?
        ],
    )?;
    Ok(tx.last_insert_rowid())
}
fn record(
    tx: &Transaction<'_>,
    id: i64,
    m: &Manifest,
) -> rusqlite::Result<(String, Option<String>)> {
    tx.query_row("SELECT status,review FROM local_ats_transfers WHERE id=? AND owner=? AND digest=? AND manifest=?",params![id,m.owner,m.digest(),serde_json::to_string(m).map_err(|_|invalid())?],|r|Ok((r.get(0)?,r.get(1)?)))
}
/// Explicit approval, separately for file transfer/review and final submission.
pub fn approve(
    tx: &Transaction<'_>,
    id: i64,
    m: &Manifest,
    action: &str,
    expected_review: Option<&str>,
) -> rusqlite::Result<()> {
    recheck(tx, m)?;
    let (state, review) = record(tx, id, m)?;
    let next = match (action, state.as_str()) {
        ("review", "proposed") if expected_review.is_none() => "review_approved",
        ("submit", "reviewed") if review.as_deref() == expected_review && review.is_some() => {
            completed_review(tx, id, m)?;
            "submit_approved"
        }
        _ => return Err(invalid()),
    };
    tx.execute(
        "UPDATE local_ats_transfers SET status=? WHERE id=?",
        params![next, id],
    )?;
    Ok(())
}
/// Must commit this claim before any browser I/O. Claimed/unknown actions can never be reclaimed.
pub fn claim(
    tx: &Transaction<'_>,
    id: i64,
    m: &Manifest,
    session: &str,
    action: &str,
) -> rusqlite::Result<(String, Value)> {
    let bytes = recheck(tx, m)?;
    if crate::dispatch_pause::get(tx)?.paused
        || !hex(session, 64)
        || library::digest(session.as_bytes()) != m.session_sha256
    {
        return Err(invalid());
    }
    let (state, review) = record(tx, id, m)?;
    let (expected, next) = match action {
        "review" => ("review_approved", "review_claimed"),
        "submit" => ("submit_approved", "submit_claimed"),
        _ => return Err(invalid()),
    };
    if state != expected {
        return Err(invalid());
    }
    if action == "submit" {
        completed_review(tx, id, m)?;
    }
    let request = native_session_auth::nonce().map_err(|_| invalid())?;
    let body = if action == "review" {
        json!({"action":action,"agent":m.owner,"session":session,"manifest":m.digest(),"fields":m.fields(),"resume":{"name":m.name,"size":m.original_size,"sha256":m.original_sha256,"bytes":base64::engine::general_purpose::STANDARD.encode(bytes)}})
    } else {
        json!({"action":action,"agent":m.owner,"session":session,"manifest":m.digest(),"review":review.ok_or_else(invalid)?})
    };
    tx.execute(
        "INSERT INTO local_ats_actions VALUES(?,?,?,'claimed',NULL)",
        params![id, action, request],
    )?;
    tx.execute(
        "UPDATE local_ats_transfers SET status=? WHERE id=?",
        params![next, id],
    )?;
    Ok((request, body))
}
pub fn verify_transport(v: &Value, rid: &str, action: &str, owner: i64) -> Result<(), ()> {
    let r = &v["receipt"];
    if !hex(rid, 32)
        || r["request"] != rid
        || r["action"] != action
        || r["agent"] != owner
        || r["fixture_only"] != true
        || r["status"] != "completed"
        || !r["id"].as_str().is_some_and(|s| hex(s, 32))
    {
        return Err(());
    }
    Ok(())
}
fn review_proof<'a>(m: &Manifest, result: &'a Value) -> rusqlite::Result<&'a str> {
    if result["manifest"] != m.digest()
        || result.get("_local_reconciliation").is_some()
        || result["outbound_bytes_verified"] != true
        || result["external_submission"] != false
        || result["fields"] != json!(m.fields())
        || result["original"]
            != json!({"name":m.name,"bytes":m.original_size,"sha256":m.original_sha256})
    {
        return Err(invalid());
    }
    result["review"]
        .as_str()
        .filter(|s| hex(s, 64))
        .ok_or_else(invalid)
}
fn completed_review(c: &Connection, id: i64, m: &Manifest) -> rusqlite::Result<()> {
    let (rid, raw, token): (String, String, String) = c.query_row(
        "SELECT a.request,a.receipt,t.review FROM local_ats_actions a JOIN local_ats_transfers t ON t.id=a.transfer WHERE a.transfer=? AND a.action='review' AND a.status='completed' AND t.receipt=a.receipt",
        [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if raw.len() > 32768 {
        return Err(invalid());
    }
    let v: Value = serde_json::from_str(&raw).map_err(|_| invalid())?;
    verify_transport(&v, &rid, "review", m.owner).map_err(|_| invalid())?;
    if review_proof(m, &v)? != token {
        return Err(invalid());
    }
    Ok(())
}
/// Caller records unknown on *any* I/O, parsing or proof error. It never schedules another attempt.
pub fn finish(
    tx: &Transaction<'_>,
    id: i64,
    m: &Manifest,
    rid: &str,
    action: &str,
    result: &Value,
) -> rusqlite::Result<()> {
    verify_transport(result, rid, action, m.owner).map_err(|_| invalid())?;
    let (status, parent_review) = record(tx, id, m)?;
    if result["manifest"] != m.digest() || result.get("_local_reconciliation").is_some() {
        return Err(invalid());
    }
    let (next, review) = match (action, status.as_str()) {
        ("review", "review_claimed") => {
            let clean: bool = tx.query_row(
                "SELECT receipt IS NULL AND NOT EXISTS(SELECT 1 FROM local_ats_actions WHERE transfer=? AND action='submit') FROM local_ats_transfers WHERE id=?",
                params![id, id], |r| r.get(0),
            )?;
            if parent_review.is_some() || !clean {
                return Err(invalid());
            }
            ("reviewed", Some(review_proof(m, result)?))
        }
        ("submit", "submit_claimed")
            if result["fixture_only"] == true && result["submission_verified"] == true =>
        {
            completed_review(tx, id, m)?;
            submission_proof(m, result)?;
            ("submitted", None)
        }
        _ => return Err(invalid()),
    };
    let raw = serde_json::to_string(result).map_err(|_| invalid())?;
    if raw.len() > 32768 {
        return Err(invalid());
    }
    if tx.execute("UPDATE local_ats_actions SET status='completed',receipt=? WHERE transfer=? AND action=? AND request=? AND status='claimed' AND receipt IS NULL",params![raw,id,action,rid])?!=1{return Err(invalid());}
    tx.execute(
        "UPDATE local_ats_transfers SET status=?,review=coalesce(?,review),receipt=? WHERE id=?",
        params![next, review, raw, id],
    )?;
    Ok(())
}
fn submission_proof(m: &Manifest, result: &Value) -> rusqlite::Result<()> {
    if result["fixture_only"] != true
        || result["submission_verified"] != true
        || result["manifest"] != m.digest()
    {
        return Err(invalid());
    }
    let r = &result["site_receipt"];
    let receipt = r["receipt_id"].as_str().ok_or_else(invalid)?;
    if receipt.len() != 30
        || !receipt.starts_with("ATS-TEST-")
        || !receipt.as_bytes()[9..23].iter().all(u8::is_ascii_digit)
        || receipt.as_bytes()[23] != b'-'
        || !receipt.as_bytes()[24..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b))
        || r["job"] != "Senior Software Engineer (Test Job)"
        || r["fields"] != json!(m.fields())
        || r["resume"]["filename"] != m.name
        || r["resume"]["bytes"] != m.original_size
        || r["resume"]["sha256"] != m.original_sha256
    {
        return Err(invalid());
    }
    Ok(())
}
/// Explicit evidence-only recovery. This operation cannot dispatch or approve a submission.
pub fn reconcile(
    tx: &Transaction<'_>,
    id: i64,
    m: &Manifest,
    rid: &str,
    result: &Value,
) -> rusqlite::Result<()> {
    verify_transport(result, rid, "reconcile", m.owner).map_err(|_| invalid())?;
    submission_proof(m, result)?;
    if record(tx, id, m)?.0 != "unknown" {
        return Err(invalid());
    }
    completed_review(tx, id, m)?;
    let submit_request: String = tx.query_row(
        "SELECT request FROM local_ats_actions WHERE transfer=? AND action='submit' AND status='unknown' AND receipt IS NULL",
        [id], |r| r.get(0),
    )?;
    if !hex(&submit_request, 32) || result.get("_local_reconciliation").is_some() {
        return Err(invalid());
    }
    // Local consistency metadata, not independent cryptographic authentication. Keep the
    // original submit claim and the exact recovery request without changing the schema.
    let mut retained = result.clone();
    retained["_local_reconciliation"] = json!({"submit_request":submit_request,"request":rid});
    let raw = serde_json::to_string(&retained).map_err(|_| invalid())?;
    if raw.len() > 32768 {
        return Err(invalid());
    }
    if tx.execute("UPDATE local_ats_actions SET status='completed',receipt=? WHERE transfer=? AND action='submit' AND status='unknown'",params![raw,id])?!=1{return Err(invalid());}
    tx.execute(
        "UPDATE local_ats_transfers SET status='submitted',receipt=? WHERE id=?",
        params![raw, id],
    )?;
    Ok(())
}
/// Native foreground dispatch: durable claim commits before I/O; every failed outcome is quarantined.
pub async fn execute(
    store: &mut crate::storage::Store,
    id: i64,
    m: &Manifest,
    session: &str,
    action: &str,
    key: &str,
    port: u16,
) -> Result<Value, ()> {
    let (rid, body) = store
        .intelligence_write(|tx| claim(tx, id, m, session, action))
        .map_err(|_| ())?;
    let result = request(key, port, &rid, &body).await;
    match result {
        Ok(value)
            if store
                .intelligence_write(|tx| finish(tx, id, m, &rid, action, &value))
                .is_ok() =>
        {
            Ok(value)
        }
        _ => {
            let _ = store.intelligence_write(|tx| quarantine(tx, m.owner));
            Err(())
        }
    }
}

/// Explicit recovery/quarantine. Receipt absence is not evidence that the action failed.
pub fn quarantine(tx: &Transaction<'_>, owner: i64) -> rusqlite::Result<usize> {
    tx.execute("UPDATE local_ats_actions SET status='unknown' WHERE status='claimed' AND transfer IN (SELECT id FROM local_ats_transfers WHERE owner=?)",[owner])?;
    tx.execute("UPDATE local_ats_transfers SET status='unknown' WHERE owner=? AND status IN ('review_claimed','submit_claimed')",[owner])
}
/// Fixed loopback transport, separate native viewer key. No redirects, proxies or unbounded bodies.
pub async fn request(key: &str, port: u16, rid: &str, body: &Value) -> Result<Value, ()> {
    if !hex(rid, 32) || port < 1024 {
        return Err(());
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|_| ())?;
    let mut r = client
        .post(format!("http://127.0.0.1:{port}/ats"))
        .bearer_auth(key)
        .header("x-tara-request-id", rid)
        .header("connection", "close")
        .json(body)
        .send()
        .await
        .map_err(|_| ())?;
    if r.status() != 200 || r.content_length().is_some_and(|n| n > 32768) {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 32768 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    let v = serde_json::from_slice(&bytes).map_err(|_| ())?;
    verify_transport(
        &v,
        rid,
        body["action"].as_str().ok_or(())?,
        body["agent"].as_i64().ok_or(())?,
    )?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, storage::Store};
    fn setup() -> (Store, i64) {
        let state = State::from_store(
            Store::open(&std::env::temp_dir().join(format!(
                "tara-local-ats-{}.sqlite",
                native_session_auth::nonce().unwrap()
            )))
            .unwrap(),
        )
        .unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let mut facts: [String; job_store::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Acceptance".into();
        // All fixture answers below are explicit test values, not inferred profile facts.
        store
            .save_candidate(None, std::mem::take(&mut facts))
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "tara-local-fixture-{}.pdf",
            native_session_auth::nonce().unwrap()
        ));
        std::fs::write(&path, include_bytes!("../assets/tools/resume-fixture.pdf")).unwrap();
        store
            .import_library(0, library::read(&path, false).unwrap())
            .unwrap();
        std::fs::remove_file(path).unwrap();
        let id = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, id).unwrap();
        (store, chat)
    }
    fn answers() -> BTreeMap<String, Answer> {
        NAMES
            .into_iter()
            .map(|n| {
                let value = match n {
                    "first_name" => "Synthetic",
                    "last_name" => "Acceptance",
                    "email" => "synthetic@example.invalid",
                    "work_authorization" => "Test authorization only",
                    "sponsorship" => "no",
                    _ => "",
                };
                (
                    n.to_owned(),
                    Answer {
                        value: value.into(),
                        user_revision: library::digest(
                            format!("explicit synthetic owner answer:{n}:{value}").as_bytes(),
                        ),
                    },
                )
            })
            .collect()
    }
    fn fake_detection() -> Value {
        let fields: Vec<Value> =
            serde_json::from_str(include_str!("../assets/tools/local-ats-catalog.json")).unwrap();
        let cat = fields
            .iter()
            .map(|f| {
                format!(
                    "{{\"id\":{},\"label\":{},\"kind\":{},\"required\":{}}}",
                    f["id"], f["label"], f["kind"], f["required"]
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        json!({"session":"a".repeat(64),"fields":fields,"observation":library::digest(format!("[{cat}]").as_bytes()),"destination":format!("{ORIGIN}/review"),"receipt":{"action":"detect","agent":0,"fixture_only":true}})
    }
    #[test]
    fn linked_fixture_exact_draft_and_field_revision_recovery_scope() {
        use crate::{
            job_store::{self as j, FieldAction as A},
            runs::{self, Decision, Execution, Operation},
        };
        let (mut store, chat) = setup();
        let candidate = store.job_snapshot(0).unwrap().candidate.unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap();
        let url = crate::records::Source::command("lever demo").unwrap().url;
        let run = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, Operation::FetchWebsite, &url, None)
            })
            .unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        let Execution::Tool { run, claim } = store.execute_run().unwrap() else {
            panic!("expected local synthetic claim")
        };
        let data = json!([{"id":"a","text":"Synthetic A","categories":{},"hostedUrl":"https://example.com/a"},{"id":"b","text":"Synthetic B","categories":{},"hostedUrl":"https://example.com/b"}]);
        let result = format!(
            "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{}",
            run.payload, data
        );
        store
            .finish_run(run.id, &claim, &Ok(result), false)
            .unwrap();
        let done = store.runs().unwrap().remove(0);
        store.save_source(0, &done).unwrap();
        let sources = store.source_records(0).unwrap();
        for source in &sources {
            store
                .prepare_job(0, source, candidate.id, resume.id)
                .unwrap();
        }
        let draft = store.job_snapshot(0).unwrap().drafts[0].clone();
        assert!(draft_link(store.connection(), 0, &draft).is_err());
        store
            .change_job_fields(
                0,
                &draft,
                A::Add {
                    key: "Fixture note".into(),
                    required: false,
                },
            )
            .unwrap();
        let draft = j::current_draft(store.connection(), 0, draft.id).unwrap();
        store.change_job_fields(0, &draft, A::Review).unwrap();
        let draft = j::current_draft(store.connection(), 0, draft.id).unwrap();
        let other = store
            .job_snapshot(0)
            .unwrap()
            .drafts
            .into_iter()
            .find(|d| d.id != draft.id)
            .unwrap();
        let mut m = store
            .intelligence_write(|tx| prepare(tx, 0, chat, &fake_detection(), answers()))
            .unwrap();
        let legacy = serde_json::to_string(&m).unwrap();
        assert!(!legacy.contains("draft_link"));
        let legacy_parsed: Manifest = serde_json::from_str(&legacy).unwrap();
        assert_eq!(legacy_parsed.digest(), m.digest());
        store
            .intelligence_write(|tx| bind_draft(tx, &mut m, &draft))
            .unwrap();
        assert_eq!(
            m.draft_link.as_ref().unwrap().field_revision,
            draft.field_review.revision
        );
        let id = store.intelligence_write(|tx| propose(tx, &m)).unwrap();
        let evidence = j::preparation_evidence(store.connection(), 0, chat, &draft).unwrap();
        assert!(
            evidence.source_current
                && evidence.resume_current
                && evidence.candidate_current
                && evidence.reviewed
        );
        assert_eq!(evidence.fixtures.len(), 1);
        assert!(evidence.fixtures[0].exact_current_inputs && !evidence.fixtures[0].review_verified);
        assert!(j::preparation_evidence(store.connection(), 1, chat, &draft).is_err());
        assert!(j::preparation_evidence(store.connection(), 0, chat + 1, &draft).is_err());
        assert!(blocks_draft(store.connection(), 0, draft.id, false).unwrap());
        assert!(!blocks_draft(store.connection(), 0, other.id, false).unwrap());
        assert_eq!(
            history(store.connection(), 0).unwrap()[0].link,
            m.draft_link
        );
        store.cancel_job(0, &other).unwrap();
        let other = j::current_draft(store.connection(), 0, other.id).unwrap();
        assert!(j::recovery(store.connection(), 0, &other).is_ok());
        store
            .change_job_fields(
                0,
                &draft,
                A::Add {
                    key: "Changed after review".into(),
                    required: false,
                },
            )
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| approve(tx, id, &m, "review", None))
                .is_err()
        );
        let draft = j::current_draft(store.connection(), 0, draft.id).unwrap();
        assert!(
            !j::preparation_evidence(store.connection(), 0, chat, &draft)
                .unwrap()
                .fixtures[0]
                .exact_current_inputs
        );
        store.cancel_job(0, &draft).unwrap();
        let draft = j::current_draft(store.connection(), 0, draft.id).unwrap();
        assert!(j::recovery(store.connection(), 0, &draft).is_err());
        assert!(
            j::removal(
                store.connection(),
                0,
                j::RemovalKind::CancelledDraft(draft.id)
            )
            .is_err()
        );
        assert!(
            j::removal(
                store.connection(),
                0,
                j::RemovalKind::CancelledDraft(other.id)
            )
            .is_ok()
        );
        // Legacy unlinked record blocks unrelated draft recovery too.
        let mut unlinked = legacy_parsed;
        unlinked.session_sha256 = library::digest("b".repeat(64).as_bytes());
        unlinked.answers.get_mut("cover_letter").unwrap().value = "Different synthetic test".into();
        store
            .intelligence_write(|tx| propose(tx, &unlinked))
            .unwrap();
        assert!(j::recovery(store.connection(), 0, &other).is_err());
    }
    fn linked_evidence_setup() -> (Store, i64, job_store::Draft, Manifest, i64) {
        use crate::{
            job_store::{self as j, FieldAction as A},
            runs::{self, Decision, Execution, Operation},
        };
        let (mut store, chat) = setup();
        let candidate = store.job_snapshot(0).unwrap().candidate.unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap();
        let url = crate::records::Source::command("lever demo").unwrap().url;
        let run = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, Operation::FetchWebsite, &url, None)
            })
            .unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        let Execution::Tool {
            run,
            claim: source_claim,
        } = store.execute_run().unwrap()
        else {
            panic!("expected local synthetic claim")
        };
        let data = json!([{"id":"a","text":"Synthetic A","categories":{},"hostedUrl":"https://example.com/a"},{"id":"b","text":"Synthetic B","categories":{},"hostedUrl":"https://example.com/b"}]);
        let result = format!(
            "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{}",
            run.payload, data
        );
        store
            .finish_run(run.id, &source_claim, &Ok(result), false)
            .unwrap();
        let done = store.runs().unwrap().remove(0);
        store.save_source(0, &done).unwrap();
        let sources = store.source_records(0).unwrap();
        for source in &sources {
            store
                .prepare_job(0, source, candidate.id, resume.id)
                .unwrap();
        }
        let draft = store.job_snapshot(0).unwrap().drafts[0].clone();
        assert!(draft_link(store.connection(), 0, &draft).is_err());
        store
            .change_job_fields(
                0,
                &draft,
                A::Add {
                    key: "Fixture note".into(),
                    required: false,
                },
            )
            .unwrap();
        let draft = j::current_draft(store.connection(), 0, draft.id).unwrap();
        store.change_job_fields(0, &draft, A::Review).unwrap();
        let draft = j::current_draft(store.connection(), 0, draft.id).unwrap();
        let _other = store
            .job_snapshot(0)
            .unwrap()
            .drafts
            .into_iter()
            .find(|d| d.id != draft.id)
            .unwrap();
        let mut m = store
            .intelligence_write(|tx| prepare(tx, 0, chat, &fake_detection(), answers()))
            .unwrap();
        let legacy = serde_json::to_string(&m).unwrap();
        assert!(!legacy.contains("draft_link"));
        let legacy_parsed: Manifest = serde_json::from_str(&legacy).unwrap();
        assert_eq!(legacy_parsed.digest(), m.digest());
        store
            .intelligence_write(|tx| bind_draft(tx, &mut m, &draft))
            .unwrap();
        assert_eq!(
            m.draft_link.as_ref().unwrap().field_revision,
            draft.field_review.revision
        );
        let id = store.intelligence_write(|tx| propose(tx, &m)).unwrap();
        let evidence = j::preparation_evidence(store.connection(), 0, chat, &draft).unwrap();
        assert!(
            evidence.source_current
                && evidence.resume_current
                && evidence.candidate_current
                && evidence.reviewed
        );
        assert_eq!(evidence.fixtures.len(), 1);
        assert!(evidence.fixtures[0].exact_current_inputs && !evidence.fixtures[0].review_verified);
        assert!(j::preparation_evidence(store.connection(), 1, chat, &draft).is_err());
        assert!(j::preparation_evidence(store.connection(), 0, chat + 1, &draft).is_err());

        (store, chat, draft, m, id)
    }
    #[test]
    fn linked_evidence_validates_stored_proof_and_unknown() {
        use crate::job_store as j;
        let (mut store, chat, draft, m, id) = linked_evidence_setup();
        store
            .intelligence_write(|tx| approve(tx, id, &m, "review", None))
            .unwrap();
        let (rid, _) = store
            .intelligence_write(|tx| claim(tx, id, &m, &"a".repeat(64), "review"))
            .unwrap();
        let v = json!({"manifest":m.digest(),"outbound_bytes_verified":true,"external_submission":false,"fields":m.fields(),"original":{"name":m.name,"bytes":m.original_size,"sha256":m.original_sha256},"review":"b".repeat(64),"receipt":{"request":rid,"agent":0,"action":"review","fixture_only":true,"status":"completed","id":"c".repeat(32)}});
        store
            .intelligence_write(|tx| finish(tx, id, &m, &rid, "review", &v))
            .unwrap();
        let ev = j::preparation_evidence(store.connection(), 0, chat, &draft).unwrap();
        assert!(
            ev.fixtures[0].review_verified
                && !ev.fixtures[0].submit_verified
                && !ev.fixtures[0].unknown
        );
        store
            .intelligence_write(|tx| approve(tx, id, &m, "submit", Some(&"b".repeat(64))))
            .unwrap();
        let (_rid, _) = store
            .intelligence_write(|tx| claim(tx, id, &m, &"a".repeat(64), "submit"))
            .unwrap();
        store.intelligence_write(|tx| quarantine(tx, 0)).unwrap();
        let ev = j::preparation_evidence(store.connection(), 0, chat, &draft).unwrap();
        assert!(
            ev.fixtures[0].review_verified
                && ev.fixtures[0].unknown
                && !ev.fixtures[0].submit_verified
        );
        store
            .connection()
            .execute(
                "UPDATE local_ats_actions SET receipt='{}' WHERE transfer=? AND action='review'",
                [id],
            )
            .unwrap();
        assert!(j::preparation_evidence(store.connection(), 0, chat, &draft).is_err());
    }
    #[test]
    fn linked_successful_submit_integrity() {
        linked_submission_integrity(false);
    }
    #[test]
    fn linked_receipt_only_reconciliation_integrity() {
        linked_submission_integrity(true);
    }
    fn linked_submission_integrity(recover: bool) {
        // All evidence is synthetic local data. No HTTP, credentials or provider calls.
        let (mut store, chat, draft, m, id) = linked_evidence_setup();
        let session = "a".repeat(64);
        let token = "b".repeat(64);
        store
            .intelligence_write(|tx| approve(tx, id, &m, "review", None))
            .unwrap();
        let (review_rid, _) = store
            .intelligence_write(|tx| claim(tx, id, &m, &session, "review"))
            .unwrap();
        let reviewed = json!({"manifest":m.digest(),"outbound_bytes_verified":true,"external_submission":false,"fields":m.fields(),"original":{"name":m.name,"bytes":m.original_size,"sha256":m.original_sha256},"review":token,"receipt":{"request":review_rid,"agent":0,"action":"review","fixture_only":true,"status":"completed","id":"c".repeat(32)}});
        let mut bad_review = reviewed.clone();
        bad_review["review"] = json!("malformed");
        assert!(
            store
                .intelligence_write(|tx| finish(tx, id, &m, &review_rid, "review", &bad_review))
                .is_err()
        );
        store
            .intelligence_write(|tx| finish(tx, id, &m, &review_rid, "review", &reviewed))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &session, "submit"))
                .is_err()
        );
        // Lead review: exact completed review proof must fence authorization and
        // durable claim, not only post-dispatch completion.
        let altered = "e".repeat(64);
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET review=? WHERE id=?",
                params![altered, id],
            )
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| approve(tx, id, &m, "submit", Some(&altered)))
                .is_err()
        );
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET review=? WHERE id=?",
                params![token, id],
            )
            .unwrap();
        store
            .intelligence_write(|tx| approve(tx, id, &m, "submit", Some(&token)))
            .unwrap();
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET review=? WHERE id=?",
                params![altered, id],
            )
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &session, "submit"))
                .is_err()
        );
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET review=? WHERE id=?",
                params![token, id],
            )
            .unwrap();
        let (submit_rid, body) = store
            .intelligence_write(|tx| claim(tx, id, &m, &session, "submit"))
            .unwrap();
        assert_eq!(body["review"], token);
        let recovery_rid = "d".repeat(32);
        let rid = if recover { &recovery_rid } else { &submit_rid };
        let action = if recover { "reconcile" } else { "submit" };
        let proof = json!({"manifest":m.digest(),"fixture_only":true,"submission_verified":true,"site_receipt":{"receipt_id":"ATS-TEST-20261212010203-ABCDEF","job":"Senior Software Engineer (Test Job)","fields":m.fields(),"resume":{"filename":m.name,"bytes":m.original_size,"sha256":m.original_sha256}},"receipt":{"request":rid,"agent":0,"action":action,"fixture_only":true,"status":"completed","id":"e".repeat(32)}});
        if recover {
            assert!(
                store
                    .intelligence_write(|tx| reconcile(tx, id, &m, rid, &proof))
                    .is_err()
            );
            store.intelligence_write(|tx| quarantine(tx, 0)).unwrap();
            let ev = draft_evidence(store.connection(), 0, &draft)
                .unwrap()
                .0
                .remove(0);
            assert!(ev.review_verified && ev.unknown && !ev.submit_verified);
            assert!(
                store
                    .intelligence_write(|tx| finish(tx, id, &m, &submit_rid, "submit", &proof))
                    .is_err()
            );
        }
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &session, "submit"))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| approve(tx, id, &m, "submit", Some(&token)))
                .is_err()
        );
        let complete = |store: &mut Store, value: &Value| {
            store.intelligence_write(|tx| {
                if recover {
                    reconcile(tx, id, &m, rid, value)
                } else {
                    finish(tx, id, &m, rid, "submit", value)
                }
            })
        };
        // Parent review must match the exact completed review, at completion too.
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET review=? WHERE id=?",
                params!["f".repeat(64), id],
            )
            .unwrap();
        assert!(complete(&mut store, &proof).is_err());
        assert!(draft_evidence(store.connection(), 0, &draft).is_err());
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET review=? WHERE id=?",
                params![token, id],
            )
            .unwrap();
        for pointer in [
            "/manifest",
            "/site_receipt/receipt_id",
            "/site_receipt/fields/email",
            "/site_receipt/resume/sha256",
            "/site_receipt/resume/bytes",
            "/receipt/request",
            "/receipt/action",
            "/receipt/agent",
            "/fixture_only",
            "/submission_verified",
        ] {
            let mut bad = proof.clone();
            *bad.pointer_mut(pointer).unwrap() = json!("tampered");
            assert!(complete(&mut store, &bad).is_err(), "{pointer}");
        }
        let mut injected = proof.clone();
        injected["_local_reconciliation"] = json!({"request":rid,"submit_request":submit_rid});
        assert!(complete(&mut store, &injected).is_err());
        complete(&mut store, &proof).unwrap();
        let ev =
            crate::job_store::preparation_evidence(store.connection(), 0, chat, &draft).unwrap();
        assert!(
            ev.fixtures[0].exact_current_inputs
                && ev.fixtures[0].review_verified
                && ev.fixtures[0].submit_verified
                && !ev.fixtures[0].unknown
        );
        assert!(complete(&mut store, &proof).is_err());
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &session, "submit"))
                .is_err()
        );
        let count: i64 = store
            .connection()
            .query_row(
                "SELECT count(*) FROM local_ats_actions WHERE transfer=?",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        // A completed fixture exercise never marks the local preparation submitted.
        assert_eq!(
            crate::job_store::current_draft(store.connection(), 0, draft.id).unwrap(),
            draft
        );
        let raw: String = store
            .connection()
            .query_row(
                "SELECT receipt FROM local_ats_transfers WHERE id=?",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        let retained: Value = serde_json::from_str(&raw).unwrap();
        if recover {
            assert_eq!(
                retained["_local_reconciliation"],
                json!({"submit_request":submit_rid,"request":rid})
            );
        }
        // Tamper both receipt copies so equality alone cannot mask malformed proof.
        for pointer in [
            "/site_receipt/resume/sha256",
            "/receipt/request",
            "/receipt/action",
            "/manifest",
        ] {
            let mut bad = retained.clone();
            *bad.pointer_mut(pointer).unwrap() = json!("tampered");
            let bad = serde_json::to_string(&bad).unwrap();
            store
                .connection()
                .execute(
                    "UPDATE local_ats_actions SET receipt=? WHERE transfer=? AND action='submit'",
                    params![bad, id],
                )
                .unwrap();
            store
                .connection()
                .execute(
                    "UPDATE local_ats_transfers SET receipt=? WHERE id=?",
                    params![bad, id],
                )
                .unwrap();
            assert!(
                draft_evidence(store.connection(), 0, &draft).is_err(),
                "{pointer}"
            );
        }
        if recover {
            for pointer in [
                "/_local_reconciliation/submit_request",
                "/_local_reconciliation/request",
                "/receipt/request",
            ] {
                let mut bad = retained.clone();
                *bad.pointer_mut(pointer).unwrap() = json!("f".repeat(32));
                let bad = serde_json::to_string(&bad).unwrap();
                store.connection().execute("UPDATE local_ats_actions SET receipt=? WHERE transfer=? AND action='submit'", params![bad,id]).unwrap();
                store
                    .connection()
                    .execute(
                        "UPDATE local_ats_transfers SET receipt=? WHERE id=?",
                        params![bad, id],
                    )
                    .unwrap();
                assert!(
                    draft_evidence(store.connection(), 0, &draft).is_err(),
                    "{pointer}"
                );
            }
            // Legacy recovery receipts remain inspectable, but lack this binding.
            let legacy = serde_json::to_string(&proof).unwrap();
            store
                .connection()
                .execute(
                    "UPDATE local_ats_actions SET receipt=? WHERE transfer=? AND action='submit'",
                    params![legacy, id],
                )
                .unwrap();
            store
                .connection()
                .execute(
                    "UPDATE local_ats_transfers SET receipt=? WHERE id=?",
                    params![legacy, id],
                )
                .unwrap();
            assert!(draft_evidence(store.connection(), 0, &draft).unwrap().0[0].submit_verified);
        }
        store
            .connection()
            .execute(
                "UPDATE local_ats_actions SET receipt=? WHERE transfer=? AND action='submit'",
                params![raw, id],
            )
            .unwrap();
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET receipt=? WHERE id=?",
                params![raw, id],
            )
            .unwrap();
        for action in ["review", "submit"] {
            for state in ["claimed", "unknown"] {
                store
                    .connection()
                    .execute(
                        "UPDATE local_ats_actions SET status=? WHERE transfer=? AND action=?",
                        params![state, id, action],
                    )
                    .unwrap();
                assert!(draft_evidence(store.connection(), 0, &draft).is_err());
            }
            store
                .connection()
                .execute(
                    "UPDATE local_ats_actions SET status='completed' WHERE transfer=? AND action=?",
                    params![id, action],
                )
                .unwrap();
        }
        for status in [
            "proposed",
            "review_approved",
            "review_claimed",
            "reviewed",
            "submit_approved",
            "submit_claimed",
            "unknown",
            "cancelled",
        ] {
            store
                .connection()
                .execute(
                    "UPDATE local_ats_transfers SET status=? WHERE id=?",
                    params![status, id],
                )
                .unwrap();
            assert!(
                draft_evidence(store.connection(), 0, &draft).is_err(),
                "{status}"
            );
        }
        store
            .connection()
            .execute(
                "UPDATE local_ats_transfers SET status='submitted',review=NULL WHERE id=?",
                [id],
            )
            .unwrap();
        assert!(draft_evidence(store.connection(), 0, &draft).is_err());
    }
    #[test]
    fn exact_approvals_claims_pause_and_unknown_are_durable_fences() {
        let (mut store, chat) = setup();
        let m = store
            .intelligence_write(|tx| prepare(tx, 0, chat, &fake_detection(), answers()))
            .unwrap();
        let id = store.intelligence_write(|tx| propose(tx, &m)).unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &"a".repeat(64), "review"))
                .is_err()
        );
        store
            .intelligence_write(|tx| approve(tx, id, &m, "review", None))
            .unwrap();
        let pause = crate::dispatch_pause::get(store.connection()).unwrap();
        store.set_dispatch_pause(pause, true).unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &"a".repeat(64), "review"))
                .is_err()
        );
        let pause = crate::dispatch_pause::get(store.connection()).unwrap();
        store.set_dispatch_pause(pause, false).unwrap();
        let (_rid, _body) = store
            .intelligence_write(|tx| claim(tx, id, &m, &"a".repeat(64), "review"))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &"a".repeat(64), "review"))
                .is_err()
        );
        store.intelligence_write(|tx| quarantine(tx, 0)).unwrap();
        assert!(
            store
                .intelligence_write(|tx| approve(tx, id, &m, "review", None))
                .is_err()
        );
        let mut replacement = m.clone();
        replacement.session_sha256 = library::digest("b".repeat(64).as_bytes());
        assert!(
            store
                .intelligence_write(|tx| propose(tx, &replacement))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| claim(tx, id, &m, &"a".repeat(64), "submit"))
                .is_err()
        );
    }
    #[test]
    fn verified_close_retires_only_an_unsubmitted_intent() {
        let (mut store, chat) = setup();
        let m = store
            .intelligence_write(|tx| prepare(tx, 0, chat, &fake_detection(), answers()))
            .unwrap();
        let id = store.intelligence_write(|tx| propose(tx, &m)).unwrap();
        let rid = "c".repeat(32);
        let proof = json!({"closed":true,"receipt":{"request":rid,"agent":0,"action":"close","fixture_only":true,"status":"completed","id":"d".repeat(32)}});
        assert!(
            store
                .intelligence_write(|tx| cancel_closed(tx, id, &m, &"0".repeat(32), &proof))
                .is_err()
        );
        store
            .intelligence_write(|tx| cancel_closed(tx, id, &m, &rid, &proof))
            .unwrap();
        let mut next = m.clone();
        next.session_sha256 = library::digest("b".repeat(64).as_bytes());
        let second = store.intelligence_write(|tx| propose(tx, &next)).unwrap();
        assert_ne!(second, id);
        assert_eq!(history(store.connection(), 0).unwrap().len(), 2);
    }
    /// Explicitly opted-in test against ONLY the owner-authorized local Docker fixture.
    #[test]
    #[ignore = "Requires foreground local bridge and explicit local-fixture acceptance authorization"]
    fn actual_local_fixture_original_bytes_and_separate_approvals() {
        assert_eq!(std::env::var("TARA_ACCEPT_LOCAL_ATS").as_deref(), Ok("1"));
        let port = std::env::var("TARA_ACCEPT_LOCAL_ATS_PORT")
            .unwrap_or_else(|_| "18767".into())
            .parse::<u16>()
            .unwrap();
        assert!(port >= 1024);
        let key = native_session_auth::load(std::path::Path::new(
            &std::env::var_os("TARA_NATIVE_AUTH_FILE").unwrap(),
        ))
        .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async{
            let (mut store,chat)=setup();let d=request(&key,port,&native_session_auth::nonce().unwrap(),&json!({"action":"detect","agent":0})).await.expect("authenticated local detection");
            let session=d["session"].as_str().unwrap();
            let m=store.intelligence_write(|tx|prepare(tx,0,chat,&d,answers())).unwrap();
            let id=store.intelligence_write(|tx|propose(tx,&m)).unwrap();
            store.intelligence_write(|tx|approve(tx,id,&m,"review",None)).unwrap();
            let (rid,body)=store.intelligence_write(|tx|claim(tx,id,&m,session,"review")).unwrap();
            let reviewed=request(&key,port,&rid,&body).await.expect("verified original-byte review transfer");
            store.intelligence_write(|tx|finish(tx,id,&m,&rid,"review",&reviewed)).unwrap();
            assert!(store.intelligence_write(|tx|claim(tx,id,&m,session,"submit")).is_err());
            store.intelligence_write(|tx|approve(tx,id,&m,"submit",reviewed["review"].as_str())).unwrap();
            let (rid,body)=store.intelligence_write(|tx|claim(tx,id,&m,session,"submit")).unwrap();
            let submitted=request(&key,port,&rid,&body).await.expect("verified fixture confirmation");
            println!("LOCAL_FIXTURE_SITE_CONFIRMATION {}",submitted["site_receipt"]["receipt_id"]);
            // Simulate a lost caller completion: quarantine the committed claim, then use an
            // explicit receipt-only reconciliation. No second POST /submit is permitted.
            store.intelligence_write(|tx|quarantine(tx,0)).unwrap();
            assert!(store.intelligence_write(|tx|claim(tx,id,&m,session,"submit")).is_err());
            let recovery_id=native_session_auth::nonce().unwrap();
            let recovery=request(&key,port,&recovery_id,&json!({"action":"reconcile","agent":0,"session":session,"manifest":m.digest()})).await.unwrap();
            let mut tampered=recovery.clone();tampered["site_receipt"]["resume"]["sha256"]=json!("0".repeat(64));
            assert!(store.intelligence_write(|tx|reconcile(tx,id,&m,&recovery_id,&tampered)).is_err());
            store.intelligence_write(|tx|reconcile(tx,id,&m,&recovery_id,&recovery)).unwrap();
            assert_eq!(request(&key,port,&rid,&body).await.unwrap(),submitted);
            assert!(store.intelligence_write(|tx|claim(tx,id,&m,session,"submit")).is_err());
            println!("LOCAL_FIXTURE_EVIDENCE {}",json!({"receipt_id":submitted["site_receipt"]["receipt_id"],"original_sha256":m.original_sha256,"bytes":m.original_size,"separate_approvals":true,"duplicate_replayed":false,"unknown_reconciled_by_exact_receipt":true}));
            request(&key,port,&native_session_auth::nonce().unwrap(),&json!({"action":"close","agent":0,"session":session})).await.unwrap();
        });
    }
}

/// Bounded owner-only recovery inventory. No session handles/authentication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub id: i64,
    pub status: String,
    pub name: String,
    pub link: Option<DraftLink>,
}
pub fn history(c: &Connection, owner: i64) -> rusqlite::Result<Vec<History>> {
    Ok(transfer_rows(c, owner)?
        .into_iter()
        .map(|(id, status, m)| History {
            id,
            status,
            name: m.name,
            link: m.draft_link,
        })
        .collect())
}

/// Sanitized historical local evidence. No session, answer values, or raw receipts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftEvidence {
    pub id: i64,
    pub status: String,
    pub field_revision: i64,
    pub candidate: i64,
    pub resume: i64,
    pub exact_current_inputs: bool,
    pub review_verified: bool,
    pub submit_verified: bool,
    pub unknown: bool,
}
pub fn draft_evidence(
    c: &Connection,
    owner: i64,
    d: &job_store::Draft,
) -> rusqlite::Result<(Vec<DraftEvidence>, usize)> {
    if d.bot != owner || job_store::current_draft(c, owner, d.id)? != *d {
        return Err(invalid());
    }
    let mut out = vec![];
    let mut unlinked = 0;
    for (id, status, m) in transfer_rows(c, owner)? {
        let Some(l) = m.draft_link.as_ref() else {
            unlinked += 1;
            continue;
        };
        if l.draft != d.id {
            continue;
        }
        let mut q=c.prepare("SELECT action,request,status,receipt FROM local_ats_actions WHERE transfer=? ORDER BY action LIMIT 3")?;
        let rows = q
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if rows.len() > 2 {
            return Err(invalid());
        }
        let mut reviewed = false;
        let mut submitted = false;
        let mut unknown = false;
        let mut review_state = None;
        let mut submit_state = None;
        let mut review_token = None;
        let mut latest = None;
        for (action, rid, state, receipt) in &rows {
            if !hex(rid, 32) {
                return Err(invalid());
            }
            match action.as_str() {
                "review" => review_state = Some(state.as_str()),
                "submit" => submit_state = Some(state.as_str()),
                _ => return Err(invalid()),
            }
            match state.as_str() {
                "claimed" | "unknown" => {
                    if receipt.is_some() {
                        return Err(invalid());
                    }
                    unknown = true;
                }
                "completed" => {
                    let raw = receipt
                        .as_ref()
                        .filter(|v| v.len() <= 32768)
                        .ok_or_else(invalid)?;
                    let v: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
                    if v["manifest"] != m.digest() {
                        return Err(invalid());
                    }
                    if action == "review" {
                        verify_transport(&v, rid, "review", owner).map_err(|_| invalid())?;
                        review_token = Some(review_proof(&m, &v)?.to_owned());
                        reviewed = true;
                    } else {
                        if v["receipt"]["action"] == "reconcile" {
                            let r = v["receipt"]["request"]
                                .as_str()
                                .filter(|s| hex(s, 32))
                                .ok_or_else(invalid)?;
                            verify_transport(&v, r, "reconcile", owner).map_err(|_| invalid())?;
                            // Older receipts retained only the transport request itself;
                            // they have no separately retained reconciliation binding.
                            // New local metadata checks consistency, not authenticity of
                            // a database that an attacker can rewrite in its entirety.
                            if let Some(binding) = v.get("_local_reconciliation") {
                                if *binding != json!({"submit_request":rid,"request":r}) {
                                    return Err(invalid());
                                }
                            }
                        } else {
                            verify_transport(&v, rid, "submit", owner).map_err(|_| invalid())?;
                            if v.get("_local_reconciliation").is_some() {
                                return Err(invalid());
                            }
                        }
                        submission_proof(&m, &v)?;
                        submitted = true;
                    }
                    latest = Some(raw.clone());
                }
                _ => return Err(invalid()),
            }
        }
        let valid = match status.as_str() {
            "proposed" | "review_approved" => rows.is_empty(),
            "review_claimed" => review_state == Some("claimed") && submit_state.is_none(),
            "reviewed" | "submit_approved" => reviewed && submit_state.is_none(),
            "submit_claimed" => reviewed && submit_state == Some("claimed"),
            "submitted" => reviewed && submitted,
            "unknown" => {
                (review_state == Some("unknown") && submit_state.is_none())
                    || (reviewed && submit_state == Some("unknown"))
            }
            "cancelled" => submit_state.is_none() && (review_state.is_none() || reviewed),
            _ => false,
        };
        let (stored, token): (Option<String>, Option<String>) = c.query_row(
            "SELECT receipt,review FROM local_ats_transfers WHERE id=? AND owner=?",
            params![id, owner],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if !valid || stored != latest || token != review_token {
            return Err(invalid());
        }
        out.push(DraftEvidence {
            id,
            status,
            field_revision: l.field_revision,
            candidate: m.candidate,
            resume: m.resume,
            exact_current_inputs: l.source_record == d.record_id
                && l.source_run == d.source_run
                && l.field_revision == d.field_review.revision
                && l.fields_sha256 == job_store::field_digest(d)
                && m.candidate == d.candidate_version
                && m.resume == d.resume_version,
            review_verified: reviewed,
            submit_verified: submitted,
            unknown,
        });
    }
    Ok((out, unlinked))
}
