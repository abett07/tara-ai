//! Explicit comparison of selected saved job observations. No discovery/application.
use crate::{
    app::State,
    document_block_model::{BlockKind, Document, DocumentBlock},
    job_saved::{self, Visibility},
    job_store::{self, Candidate},
    records::{self, Record},
    structured_store::{self, Content},
    workspace::Section,
};
use rusqlite::{Connection, Transaction, params};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub record: Record,
    pub visibility: Visibility,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub records: Vec<Selected>,
    pub candidate: Candidate,
    pub content: Content,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_job_shortlist_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,candidate_version INTEGER NOT NULL,content_digest TEXT NOT NULL CHECK(length(content_digest)=64),sources TEXT NOT NULL CHECK(length(sources)<=8192));")
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    selected: &[Selected],
) -> rusqlite::Result<Review> {
    if !(2..=8).contains(&selected.len())||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let candidate = job_store::candidate(c)?.ok_or_else(invalid)?;
    let rows = records::list(c, bot)?;
    let visibility = job_saved::list(c, bot)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut blocks = vec![];
    let mut push = |text: String| {
        blocks.push(DocumentBlock {
            id: blocks.len() as i64 + 1,
            kind: BlockKind::Paragraph,
            text,
        })
    };
    push(format!(
        "Reviewed local shortlist · candidate revision #{}. Selected saved listing observations in user order, not verified current openings. Lexical skill overlap only; no qualification, eligibility, salary, availability or hiring probability inference. No application or employer contact. Candidate name/contact and full profile not copied.",
        candidate.id
    ));
    for s in selected {
        let r = &s.record;
        if r.bot != bot
            || !seen.insert(r.id)
            || !rows.contains(r)
            || s.visibility.hidden
            || visibility.get(&r.id).copied().unwrap_or_default() != s.visibility
        {
            return Err(invalid());
        }
        let m = crate::job_match::overlap(&r.title, r.description.as_deref(), &candidate.facts[2]);
        let basis = match (&r.description, r.description_excerpt) {
            (Some(_), true) => "Title and stored description excerpt",
            (Some(_), false) => "Title and stored description",
            _ => "Title only; description unknown",
        };
        let matched = m.map_or("Unknown (no usable listed skills)".into(), |m| {
            format!(
                "{}/{} listed skills: {}",
                m.matched.len(),
                m.total,
                if m.matched.is_empty() {
                    "None matched".into()
                } else {
                    m.matched.join(", ")
                }
            )
        });
        push(format!(
            "{} · record #{} · source run #{}\nLocation: {}\nBoard: {} / {}\nListing: {}\nSource: {}\nFetched: {} UTC · saved visibility revision {}\n{} · {}\nSalary, hiring eligibility, and present availability: Unknown",
            r.title,
            r.id,
            r.run,
            if r.location.is_empty() {
                "Unknown"
            } else {
                &r.location
            },
            r.adapter,
            r.board,
            r.url,
            r.source,
            r.fetched_at,
            s.visibility.revision,
            basis,
            matched
        ));
    }
    let content = Content::Document(Document {
        title: format!("Local job shortlist · candidate #{}", candidate.id),
        blocks,
    });
    content.validate().map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        records: selected.to_vec(),
        candidate,
        content,
    })
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, &r.records)? != *r {
        return Err(invalid());
    }
    structured_store::save(tx, bot, chat, None, &r.content)?;
    let id = tx.last_insert_rowid();
    let sources = r
        .records
        .iter()
        .map(|s| (s.record.id, s.record.run, s.visibility.revision))
        .collect::<Vec<_>>();
    tx.execute(
        "INSERT INTO local_job_shortlist_receipts VALUES(?,?,?,?,?,?)",
        params![
            id,
            bot,
            chat,
            r.candidate.id,
            crate::library::digest(r.content.encode().as_bytes()),
            serde_json::to_string(&sources).map_err(|_| invalid())?
        ],
    )?;
    Ok(id)
}
#[derive(Default)]
pub struct Panel {
    pub selected: Vec<Selected>,
    pub review: Option<(Review, Instant)>,
}
impl State {
    pub fn toggle_shortlist(&mut self, r: &Record, v: Visibility) {
        self.job_shortlist.review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Library)
            || self.library_media
            || self.current().archived
            || r.bot != self.active_bot_id()
            || v.hidden
            || !self.source_records.contains(r)
            || self.job_visibility.get(&r.id).copied().unwrap_or_default() != v
        {
            return;
        }
        if self
            .job_shortlist
            .selected
            .iter()
            .any(|s| s.record.id == r.id)
        {
            self.job_shortlist.selected.retain(|s| s.record.id != r.id);
        } else if self.job_shortlist.selected.len() < 8 {
            self.job_shortlist.selected.push(Selected {
                record: r.clone(),
                visibility: v,
            });
        }
    }
    pub fn review_shortlist(&mut self) {
        self.job_shortlist.review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Library)
            || self.library_media
            || self.current().archived
        {
            return;
        }
        match preview(self.store.as_ref().unwrap().connection(),self.active_bot_id(),self.current().id,&self.job_shortlist.selected){
            Ok(r)=>self.job_shortlist.review=Some((r,Instant::now()+Duration::from_secs(300))),
            Err(_)=>self.job_notice=Some("Select 2–8 current saved jobs and a saved candidate profile; stale selections must be removed and reselected.".into()),
        }
    }
    pub fn save_shortlist(&mut self) {
        let Some((r, until)) = self.job_shortlist.review.take() else {
            return;
        };
        if self.current().archived
            || self.current().id != r.chat
            || self.active_bot_id() != r.bot
            || self.job_shortlist.selected != r.records
            || Instant::now() >= until
            || !self.job_write_ready(r.bot)
        {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, r.bot, r.chat, &r))
            .is_ok();
        if ok {
            self.job_shortlist = Default::default();
            self.refresh_tables();
        }
        self.job_notice = Some(
            if ok {
                "Reviewed local shortlist saved in Spaces. No application created."
            } else {
                "Candidate, observation or saved status changed; review again."
            }
            .into(),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        runs::{self, Decision, Status},
        storage::Store,
    };
    #[test]
    fn shortlist_exact_candidate_observation_and_visibility_fences() {
        let path = std::env::temp_dir().join(format!(
            "tara-shortlist-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        s.draft_for(chat).replace_text("/jobs lever demo");
        assert!(s.send_draft());
        let run = s
            .runs
            .iter()
            .find(|r| r.status == Status::AwaitingApproval)
            .unwrap()
            .clone();
        s.decide_run(&run, Decision::Approve);
        let store = s.store.as_mut().unwrap();
        let runs::Execution::Tool { run, claim } = store.execute_run().unwrap() else {
            panic!("fixture claim")
        };
        let body = serde_json::json!([{"id":"a","text":"Rust Engineer","categories":{},"hostedUrl":"https://example.com/a"},{"id":"b","text":"Other Engineer","categories":{},"hostedUrl":"https://example.com/b"}]);
        store
            .finish_run(
                run.id,
                &claim,
                &Ok(format!(
                    "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{}",
                    run.payload, body
                )),
                false,
            )
            .unwrap();
        let done = runs::find(store.connection(), run.id).unwrap().unwrap();
        store.save_source(bot, &done).unwrap();
        let mut facts: [String; 8] = std::array::from_fn(|_| String::new());
        facts[0] = "Synthetic candidate".into();
        facts[1] = "synthetic@example.test".into();
        facts[2] = "Rust, SQL".into();
        store.save_candidate(None, facts.clone()).unwrap();
        s.open_library();
        for r in s.source_records.clone() {
            s.toggle_shortlist(&r, Visibility::default());
        }
        s.review_shortlist();
        let review = s.job_shortlist.review.as_ref().unwrap().0.clone();
        let txt = review.content.encode();
        assert!(
            txt.contains("1/2 listed skills: Rust")
                && txt.contains("0/2 listed skills")
                && !txt.contains("synthetic@example.test")
                && !txt.contains("Synthetic candidate")
        );
        let store = s.store.as_mut().unwrap();
        facts[2] = "Rust".into();
        store
            .save_candidate(Some(review.candidate.id), facts)
            .unwrap();
        s.save_shortlist();
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(bot)
                .unwrap()
                .is_empty()
        );
        s.review_shortlist();
        assert!(s.job_shortlist.review.is_some());
        let selected = s.job_shortlist.selected[0].clone();
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                job_saved::set(tx, bot, &selected.record, selected.visibility, true)
            })
            .unwrap();
        s.save_shortlist();
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(bot)
                .unwrap()
                .is_empty()
        );
        s.refresh_library();
        s.job_shortlist = Default::default();
        let v = s.job_visibility[&selected.record.id];
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| job_saved::set(tx, bot, &selected.record, v, false))
            .unwrap();
        s.refresh_library();
        for r in s.source_records.clone() {
            let v = s.job_visibility.get(&r.id).copied().unwrap_or_default();
            s.toggle_shortlist(&r, v);
        }
        s.review_shortlist();
        s.save_shortlist();
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(bot)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(s.store.as_ref().unwrap().runs().unwrap().len(), 1);
        assert!(
            job_store::removal(
                s.store.as_ref().unwrap().connection(),
                bot,
                job_store::RemovalKind::CandidateHistory
            )
            .is_err()
        );
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .connection()
                .query_row(
                    "SELECT count(*) FROM local_job_shortlist_receipts",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
