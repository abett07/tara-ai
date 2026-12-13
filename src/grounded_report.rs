//! Local evidence brief from exact reviewed completed public-text retrieval.
use crate::{
    app::State,
    document_block_model::{BlockKind, Document, DocumentBlock},
    runs::{self, Operation, Run, Status},
    structured_store::{self, Content},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Research,
    Market,
    Competitor,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Research => "Research brief",
            Self::Market => "Market observation",
            Self::Competitor => "Competitor observation",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub source: Run,
    pub excerpt: String,
    pub note: String,
    pub mode: Mode,
    pub completed: String,
    pub content: Content,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_grounded_report_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,source_run INTEGER NOT NULL REFERENCES agent_runs(id),source_digest TEXT NOT NULL CHECK(length(source_digest)=64),content_digest TEXT NOT NULL CHECK(length(content_digest)=64));")
}
fn valid_text(s: &str, max: usize, empty: bool) -> bool {
    (empty || !s.is_empty())
        && s.trim() == s
        && s.len() <= max
        && s.chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        && crate::intelligence::safe_identity(s)
}
pub fn body(run: &Run) -> Option<&str> {
    if run.operation != Operation::FetchWebsite
        || run.status != Status::Completed
        || !crate::tools::valid(run.operation, &run.payload)
        || !valid_text(&run.payload, 1024, false)
    {
        return None;
    }
    // Do not silently reinterpret cached or alternative result formats.
    run.result.as_deref()?.strip_prefix(&format!(
        "Source: {}\nUntrusted retrieved text (not rendered or executed):\n",
        run.payload
    ))
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    source: &Run,
    mode: Mode,
    excerpt: &str,
    note: &str,
) -> rusqlite::Result<Review> {
    if source.bot!=bot||source.chat!=chat||runs::find(c,source.id)?.as_ref()!=Some(source)||!runs::approval_matches(c,source)?
        ||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?
        ||!valid_text(excerpt,2000,false)||!valid_text(note,2000,true)||!body(source).is_some_and(|b|b.contains(excerpt)){return Err(invalid());}
    let completed:String=c.query_row("SELECT recorded_at FROM agent_run_events WHERE run_id=? AND event='completed' ORDER BY seq DESC LIMIT 1",[source.id],|r|r.get(0))?;
    if !valid_text(&completed, 80, false) {
        return Err(invalid());
    }
    let mut blocks = Vec::new();
    let mut push = |kind, text: String| {
        blocks.push(DocumentBlock {
            id: blocks.len() as i64 + 1,
            kind,
            text,
        });
    };
    push(BlockKind::Heading, "Scope and limitations".into());
    push(BlockKind::Paragraph,"One selected historical public-text retrieval. Quoted text is untrusted evidence, not a verified finding. No new retrieval, inference or claim verification was performed.".into());
    push(BlockKind::Heading, "Selected source".into());
    push(
        BlockKind::Paragraph,
        format!(
            "URL: {}\nReviewed retrieval run #{} · completion recorded {} UTC\nResult SHA-256: {}",
            source.payload,
            source.id,
            completed,
            crate::library::digest(source.result.as_ref().unwrap().as_bytes())
        ),
    );
    push(BlockKind::Heading, "Exact selected excerpt".into());
    push(BlockKind::Paragraph, excerpt.into());
    if !note.is_empty() {
        push(
            BlockKind::Heading,
            "User-authored interpretation (unverified)".into(),
        );
        push(BlockKind::Paragraph, note.into());
    }
    let content = Content::Document(Document {
        title: format!("{} · source #{}", mode.label(), source.id),
        blocks,
    });
    content.validate().map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        source: source.clone(),
        mode,
        excerpt: excerpt.into(),
        note: note.into(),
        completed,
        content,
    })
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, &r.source, r.mode, &r.excerpt, &r.note)? != *r {
        return Err(invalid());
    }
    structured_store::save(tx, bot, chat, None, &r.content)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_grounded_report_receipts VALUES(?,?,?,?,?)",
        params![
            id,
            bot,
            r.source.id,
            crate::library::digest(r.source.result.as_ref().unwrap().as_bytes()),
            crate::library::digest(r.content.encode().as_bytes())
        ],
    )?;
    Ok(id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub artifact: i64,
    pub source: i64,
    pub original: bool,
}
pub fn receipts(
    c: &Connection,
    bot: i64,
    records: &[structured_store::Record],
) -> rusqlite::Result<Vec<Receipt>> {
    let mut q=c.prepare("SELECT artifact_id,source_run,content_digest FROM local_grounded_report_receipts WHERE bot_id=? ORDER BY artifact_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    Ok(rows
        .into_iter()
        .filter_map(|(artifact, source, digest)| {
            records
                .iter()
                .find(|r| r.id == artifact && r.bot == bot)
                .map(|r| Receipt {
                    artifact,
                    source,
                    original: r.revision == 1
                        && crate::library::digest(r.content.encode().as_bytes()) == digest,
                })
        })
        .collect())
}
#[derive(Default)]
pub struct Panel {
    pub source: Option<Run>,
    pub mode: Mode,
    pub excerpt: TextEdit,
    pub note: TextEdit,
    pub review: Option<(Review, Instant)>,
    pub receipts: Vec<Receipt>,
}
impl State {
    pub fn select_report_source(&mut self, source: &Run) {
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || source.bot != self.active_bot_id()
            || source.chat != self.current().id
            || self.current().archived
            || !self.runs.contains(source)
            || body(source).is_none()
        {
            return;
        }
        self.grounded_report.source = Some(source.clone());
        self.grounded_report.excerpt.replace_text("");
        self.grounded_report.note.replace_text("");
        self.grounded_report.review = None;
    }
    pub fn review_grounded_report(&mut self) {
        self.grounded_report.review = None;
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        let p = &self.grounded_report;
        let Some(source) = &p.source else {
            return;
        };
        let result = preview(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            source,
            p.mode,
            p.excerpt.text.trim(),
            p.note.text.trim(),
        );
        match result {
            Ok(r) => {
                self.grounded_report.review = Some((r, Instant::now() + Duration::from_secs(300)))
            }
            Err(_) => {
                self.table_notice = Some(
                    "Report review unavailable: exact approved source, excerpt or scope invalid."
                        .into(),
                )
            }
        }
    }
    pub fn save_grounded_report(&mut self) {
        let Some((r, until)) = self.grounded_report.review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
            || Instant::now() >= until
            || self.grounded_report.source.as_ref() != Some(&r.source)
            || self.grounded_report.mode != r.mode
            || self.grounded_report.excerpt.text.trim() != r.excerpt
            || self.grounded_report.note.text.trim() != r.note
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, r.bot, r.chat, &r));
        if result.is_ok() {
            self.grounded_report = Panel::default();
        }
        self.refresh_tables();
        self.table_notice=Some(if result.is_ok(){"Reviewed evidence brief saved as an editable structured document. No source fetched."}else{"Report save rejected: changed source, scope or capacity."}.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{runs::Decision, storage::Store};
    #[test]
    fn grounded_report_exact_excerpt_scope_review_and_reopen() {
        let path = std::env::temp_dir().join(format!(
            "tara-grounded-report-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        s.draft_for(chat)
            .replace_text("/read-web https://example.com/research");
        assert!(s.send_draft());
        let pending = s.runs[0].clone();
        assert_eq!(pending.status, Status::AwaitingApproval);
        s.decide_run(&pending, Decision::Approve);
        let store = s.store.as_mut().unwrap();
        let runs::Execution::Tool { run, claim } = store.execute_run().unwrap() else {
            panic!("expected synthetic tool claim")
        };
        let result = format!(
            "Source: {}\nUntrusted retrieved text (not rendered or executed):\nFirst synthetic observation. Unselected private fixture remainder.",
            run.payload
        );
        store
            .finish_run(run.id, &claim, &Ok(result), false)
            .unwrap();
        let source = store.runs().unwrap().remove(0);
        assert!(
            preview(
                store.connection(),
                bot,
                chat,
                &pending,
                Mode::Research,
                "First synthetic observation.",
                ""
            )
            .is_err()
        );
        assert!(
            preview(
                store.connection(),
                bot + 1,
                chat,
                &source,
                Mode::Research,
                "First synthetic observation.",
                ""
            )
            .is_err()
        );
        assert!(
            preview(
                store.connection(),
                bot,
                chat + 1,
                &source,
                Mode::Research,
                "First synthetic observation.",
                ""
            )
            .is_err()
        );
        assert!(
            preview(
                store.connection(),
                bot,
                chat,
                &source,
                Mode::Research,
                "Invented claim",
                ""
            )
            .is_err()
        );
        s.refresh_runs();
        s.open_section(Section::Spaces);
        s.select_report_source(&source);
        s.grounded_report.mode = Mode::Market;
        s.grounded_report
            .excerpt
            .replace_text("First synthetic observation.");
        s.grounded_report.note.replace_text("User hypothesis only.");
        s.review_grounded_report();
        assert!(s.grounded_report.review.is_some());
        assert!(s.structured_artifacts.is_empty());
        s.grounded_report.note.replace_text("Changed note.");
        s.save_grounded_report();
        assert!(s.structured_artifacts.is_empty());
        s.grounded_report.note.replace_text("User hypothesis only.");
        s.review_grounded_report();
        s.save_grounded_report();
        let artifact = s.structured_artifacts[0].clone();
        let encoded = artifact.content.encode();
        assert!(
            encoded.contains("First synthetic observation.")
                && encoded.contains("User hypothesis only.")
                && encoded.contains("unverified")
        );
        assert!(!encoded.contains("Unselected private fixture remainder"));
        assert!(s.grounded_report.receipts[0].original);
        s.save_grounded_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.structured_artifacts[0], artifact);
        assert!(s.grounded_report.receipts[0].original);
        let mut changed = artifact.content.clone();
        if let Content::Document(d) = &mut changed {
            d.title = "Edited brief".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&artifact), &changed)
            .unwrap();
        s.refresh_tables();
        assert!(!s.grounded_report.receipts[0].original);
        assert_eq!(s.store.as_ref().unwrap().runs().unwrap().len(), 1);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
