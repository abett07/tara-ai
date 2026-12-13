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
    // Tracker receipts intentionally survive a missing artifact; no cascading FK.
    // Lead must add local_application_tracker_receipts to Store readiness checks.
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_job_shortlist_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,candidate_version INTEGER NOT NULL,content_digest TEXT NOT NULL CHECK(length(content_digest)=64),sources TEXT NOT NULL CHECK(length(sources)<=8192));
        CREATE TABLE IF NOT EXISTS local_application_tracker_receipts(
            artifact_id INTEGER PRIMARY KEY, bot_id INTEGER NOT NULL, chat_id INTEGER NOT NULL,
            confirmation TEXT NOT NULL UNIQUE CHECK(length(confirmation)=64),
            content_digest TEXT NOT NULL CHECK(length(content_digest)=64),
            source_digest TEXT NOT NULL CHECK(length(source_digest)=64),
            drafts TEXT NOT NULL CHECK(length(drafts)<=32768),
            receipt_digest TEXT NOT NULL CHECK(length(receipt_digest)=64));")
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub artifact: i64,
    pub bot: i64,
    pub chat: i64,
    pub candidate: i64,
    pub digest: String,
    pub sources: String,
}
pub fn receipts(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Receipt>> {
    let mut q=c.prepare("SELECT artifact_id,chat_id,candidate_version,content_digest,sources FROM local_job_shortlist_receipts WHERE bot_id=? ORDER BY artifact_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok(Receipt {
                artifact: r.get(0)?,
                bot,
                chat: r.get(1)?,
                candidate: r.get(2)?,
                digest: r.get(3)?,
                sources: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    for r in &rows {
        let links: Vec<(i64, i64, i64)> =
            serde_json::from_str(&r.sources).map_err(|_| invalid())?;
        if r.artifact <= 0
            || r.candidate <= 0
            || r.digest.len() != 64
            || !r
                .digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !(2..=8).contains(&links.len())
            || links
                .iter()
                .any(|(id, run, rev)| *id <= 0 || *run <= 0 || *rev < 0)
        {
            return Err(invalid());
        }
    }
    Ok(rows)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub chat: i64,
    pub artifact: structured_store::Record,
    pub receipt: Receipt,
    pub current_digest: String,
}
fn no_dependents(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    // Artifact IDs are globally unique. Inspect every typed persisted link,
    // not just the current owner's rows. Malformed/ambiguous links deny removal.
    for (table, key) in [
        ("local_reviewed_report_receipts", "id"),
        ("local_prospect_plan_receipts", "id"),
        ("local_content_plan_receipts", "artifact"),
    ] {
        let mut q = c.prepare(&format!("SELECT links,link_count FROM {table} LIMIT 1025"))?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if rows.len() > 1024 {
            return Err(invalid());
        }
        for (raw, n) in rows {
            if raw.len() > 16384 || n > 50 {
                return Err(invalid());
            }
            let links: Vec<serde_json::Value> =
                serde_json::from_str(&raw).map_err(|_| invalid())?;
            if links.len() != n {
                return Err(invalid());
            }
            for link in links {
                let target = link
                    .get(key)
                    .and_then(|v| v.as_i64())
                    .filter(|v| *v > 0)
                    .ok_or_else(invalid)?;
                if target == id {
                    return Ok(false);
                }
                if link
                    .get("revision")
                    .and_then(|v| v.as_i64())
                    .is_none_or(|v| v <= 0)
                    || link.get("digest").and_then(|v| v.as_str()).is_none_or(|v| {
                        v.len() != 64
                            || !v
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    })
                {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(true)
}
pub fn removal(
    c: &Connection,
    bot: i64,
    chat: i64,
    r: &structured_store::Record,
) -> rusqlite::Result<Removal> {
    if r.bot!=bot||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?||!structured_store::list(c,bot)?.contains(r)||!no_dependents(c,r.id)?{return Err(invalid());}
    let receipt = receipts(c, bot)?
        .into_iter()
        .find(|v| v.artifact == r.id)
        .ok_or_else(invalid)?;
    let current_digest = crate::library::digest(r.content.encode().as_bytes());
    // No generic deletion path: only a recognized shortlist document.
    if !matches!(r.content, Content::Document(_))
        || r.revision == 1 && receipt.digest != current_digest
    {
        return Err(invalid());
    }
    Ok(Removal {
        chat,
        artifact: r.clone(),
        receipt,
        current_digest,
    })
}
pub fn remove(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Removal) -> rusqlite::Result<()> {
    if removal(tx, bot, chat, &r.artifact)? != *r {
        return Err(invalid());
    }
    if tx.execute(
        "DELETE FROM local_job_shortlist_receipts WHERE artifact_id=? AND bot_id=?",
        params![r.artifact.id, bot],
    )? != 1
    {
        return Err(invalid());
    }
    if tx.execute(
        "DELETE FROM local_structured_artifacts WHERE id=? AND bot_id=? AND revision=?",
        params![r.artifact.id, bot, r.artifact.revision],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
impl State {
    pub fn review_shortlist_removal(&mut self, r: &structured_store::Record) {
        self.job_shortlist.removal_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || self.structured_edit.is_some()
        {
            return;
        }
        match removal(self.store.as_ref().unwrap().connection(),self.active_bot_id(),self.current().id,r){
            Ok(v)=>self.job_shortlist.removal_review=Some((v,Instant::now()+Duration::from_secs(300))),
            Err(_)=>self.table_notice=Some("Shortlist removal blocked: dependent artifact, stale revision or unavailable receipt. No data removed.".into()),
        }
    }
    pub fn confirm_shortlist_removal(&mut self) {
        let Some((r, until)) = self.job_shortlist.removal_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || self.active_bot_id() != r.artifact.bot
            || self.current().id != r.chat
            || self.structured_edit.is_some()
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| remove(tx, r.artifact.bot, r.chat, &r))
            .is_ok();
        self.refresh_tables();
        self.table_notice=Some(if ok{"Local shortlist document and creation receipt removed. Saved jobs, candidate history and run evidence unchanged. No physical erasure."}else{"Shortlist changed or dependency exists; no data removed."}.into());
    }
}
#[derive(Default)]
pub struct Panel {
    pub tracker_selected: Vec<job_store::Draft>,
    pub tracker_review: Option<(tracker::Review, Instant)>,
    pub tracker_inventory: Vec<tracker::Verification>,
    pub receipts: Vec<Receipt>,
    pub removal_review: Option<(Removal, Instant)>,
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
        let mut s = s;
        s.open_section(Section::Spaces);
        let r = s.structured_artifacts[0].clone();
        s.review_shortlist_removal(&r);
        let old = s.job_shortlist.removal_review.as_ref().unwrap().0.clone();
        let store = s.store.as_mut().unwrap();
        assert!(removal(store.connection(), bot + 1, chat, &r).is_err());
        let mut updated = r.content.clone();
        if let Content::Document(d) = &mut updated {
            d.title = "Edited local shortlist".into();
        }
        store
            .save_structured(bot, chat, Some(&r), &updated)
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| remove(tx, bot, chat, &old))
                .is_err()
        );
        s.confirm_shortlist_removal();
        assert_eq!(s.structured_artifacts.len(), 1);
        let current = s.structured_artifacts[0].clone();
        // Create a real reviewed meeting report referencing a shortlist excerpt.
        let raw=serde_json::json!({"source_id":current.id,"excerpts":[{"block_id":1,"text":"Reviewed local shortlist"}],"actions":[]}).to_string();
        let store = s.store.as_mut().unwrap();
        let dep = crate::reviewed_local_report::preview(
            store.connection(),
            bot,
            chat,
            crate::reviewed_local_report::Kind::Meeting,
            "Dependency",
            &raw,
        )
        .unwrap();
        let depid = store
            .intelligence_write(|tx| crate::reviewed_local_report::save(tx, bot, chat, &dep))
            .unwrap();
        assert!(removal(store.connection(), bot, chat, &current).is_err());
        // Remove synthetic dependency in test setup only; not a product path.
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "DELETE FROM local_reviewed_report_receipts WHERE artifact_id=?",
                    [depid],
                )?;
                tx.execute("DELETE FROM local_structured_artifacts WHERE id=?", [depid])?;
                Ok(())
            })
            .unwrap();
        s.refresh_tables();
        s.review_shortlist_removal(&current);
        assert!(s.job_shortlist.removal_review.is_some());
        s.confirm_shortlist_removal();
        let store = s.store.as_ref().unwrap();
        assert!(store.structured_artifacts(bot).unwrap().is_empty());
        assert!(receipts(store.connection(), bot).unwrap().is_empty());
        assert_eq!(records::list(store.connection(), bot).unwrap().len(), 2);
        assert_eq!(store.runs().unwrap().len(), 1);
        assert!(job_store::candidate(store.connection()).unwrap().is_some());
        assert!(
            job_store::removal(
                store.connection(),
                bot,
                job_store::RemovalKind::CandidateHistory
            )
            .is_ok()
        );
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(
            receipts(s.store.as_ref().unwrap().connection(), bot)
                .unwrap()
                .is_empty()
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}

/// Local application tracker reports. Receipt metadata deliberately excludes answers,
/// candidate facts, resume bytes, destinations and synthetic session identities.
pub mod tracker {
    use super::*;
    use rusqlite::OptionalExtension;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Reference {
        pub draft: i64,
        pub record: i64,
        pub source_run: i64,
        pub snapshot_digest: String,
        pub evidence_digest: String,
        pub title: String,
        pub cancelled: bool,
        pub field_revision: i64,
        pub fields: usize,
        pub missing: usize,
        pub reviewed: bool,
        // source, candidate, resume, visibility; no underlying private values.
        pub readiness: [bool; 4],
        pub fixtures: usize,
        pub fixture_states: [usize; 9],
        pub verified_reviews: usize,
        pub verified_fixture_submissions: usize,
        pub unknown: usize,
    }
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Review {
        pub bot: i64,
        pub chat: i64,
        pub selected: Vec<job_store::Draft>,
        pub references: Vec<Reference>,
        pub content: Content,
        pub confirmation: String,
        pub expires: Instant,
    }
    fn hash(v: impl AsRef<[u8]>) -> String {
        crate::library::digest(v.as_ref())
    }
    fn hex(s: &str) -> bool {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
    fn encoded(refs: &[Reference]) -> rusqlite::Result<String> {
        let raw = serde_json::to_string(refs).map_err(|_| invalid())?;
        let mut seen = std::collections::BTreeSet::new();
        if raw.len() > 32768
            || !(1..=12).contains(&refs.len())
            || refs.iter().any(|r| {
                r.draft <= 0
                    || r.record <= 0
                    || r.source_run <= 0
                    || !seen.insert(r.draft)
                    || !hex(&r.snapshot_digest)
                    || !hex(&r.evidence_digest)
                    || r.title.is_empty()
                    || r.title.chars().count() > 120
                    || r.title.chars().any(char::is_control)
                    || r.field_revision < 0
                    || r.fields > 32
                    || r.missing > r.fields
                    || r.fixtures > 100
                    || r.fixture_states.iter().any(|n| *n > 100)
                    || r.fixture_states.iter().sum::<usize>() != r.fixtures
                    || r.verified_reviews > r.fixtures
                    || r.verified_fixture_submissions > r.verified_reviews
                    || r.unknown > r.fixtures
            })
        {
            return Err(invalid());
        }
        Ok(raw)
    }
    pub fn content(refs: &[Reference]) -> rusqlite::Result<Content> {
        encoded(refs)?;
        let mut blocks = vec![DocumentBlock {id:1,kind:BlockKind::Paragraph,text:
            "Reviewed local application tracker. Historical local preparation and verified synthetic fixture metadata only. Never employer submissions or live opening verification. Missing evidence remains unknown. No provider, retry, submission or source retrieval authorized.".into()}];
        for r in refs {
            blocks.push(DocumentBlock {id: blocks.len() as i64+1,kind:BlockKind::Paragraph,text:format!(
                "{} · draft #{} · saved record #{} · source run #{}\n{} · fields r{}: {} definitions, {} required missing/unconfirmed; locally reviewed: {}\nCurrent readiness: source {}; candidate {}; resume available {}; listing visible {}. Ready for local preparation: {}\nSynthetic fixtures only: {} linked; {} verified review proofs; {} verified fixture submission proofs (never employers); {} pending/unknown. Employer outcome: Unknown.",
                r.title,r.draft,r.record,r.source_run,if r.cancelled {"Cancelled locally"}else{"Queued locally"},r.field_revision,r.fields,r.missing,r.reviewed,
                r.readiness[0],r.readiness[1],r.readiness[2],r.readiness[3],!r.cancelled && r.readiness.iter().all(|v|*v) && r.fields>0 && r.missing==0 && r.reviewed,
                r.fixtures,r.verified_reviews,r.verified_fixture_submissions,r.unknown)});
            blocks.push(DocumentBlock {
                id: blocks.len() as i64 + 1,
                kind: BlockKind::Paragraph,
                text: format!(
                    "Synthetic fixture status counts (never employers): {}",
                    FIXTURE_STATES
                        .iter()
                        .zip(r.fixture_states)
                        .map(|(name, n)| format!("{name}: {n}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
        }
        let content = Content::Document(Document {
            title: "Local application tracker report".into(),
            blocks,
        });
        content.validate().map_err(|_| invalid())?;
        Ok(content)
    }
    const FIXTURE_STATES: [&str; 9] = [
        "proposed",
        "review_approved",
        "review_claimed",
        "reviewed",
        "submit_approved",
        "submit_claimed",
        "submitted",
        "unknown",
        "cancelled",
    ];
    fn references(
        c: &Connection,
        bot: i64,
        chat: i64,
        selected: &[job_store::Draft],
    ) -> rusqlite::Result<Vec<Reference>> {
        if !(1..=12).contains(&selected.len()) {
            return Err(invalid());
        }
        let refs = selected
            .iter()
            .map(|d| {
                let mut e = job_store::preparation_evidence(c, bot, chat, d)?;
                // Chat ownership is checked above and bound separately on the receipt.
                // A new same-agent chat does not change source evidence.
                e.chat = 0;
                Ok(Reference {
                    draft: d.id,
                    record: d.record_id,
                    source_run: d.source_run,
                    snapshot_digest: hash(format!("tracker-draft-v1:{d:?}")),
                    evidence_digest: hash(format!("tracker-evidence-v1:{e:?}")),
                    title: d
                        .title
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(120)
                        .collect(),
                    cancelled: d.status == crate::jobs::Status::Cancelled,
                    field_revision: e.field_revision,
                    fields: e.fields,
                    missing: e.missing,
                    reviewed: e.reviewed,
                    readiness: [
                        e.source_current,
                        e.candidate_current,
                        e.resume_current,
                        e.visible,
                    ],
                    fixtures: e.fixtures.len(),
                    fixture_states: FIXTURE_STATES
                        .map(|state| e.fixtures.iter().filter(|f| f.status == state).count()),
                    verified_reviews: e.fixtures.iter().filter(|f| f.review_verified).count(),
                    verified_fixture_submissions: e
                        .fixtures
                        .iter()
                        .filter(|f| f.submit_verified)
                        .count(),
                    unknown: e.fixtures.iter().filter(|f| f.unknown).count(),
                })
            })
            .collect::<rusqlite::Result<Vec<_>>>()?;
        encoded(&refs)?;
        Ok(refs)
    }
    pub fn preview(
        c: &Connection,
        bot: i64,
        chat: i64,
        selected: &[job_store::Draft],
    ) -> rusqlite::Result<Review> {
        let references = references(c, bot, chat, selected)?;
        Ok(Review {
            bot,
            chat,
            selected: selected.to_vec(),
            content: content(&references)?,
            references,
            confirmation: hash(crate::native_session_auth::nonce().map_err(|_| invalid())?),
            expires: Instant::now() + Duration::from_secs(300),
        })
    }
    fn seal(
        artifact: i64,
        bot: i64,
        chat: i64,
        confirmation: &str,
        digest: &str,
        source: &str,
        raw: &str,
    ) -> String {
        hash(format!(
            "tracker-receipt-v1:{artifact}:{bot}:{chat}:{confirmation}:{digest}:{source}:{raw}"
        ))
    }
    pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
        if Instant::now() >= r.expires
            || r.bot != bot
            || r.chat != chat
            || !hex(&r.confirmation)
            || references(tx, bot, chat, &r.selected)? != r.references
            || content(&r.references)? != r.content
        {
            return Err(invalid());
        }
        // Consume once durably, including direct service callers. Re-review creates a new nonce.
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_application_tracker_receipts WHERE confirmation=?)",
            [&r.confirmation],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(invalid());
        }
        if tx.query_row(
            "SELECT count(*) FROM local_application_tracker_receipts WHERE bot_id=?",
            [bot],
            |row| row.get::<_, i64>(0),
        )? >= 32
        {
            return Err(invalid());
        }
        let raw = encoded(&r.references)?;
        let source = hash(&raw);
        let digest = hash(r.content.encode());
        structured_store::save(tx, bot, chat, None, &r.content)?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO local_application_tracker_receipts VALUES(?,?,?,?,?,?,?,?)",
            params![
                id,
                bot,
                chat,
                r.confirmation,
                digest,
                source,
                raw,
                seal(id, bot, chat, &r.confirmation, &digest, &source, &raw)
            ],
        )?;
        Ok(id)
    }
    #[derive(Clone, Debug)]
    pub struct Verification {
        pub artifact: i64,
        pub digest: String,
        pub source_digest: String,
        pub references: Vec<Reference>,
        pub artifact_status: &'static str,
        pub source_status: &'static str,
    }
    /// A consistent local snapshot; no transport, mutation, provider or source fetch.
    pub fn inventory(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<Vec<Verification>> {
        if !crate::runs::owner_exists(c, bot, chat)?
            || c.query_row(
                "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
                [chat],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid());
        }

        let mut q=c.prepare("SELECT artifact_id,chat_id,confirmation,content_digest,source_digest,drafts,receipt_digest FROM local_application_tracker_receipts WHERE bot_id=? ORDER BY artifact_id DESC LIMIT 33")?;
        let rows = q
            .query_map([bot], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if rows.len() > 32 {
            return Err(invalid());
        }
        let mut out = vec![];
        for (id, origin, nonce, digest, source, raw, receipt) in rows {
            if id <= 0
                || raw.len() > 32768
                || !hex(&nonce)
                || !hex(&digest)
                || !hex(&source)
                || !hex(&receipt)
            {
                return Err(invalid());
            }
            let refs: Vec<Reference> = serde_json::from_str(&raw).map_err(|_| invalid())?;
            if encoded(&refs)? != raw
                || hash(&raw) != source
                || hash(content(&refs)?.encode()) != digest
                || seal(id, bot, origin, &nonce, &digest, &source, &raw) != receipt
            {
                return Err(invalid());
            }
            let artifact:Option<(i64,String)>=c.query_row("SELECT revision,content FROM local_structured_artifacts WHERE id=? AND bot_id=?",params![id,bot],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            let artifact_status = match artifact {
                None => "Missing artifact",
                Some((revision, raw)) => match Content::parse(&raw) {
                    Ok(v) if revision == 1 && hash(v.encode()) == digest => {
                        "Exact created artifact"
                    }
                    Ok(_) => "Edited or changed artifact",
                    Err(_) => "Invalid artifact",
                },
            };
            let source_status = (|| {
                let all = job_store::drafts(c, bot)?;
                let selected = refs
                    .iter()
                    .map(|r| {
                        all.iter()
                            .find(|d| d.id == r.draft)
                            .cloned()
                            .ok_or_else(invalid)
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok::<_, rusqlite::Error>(references(c, bot, chat, &selected)? == refs)
            })();
            out.push(Verification {
                artifact: id,
                digest,
                source_digest: source,
                references: refs,
                artifact_status,
                source_status: match source_status {
                    Ok(true) => "Sources unchanged",
                    Ok(false) => "Sources changed",
                    Err(_) => "Sources missing, invalid or unavailable",
                },
            });
        }
        Ok(out)
    }
}
impl State {
    fn tracker_allowed(&self) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Library)
            && !self.library_media
            && !self.current().archived
    }
    pub fn toggle_application_tracker(&mut self, d: &job_store::Draft) {
        self.job_shortlist.tracker_review = None;
        if !self.tracker_allowed()
            || d.bot != self.active_bot_id()
            || !self.job_data.drafts.contains(d)
        {
            return;
        }
        let selected = &mut self.job_shortlist.tracker_selected;
        if selected.iter().any(|v| v.id == d.id) {
            selected.retain(|v| v.id != d.id);
        } else if selected.len() < 12 {
            selected.push(d.clone());
        }
    }
    pub fn review_application_tracker(&mut self) {
        self.job_shortlist.tracker_review = None;
        if !self.tracker_allowed() {
            return;
        }
        let result = (|| {
            let tx = self
                .store
                .as_ref()
                .ok_or_else(invalid)?
                .connection()
                .unchecked_transaction()?;
            let r = tracker::preview(
                &tx,
                self.active_bot_id(),
                self.current().id,
                &self.job_shortlist.tracker_selected,
            )?;
            tx.commit()?;
            Ok::<_, rusqlite::Error>(r)
        })();
        match result {
            Ok(r)=> { let expires=r.expires; self.job_shortlist.tracker_review=Some((r,expires)); },
            Err(_)=>self.job_notice=Some("Tracker review unavailable: select 1–12 current owned drafts. Remove and reselect stale snapshots. No report created.".into()),
        }
    }
    pub fn save_application_tracker(&mut self, token: &str) {
        if !self
            .job_shortlist
            .tracker_review
            .as_ref()
            .is_some_and(|(r, _)| r.confirmation == token)
        {
            return;
        }

        let Some((r, until)) = self.job_shortlist.tracker_review.take() else {
            return;
        };
        if !self.tracker_allowed()
            || self.active_bot_id() != r.bot
            || self.current().id != r.chat
            || self.job_shortlist.tracker_selected != r.selected
            || Instant::now() >= until
            || !self.job_write_ready(r.bot)
        {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| tracker::save(tx, r.bot, r.chat, &r))
            .is_ok();
        if ok {
            self.job_shortlist.tracker_selected.clear();
            self.refresh_tables();
            self.inspect_application_tracker_receipts();
        }
        self.job_notice=Some(if ok {"Exact reviewed tracker report created in Spaces. Local metadata only; never employer submission evidence."}else{"Tracker sources changed, receipt capacity reached or receipt unavailable. Review again; no report created."}.into());
    }
    pub fn inspect_application_tracker_receipts(&mut self) {
        self.job_shortlist.tracker_inventory.clear();
        if !self.tracker_allowed() {
            return;
        }
        let result = (|| {
            let tx = self
                .store
                .as_ref()
                .ok_or_else(invalid)?
                .connection()
                .unchecked_transaction()?;
            let v = tracker::inventory(&tx, self.active_bot_id(), self.current().id)?;
            tx.commit()?;
            Ok::<_, rusqlite::Error>(v)
        })();
        match result {
            Ok(v) => {
                self.job_notice = Some(
                    if v.is_empty() {
                        "No local application tracker receipts for this agent."
                    } else {
                        "Local tracker receipts verified as a snapshot; refresh after changes."
                    }
                    .into(),
                );
                self.job_shortlist.tracker_inventory = v;
            }
            Err(_) => {
                self.job_notice = Some(
                    "Tracker receipts unavailable or invalid; no integrity or completion inferred."
                        .into(),
                )
            }
        }
    }
}

#[cfg(test)]
mod tracker_tests {
    use super::*;
    use crate::{local_ats as ats, runs, storage::Store};
    use serde_json::json;

    fn setup() -> (std::path::PathBuf, State) {
        setup_count(2)
    }
    fn setup_count(count: usize) -> (std::path::PathBuf, State) {
        let path = std::env::temp_dir().join(format!(
            "tara-tracker-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        // Everything in this fixture is synthetic. No transport is invoked.
        let mut facts: [String; 8] = Default::default();
        facts[0] = "PRIVATE SYNTHETIC CANDIDATE".into();
        facts[2] = "PRIVATE SYNTHETIC SKILLS".into();
        store.save_candidate(None, facts).unwrap();
        let pdf = std::env::temp_dir().join(format!(
            "tara-tracker-resume-{}.pdf",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::write(&pdf, include_bytes!("../assets/tools/resume-fixture.pdf")).unwrap();
        store
            .import_library(0, crate::library::read(&pdf, false).unwrap())
            .unwrap();
        std::fs::remove_file(pdf).unwrap();
        let file = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, file).unwrap();
        let url = records::Source::command("lever demo").unwrap().url;
        let run = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, runs::Operation::FetchWebsite, &url, None)
            })
            .unwrap();
        store.decide_run(0, &run, runs::Decision::Approve).unwrap();
        let runs::Execution::Tool { run, claim } = store.execute_run().unwrap() else {
            panic!("synthetic claim")
        };
        let body=json!((0..count).map(|i|json!({"id":format!("listing-{i}"),"text":format!("Synthetic tracker {i}"),"categories":{},"hostedUrl":format!("https://example.com/listing-{i}")})).collect::<Vec<_>>());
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
        store.save_source(0, &done).unwrap();
        let snapshot = store.job_snapshot(0).unwrap();
        for source in store.source_records(0).unwrap() {
            store
                .prepare_job(
                    0,
                    &source,
                    snapshot.candidate.as_ref().unwrap().id,
                    snapshot.resume.as_ref().unwrap().id,
                )
                .unwrap();
        }
        for draft in store.job_snapshot(0).unwrap().drafts {
            store
                .change_job_fields(
                    0,
                    &draft,
                    job_store::FieldAction::Add {
                        key: "PRIVATE SYNTHETIC FIELD".into(),
                        required: false,
                    },
                )
                .unwrap();
            let draft = job_store::current_draft(store.connection(), 0, draft.id).unwrap();
            store
                .change_job_fields(0, &draft, job_store::FieldAction::Review)
                .unwrap();
        }
        s.open_library();
        (path, s)
    }
    fn unchanged_side_effects(c: &Connection) -> Vec<String> {
        // Includes raw durable fixture and run state; report operations must not touch these.
        [
            "SELECT * FROM job_application_drafts",
            "SELECT * FROM job_field_reviews",
            "SELECT * FROM job_candidate_versions",
            "SELECT * FROM job_resume_versions",
            "SELECT * FROM local_ats_transfers",
            "SELECT * FROM local_ats_actions",
            "SELECT * FROM agent_runs",
            "SELECT * FROM source_observations",
        ]
        .iter()
        .map(|sql| {
            let mut q = c.prepare(sql).unwrap();
            let columns = q.column_count();
            let rows = q
                .query_map([], |r| {
                    Ok((0..columns)
                        .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                        .collect::<Vec<_>>())
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            format!("{rows:?}")
        })
        .collect()
    }
    #[test]
    fn tracker_exact_multiple_drafts_scope_reopen_edit_missing_and_receipt_tamper() {
        let (path, mut s) = setup();
        let chat = s.current().id;
        let selected = s.job_data.drafts.clone();
        let store = s.store.as_mut().unwrap();
        let before = unchanged_side_effects(store.connection());
        assert!(tracker::preview(store.connection(), 0, chat, &[]).is_err());
        assert!(
            tracker::preview(store.connection(), 0, chat, &vec![selected[0].clone(); 13]).is_err()
        );
        assert!(
            tracker::preview(
                store.connection(),
                0,
                chat,
                &[selected[0].clone(), selected[0].clone()]
            )
            .is_err()
        );
        assert!(tracker::preview(store.connection(), 1, chat, &selected).is_err());
        assert!(tracker::preview(store.connection(), 0, chat + 1000, &selected).is_err());
        let r = tracker::preview(store.connection(), 0, chat, &selected).unwrap();
        assert_eq!(
            r.references.iter().map(|r| r.draft).collect::<Vec<_>>(),
            selected.iter().map(|d| d.id).collect::<Vec<_>>()
        );
        let raw = r.content.encode();
        for private in [
            "PRIVATE SYNTHETIC",
            selected[0].destination.as_str(),
            "session_sha256",
            "original_sha256",
            "answers",
        ] {
            assert!(!raw.contains(private), "{private}");
        }
        let mut bad = r.clone();
        bad.content = Content::starter(false);
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 0, chat, &bad))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 1, chat, &r))
                .is_err()
        );
        let id = store
            .intelligence_write(|tx| tracker::save(tx, 0, chat, &r))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 0, chat, &r))
                .is_err()
        );
        assert_eq!(before, unchanged_side_effects(store.connection()));
        assert_eq!(
            structured_store::list(store.connection(), 0).unwrap()[0].content,
            r.content
        );
        let stored: String = store
            .connection()
            .query_row(
                "SELECT drafts FROM local_application_tracker_receipts WHERE artifact_id=?",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            !stored.contains("PRIVATE SYNTHETIC")
                && !stored.contains("https://")
                && !stored.contains("session")
        );
        drop(s);
        let mut reopened = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = reopened.store.as_mut().unwrap();
        let inventory = tracker::inventory(store.connection(), 0, chat).unwrap();
        assert_eq!(inventory[0].artifact_status, "Exact created artifact");
        assert_eq!(inventory[0].source_status, "Sources unchanged");
        assert_eq!(inventory[0].digest, crate::library::digest(raw.as_bytes()));
        let artifact = structured_store::list(store.connection(), 0)
            .unwrap()
            .remove(0);
        store
            .intelligence_write(|tx| {
                structured_store::save(tx, 0, chat, Some(&artifact), &Content::starter(false))
            })
            .unwrap();
        assert_eq!(
            tracker::inventory(store.connection(), 0, chat).unwrap()[0].artifact_status,
            "Edited or changed artifact"
        );
        store
            .connection()
            .execute("DELETE FROM local_structured_artifacts WHERE id=?", [id])
            .unwrap();
        assert_eq!(
            tracker::inventory(store.connection(), 0, chat).unwrap()[0].artifact_status,
            "Missing artifact"
        );
        store.connection().execute("UPDATE local_application_tracker_receipts SET content_digest=? WHERE artifact_id=?",params!["0".repeat(64),id]).unwrap();
        assert!(tracker::inventory(store.connection(), 0, chat).is_err());
    }
    #[test]
    fn tracker_expiry_stale_snapshots_readiness_and_confirmation_transitions() {
        let (_path, mut s) = setup();
        let chat = s.current().id;
        let selected = s.job_data.drafts.clone();
        for d in &selected {
            s.toggle_application_tracker(d);
        }
        s.review_application_tracker();
        assert!(s.job_shortlist.tracker_review.is_some());
        // Selection changes consume the pending review immediately.
        s.toggle_application_tracker(&selected[0]);
        assert!(s.job_shortlist.tracker_review.is_none());
        s.toggle_application_tracker(&selected[0]);
        s.review_application_tracker();
        s.job_shortlist.tracker_review.as_mut().unwrap().1 =
            Instant::now() - Duration::from_secs(1);
        let token = s
            .job_shortlist
            .tracker_review
            .as_ref()
            .map(|(r, _)| r.confirmation.clone())
            .unwrap_or_default();
        s.save_application_tracker(&token);
        assert!(s.job_shortlist.tracker_review.is_none());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(0)
                .unwrap()
                .is_empty()
        );
        s.review_application_tracker();
        s.job_shortlist.tracker_review.as_mut().unwrap().0.chat = chat + 1000;
        let token = s
            .job_shortlist
            .tracker_review
            .as_ref()
            .map(|(r, _)| r.confirmation.clone())
            .unwrap_or_default();
        s.save_application_tracker(&token);
        assert!(s.job_shortlist.tracker_review.is_none());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(0)
                .unwrap()
                .is_empty()
        );
        s.review_application_tracker();
        let token = s
            .job_shortlist
            .tracker_review
            .as_ref()
            .map(|(r, _)| r.confirmation.clone())
            .unwrap_or_default();
        s.save_application_tracker(&token);
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(0)
                .unwrap()
                .len(),
            1
        );
        let token = s
            .job_shortlist
            .tracker_review
            .as_ref()
            .map(|(r, _)| r.confirmation.clone())
            .unwrap_or_default();
        s.save_application_tracker(&token);
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(0)
                .unwrap()
                .len(),
            1
        );
        let store = s.store.as_mut().unwrap();
        let r = tracker::preview(store.connection(), 0, chat, &selected).unwrap();
        let mut expired = r.clone();
        expired.expires = Instant::now() - Duration::from_secs(1);
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 0, chat, &expired))
                .is_err()
        );
        let source = store
            .source_records(0)
            .unwrap()
            .into_iter()
            .find(|v| v.id == selected[0].record_id)
            .unwrap();
        store
            .intelligence_write(|tx| job_saved::set(tx, 0, &source, Visibility::default(), true))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 0, chat, &r))
                .is_err()
        );
        assert_eq!(
            tracker::inventory(store.connection(), 0, chat).unwrap()[0].source_status,
            "Sources changed"
        );
        let current = tracker::preview(store.connection(), 0, chat, &selected).unwrap();
        assert!(!current.references[0].readiness[3]);
        store.cancel_job(0, &selected[0]).unwrap();
        assert!(tracker::preview(store.connection(), 0, chat, &selected).is_err());
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 0, chat, &current))
                .is_err()
        );
        assert_eq!(store.structured_artifacts(0).unwrap().len(), 1);
    }

    #[test]
    fn tracker_twelve_drafts_and_archived_review_are_bounded() {
        let (_path, mut s) = setup_count(12);
        let chat = s.current().id;
        let selected = s.job_data.drafts.clone();
        assert_eq!(selected.len(), 12);
        for d in &selected {
            s.toggle_application_tracker(d);
        }
        s.review_application_tracker();
        assert_eq!(
            s.job_shortlist
                .tracker_review
                .as_ref()
                .unwrap()
                .0
                .references
                .len(),
            12
        );
        let token = s
            .job_shortlist
            .tracker_review
            .as_ref()
            .map(|(r, _)| r.confirmation.clone())
            .unwrap_or_default();
        s.save_application_tracker(&token);
        let store = s.store.as_mut().unwrap();
        assert_eq!(
            tracker::inventory(store.connection(), 0, chat).unwrap()[0]
                .references
                .len(),
            12
        );
        let single = tracker::preview(store.connection(), 0, chat, &selected[..1]).unwrap();
        store
            .intelligence_write(|tx| {
                migrate(tx)?;
                migrate(tx)
            })
            .unwrap();
        assert_eq!(
            tracker::inventory(store.connection(), 0, chat).unwrap()[0].artifact_status,
            "Exact created artifact"
        );
        // An archived source chat invalidates even a previously prepared confirmation.
        s.archive_current();
        s.checkpoint();
        assert!(s.backend_snapshot_ready());
        let store = s.store.as_mut().unwrap();
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 0, chat, &single))
                .is_err()
        );
        assert_eq!(store.structured_artifacts(0).unwrap().len(), 1);
    }

    fn linked_fixture(
        store: &mut Store,
        chat: i64,
        draft: &job_store::Draft,
        unknown: bool,
    ) -> i64 {
        let fields: Vec<serde_json::Value> =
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
        let detection = json!({"session":"a".repeat(64),"fields":fields,"observation":crate::library::digest(format!("[{cat}]").as_bytes()),"destination":"http://ats-fixture:8090/review","receipt":{"action":"detect","agent":0,"fixture_only":true}});
        let answers = ats::NAMES
            .into_iter()
            .map(|name| {
                let value = match name {
                    "first_name" => "Synthetic",
                    "last_name" => "Acceptance",
                    "email" => "synthetic@example.invalid",
                    "work_authorization" => "Test authorization only",
                    "sponsorship" => "no",
                    "cover_letter" if unknown => "Distinct synthetic application intent",
                    _ => "",
                };
                (
                    name.into(),
                    ats::Answer {
                        value: value.into(),
                        user_revision: crate::library::digest(
                            format!("explicit synthetic answer:{name}:{value}").as_bytes(),
                        ),
                    },
                )
            })
            .collect();
        let mut m = store
            .intelligence_write(|tx| ats::prepare(tx, 0, chat, &detection, answers))
            .unwrap();
        store
            .intelligence_write(|tx| ats::bind_draft(tx, &mut m, draft))
            .unwrap();
        let id = store.intelligence_write(|tx| ats::propose(tx, &m)).unwrap();
        store
            .intelligence_write(|tx| ats::approve(tx, id, &m, "review", None))
            .unwrap();
        let (rid, _) = store
            .intelligence_write(|tx| ats::claim(tx, id, &m, &"a".repeat(64), "review"))
            .unwrap();
        let review = json!({"manifest":m.digest(),"outbound_bytes_verified":true,"external_submission":false,"fields":m.fields(),"original":{"name":m.name,"bytes":m.original_size,"sha256":m.original_sha256},"review":"b".repeat(64),"receipt":{"request":rid,"agent":0,"action":"review","fixture_only":true,"status":"completed","id":"c".repeat(32)}});
        store
            .intelligence_write(|tx| ats::finish(tx, id, &m, &rid, "review", &review))
            .unwrap();
        store
            .intelligence_write(|tx| ats::approve(tx, id, &m, "submit", Some(&"b".repeat(64))))
            .unwrap();
        let (rid, _) = store
            .intelligence_write(|tx| ats::claim(tx, id, &m, &"a".repeat(64), "submit"))
            .unwrap();
        if unknown {
            store
                .intelligence_write(|tx| ats::quarantine(tx, 0))
                .unwrap();
        } else {
            let proof = json!({"manifest":m.digest(),"fixture_only":true,"submission_verified":true,"site_receipt":{"receipt_id":"ATS-TEST-20261212010203-ABCDEF","job":"Senior Software Engineer (Test Job)","fields":m.fields(),"resume":{"filename":m.name,"bytes":m.original_size,"sha256":m.original_sha256}},"receipt":{"request":rid,"agent":0,"action":"submit","fixture_only":true,"status":"completed","id":"e".repeat(32)}});
            store
                .intelligence_write(|tx| ats::finish(tx, id, &m, &rid, "submit", &proof))
                .unwrap();
        }
        id
    }
    #[test]
    fn tracker_verified_fixture_only_unknown_and_tampered_proof_no_side_effects() {
        let (_path, mut s) = setup();
        let chat = s.current().id;
        let selected = s.job_data.drafts.clone();
        let store = s.store.as_mut().unwrap();
        let first = linked_fixture(store, chat, &selected[0], false);
        linked_fixture(store, chat, &selected[1], true);
        let before = unchanged_side_effects(store.connection());
        let r = tracker::preview(store.connection(), 0, chat, &selected).unwrap();
        assert_eq!(r.references[0].verified_fixture_submissions, 1);
        assert_eq!(r.references[0].unknown, 0);
        assert_eq!(r.references[1].verified_fixture_submissions, 0);
        assert_eq!(r.references[1].unknown, 1);
        let id = store
            .intelligence_write(|tx| tracker::save(tx, 0, chat, &r))
            .unwrap();
        assert_eq!(before, unchanged_side_effects(store.connection()));
        let text = r.content.encode();
        assert!(text.contains("never employers") && text.contains("Employer outcome: Unknown"));
        for secret in [
            "ATS-TEST-",
            "synthetic@example.invalid",
            "original_sha256",
            "session",
            "receipt_id",
        ] {
            assert!(!text.contains(secret));
        }
        let pending = tracker::preview(store.connection(), 0, chat, &selected).unwrap();
        store
            .connection()
            .execute(
                "UPDATE local_ats_actions SET receipt='{}' WHERE transfer=? AND action='review'",
                [first],
            )
            .unwrap();
        assert!(tracker::preview(store.connection(), 0, chat, &selected).is_err());
        assert!(
            store
                .intelligence_write(|tx| tracker::save(tx, 0, chat, &pending))
                .is_err()
        );
        let v = tracker::inventory(store.connection(), 0, chat).unwrap();
        assert_eq!(v[0].artifact, id);
        assert_eq!(v[0].artifact_status, "Exact created artifact");
        assert_eq!(
            v[0].source_status,
            "Sources missing, invalid or unavailable"
        );
        assert_eq!(store.structured_artifacts(0).unwrap().len(), 1);
    }
}
