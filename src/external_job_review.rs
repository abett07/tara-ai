//! Owner-authored employer handoff preparation only. No external I/O,
//! consent to transfer, browser dispatch, or submitted status.
use crate::{app::State, job_store as j, jobs, library, records};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS external_job_reviews(id INTEGER PRIMARY KEY AUTOINCREMENT,owner INTEGER NOT NULL,draft_id INTEGER NOT NULL REFERENCES job_application_drafts(id),employer TEXT NOT NULL,digest TEXT NOT NULL CHECK(length(digest)=64),reviewed_at INTEGER NOT NULL, UNIQUE(owner,draft_id,digest));")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub draft: j::Draft,
    pub employer: String,
    pub original: library::OriginalInfo,
    pub digest: String,
    pause_revision: i64,
    expires: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub id: i64,
    pub draft: i64,
    pub employer: String,
    pub digest: String,
    pub reviewed_at: u64,
}
fn text_valid(s: &str, max: usize) -> bool {
    !s.is_empty()&&s.trim()==s&&s.len()<=max&&!s.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn digest(d: &j::Draft, employer: &str, original: &library::OriginalInfo, revision: i64) -> String {
    let fields=d.field_review.fields.iter().map(|f|serde_json::json!({"key":f.key,"required":f.required,"answer":f.answer,"confirmed":f.confirmed})).collect::<Vec<_>>();
    library::digest(serde_json::json!({"purpose":"external-handoff-preparation-only-v1","owner":d.bot,"draft":d.id,"record":d.record_id,"source":d.source_run,"candidate":d.candidate_version,"resume":d.resume_version,"board":d.board,"title":d.title,"destination":d.destination,"employer_owner_asserted":employer,"fields_revision":d.field_review.revision,"fields":fields,"filename":original.name,"size":original.size,"sha256":original.sha256,"pause_revision":revision}).to_string().as_bytes())
}
fn preview(
    c: &Connection,
    owner: i64,
    expected: &j::Draft,
    employer: &str,
    expires: u64,
) -> rusqlite::Result<Preview> {
    let pause = crate::dispatch_pause::get(c)?;
    let snap = j::snapshot(c, owner)?;
    if pause.paused
        || owner != expected.bot
        || owner < 0
        || !text_valid(employer, 200)
        || !snap.drafts.contains(expected)
        || expected.status != jobs::Status::Queued
        || !expected.field_review.reviewed
        || !expected.field_review.ready()
        || !j::pinned_inputs_match(
            expected,
            snap.candidate.as_ref(),
            snap.resume.as_ref(),
            &records::list(c, owner)?,
        )
    {
        return Err(invalid());
    }
    // An employer name is explicitly supplied by the owner, not inferred
    // from an ATS board identifier. Exact saved HTTPS URL is inert here.
    let url = crate::tools::website(&expected.destination).ok_or_else(invalid)?;
    if url.port_or_known_default() != Some(443)
        || url.fragment().is_some()
        || !url
            .host_str()
            .is_some_and(|h| h.contains('.') && h.parse::<std::net::IpAddr>().is_err())
    {
        return Err(invalid());
    }
    let resume = snap.resume.ok_or_else(invalid)?;
    let (original, _) = library::original(c, owner, resume.library_id)?.ok_or_else(invalid)?;
    if !text_valid(&original.name, 240)
        || !expected.field_review.fields.iter().all(|f| {
            text_valid(&f.key, 200) && f.answer.as_ref().is_none_or(|a| text_valid(a, 2048))
        })
    {
        return Err(invalid());
    }
    let now = crate::runs::unix_now();
    if expires <= now || expires > now + 300 {
        return Err(invalid());
    }
    Ok(Preview {
        draft: expected.clone(),
        employer: employer.into(),
        digest: digest(expected, employer, &original, pause.revision),
        original,
        pause_revision: pause.revision,
        expires,
    })
}
fn save(tx: &Transaction<'_>, owner: i64, r: &Preview) -> rusqlite::Result<i64> {
    if preview(tx, owner, &r.draft, &r.employer, r.expires)? != *r {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM external_job_reviews WHERE owner=? AND draft_id=?",
        params![owner, r.draft.id],
        |r| r.get(0),
    )?;
    if count >= 10 {
        return Err(invalid());
    }
    tx.execute("INSERT INTO external_job_reviews(owner,draft_id,employer,digest,reviewed_at) VALUES(?,?,?,?,?)",params![owner,r.draft.id,r.employer,r.digest,crate::runs::unix_now()])?;
    Ok(tx.last_insert_rowid())
}
fn list(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Saved>> {
    let mut q=c.prepare("SELECT id,draft_id,employer,digest,reviewed_at FROM external_job_reviews WHERE owner=? ORDER BY id DESC LIMIT 100")?;
    q.query_map([owner], |r| {
        Ok(Saved {
            id: r.get(0)?,
            draft: r.get(1)?,
            employer: r.get(2)?,
            digest: r.get(3)?,
            reviewed_at: r.get(4)?,
        })
    })?
    .collect()
}
#[derive(Default)]
pub struct Panel {
    detached: TextEdit,
    pub edit: Option<(i64, i64, TextEdit)>,
    pub preview: Option<Preview>,
    pub saved: Vec<Saved>,
    pub notice: String,
}
impl State {
    pub fn refresh_external_job_reviews(&mut self) {
        self.external_job_review.edit = None;
        self.external_job_review.preview = None;
        self.external_job_review.saved = self
            .store
            .as_ref()
            .and_then(|s| list(s.connection(), self.active_bot_id()).ok())
            .unwrap_or_default();
    }
    pub fn begin_external_job_review(&mut self, d: &j::Draft) {
        if !self.job_write_ready(d.bot)
            || self.dispatch_is_paused()
            || !self.job_data.drafts.contains(d)
        {
            return;
        }
        self.external_job_review.preview = None;
        self.external_job_review.notice.clear();
        self.external_job_review.edit = Some((d.bot, d.id, TextEdit::default()));
    }
    pub fn external_employer_input(&mut self) -> &mut TextEdit {
        self.external_job_review.preview = None;
        if let Some((_, _, e)) = &mut self.external_job_review.edit {
            e
        } else {
            &mut self.external_job_review.detached
        }
    }
    pub fn preview_external_job(&mut self, d: &j::Draft) {
        if !self.job_write_ready(d.bot) {
            return;
        }
        self.external_job_review.preview = None;
        let Some((owner, id, name)) = &self.external_job_review.edit else {
            return;
        };
        if *owner != d.bot || *id != d.id {
            return;
        }
        self.external_job_review.preview = self.store.as_ref().and_then(|s| {
            preview(
                s.connection(),
                *owner,
                d,
                name.text.trim(),
                crate::runs::unix_now() + 300,
            )
            .ok()
        });
        self.external_job_review.notice=if self.external_job_review.preview.is_some(){"Review the exact employer, listing, original resume and manual answers. No information has been sent."}else{"Current reviewed manual answers, pinned candidate and original PDF/DOCX resume are required, with an explicit employer."}.into();
    }
    pub fn save_external_job_review(&mut self) {
        let Some(r) = self.external_job_review.preview.take() else {
            return;
        };
        if !self.job_write_ready(r.draft.bot) {
            return;
        }
        let result = self
            .store
            .as_mut()
            .ok_or_else(invalid)
            .and_then(|s| s.intelligence_write(|tx| save(tx, r.draft.bot, &r)));
        self.refresh_external_job_reviews();
        self.external_job_review.notice = match result {
            Ok(id) => format!(
                "Local employer review #{id} saved. Not sent, not a transfer or submission approval."
            ),
            Err(_) => {
                "Review expired, changed, or was already saved. Prepare a fresh review.".into()
            }
        };
    }
}
pub fn card(s: &State, k: &rune_kit::Kit, d: &j::Draft) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut out=col().gap(6.).child(text("External application preparation · no dispatch").font(k.ty.ui_medium).wrap_anywhere())
        .child(text("Verify the employer on the original listing yourself. Review saved manual answers and original resume. Real browser submission remains disabled.").font(k.ty.small).wrap_anywhere())
        .child(Button::new("Review a specific employer").variant(ButtonVariant::Outline).on_press({let snap=d.clone();move|s:&mut State|s.begin_external_job_review(&snap)}).build(k).key(format!("external-employer-{}",d.id)));
    if let Some((owner, id, name)) = &s.external_job_review.edit {
        if *owner == s.active_bot_id() && *id == d.id {
            out = out
                .child(
                    TextInput::new(name)
                        .label("Employer you verified")
                        .placeholder("Exact employer name")
                        .width(None)
                        .on_edit(State::external_employer_input)
                        .height(crate::theme::TOUCH_TARGET)
                        .build(k)
                        .key(format!("external-employer-input-{}", d.id)),
                )
                .child(
                    Button::new("Preview local application handoff")
                        .variant(ButtonVariant::Outline)
                        .on_press({
                            let snap = d.clone();
                            move |s: &mut State| s.preview_external_job(&snap)
                        })
                        .build(k)
                        .key(format!("external-employer-preview-{}", d.id)),
                )
                .child(
                    text(&s.external_job_review.notice)
                        .font(k.ty.small)
                        .wrap_anywhere(),
                );
        }
    }
    if let Some(r) = s
        .external_job_review
        .preview
        .as_ref()
        .filter(|r| r.draft == *d && d.bot == s.active_bot_id())
    {
        out=out.child(text(format!("Owner-asserted employer: {}\nRole: {}\nSaved destination: {}\nCandidate v{} · resume v{} · field revision {}\n{} · {} bytes · SHA-256 {}\nReview valid for five minutes, local preparation only.",r.employer,d.title,d.destination,d.candidate_version,d.resume_version,d.field_review.revision,r.original.name,r.original.size,r.original.sha256)).font(k.ty.small).wrap_anywhere());
        for f in &d.field_review.fields {
            out = out.child(
                text(format!(
                    "{}: {}",
                    f.key,
                    f.answer.as_deref().unwrap_or("Optional · unanswered")
                ))
                .font(k.ty.small)
                .wrap_anywhere(),
            );
        }
        out = out.child(
            Button::new("Save this exact local review (not submission)")
                .on_press(State::save_external_job_review)
                .build(k)
                .key(format!("external-employer-save-{}", d.id)),
        );
    }
    for r in s
        .external_job_review
        .saved
        .iter()
        .filter(|r| r.draft == d.id && d.bot == s.active_bot_id())
        .take(3)
    {
        out = out.child(
            text(format!(
                "Past local review #{} · {} · digest {} · not submitted",
                r.id, r.employer, r.digest
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn employer_review_is_exact_owner_bound_local_only_and_stale_after_edit() {
        use crate::{job_store::FieldAction, runs::Operation, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-external-review-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let source = "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs";
        let body=serde_json::json!({"jobs":[{"id":17,"title":"Synthetic Engineer","location":{"name":"Remote"},"absolute_url":"https://example.invalid/job"}]}).to_string();
        let run = crate::ats_backend::tests::completed(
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
        store.save_candidate(None, facts).unwrap();
        let pdf = path.with_extension("pdf");
        std::fs::write(&pdf, include_bytes!("../assets/tools/resume-fixture.pdf")).unwrap();
        store
            .import_library(0, library::read(&pdf, false).unwrap())
            .unwrap();
        let lib = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, lib).unwrap();
        let snap = store.job_snapshot(0).unwrap();
        store
            .prepare_job(
                0,
                &record,
                snap.candidate.unwrap().id,
                snap.resume.unwrap().id,
            )
            .unwrap();
        let mut d = store.job_snapshot(0).unwrap().drafts.remove(0);
        assert!(
            preview(
                store.connection(),
                0,
                &d,
                "Synthetic employer",
                crate::runs::unix_now() + 300
            )
            .is_err()
        );
        for action in [
            FieldAction::Add {
                key: "Name".into(),
                required: true,
            },
            FieldAction::Answer {
                key: "Name".into(),
                answer: "Synthetic Candidate".into(),
            },
            FieldAction::Confirm { key: "Name".into() },
            FieldAction::Review,
        ] {
            store.change_job_fields(0, &d, action).unwrap();
            d = store.job_snapshot(0).unwrap().drafts.remove(0);
        }
        let r = preview(
            store.connection(),
            0,
            &d,
            "Synthetic employer",
            crate::runs::unix_now() + 300,
        )
        .unwrap();
        assert!(store.intelligence_write(|tx| save(tx, 1, &r)).is_err());
        assert!(preview(store.connection(), 0, &d, "", crate::runs::unix_now() + 300).is_err());
        let id = store.intelligence_write(|tx| save(tx, 0, &r)).unwrap();
        assert!(id > 0);
        assert!(store.intelligence_write(|tx| save(tx, 0, &r)).is_err());
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, true).unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, false).unwrap();
        assert!(store.intelligence_write(|tx| save(tx, 0, &r)).is_err());
        assert_eq!(list(store.connection(), 0).unwrap().len(), 1);
        assert!(list(store.connection(), 1).unwrap().is_empty());
        assert_eq!(
            store.job_snapshot(0).unwrap().drafts[0].status,
            jobs::Status::Queued
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(pdf).unwrap();
    }
}
