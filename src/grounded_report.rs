//! Local evidence brief from exact reviewed completed public-text retrievals.
use crate::{
    app::State,
    document_block_model::{BlockKind, Document, DocumentBlock},
    runs::{self, Operation, Run, Status},
    structured_store::{self, Content},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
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
    pub additional: Vec<Selection>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub source: Run,
    pub excerpt: String,
    pub completed: String,
}
pub struct DraftSource {
    pub source: Run,
    pub excerpt: TextEdit,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_grounded_report_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,source_run INTEGER NOT NULL REFERENCES agent_runs(id),source_digest TEXT NOT NULL CHECK(length(source_digest)=64),content_digest TEXT NOT NULL CHECK(length(content_digest)=64)); CREATE TABLE IF NOT EXISTS local_grounded_report_sources(artifact_id INTEGER NOT NULL REFERENCES local_grounded_report_receipts(artifact_id),ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 2 AND 4),source_run INTEGER NOT NULL REFERENCES agent_runs(id),source_digest TEXT NOT NULL CHECK(length(source_digest)=64),PRIMARY KEY(artifact_id,ordinal),UNIQUE(artifact_id,source_run));")?;
    let ready:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('local_grounded_report_receipts') WHERE name='source_count')",[],|r|r.get(0))?;
    if !ready {
        tx.execute_batch("ALTER TABLE local_grounded_report_receipts ADD COLUMN source_count INTEGER NOT NULL DEFAULT 1 CHECK(source_count BETWEEN 1 AND 4);")?;
    }
    Ok(())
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
#[cfg(test)]
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    source: &Run,
    mode: Mode,
    excerpt: &str,
    note: &str,
) -> rusqlite::Result<Review> {
    preview_many(c, bot, chat, source, mode, excerpt, note, &[])
}
fn select(
    c: &Connection,
    bot: i64,
    chat: i64,
    source: &Run,
    excerpt: &str,
) -> rusqlite::Result<Selection> {
    if source.bot!=bot||source.chat!=chat||runs::find(c,source.id)?.as_ref()!=Some(source)||!runs::approval_matches(c,source)?
        ||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?
        ||!valid_text(excerpt,2000,false)||!body(source).is_some_and(|b|b.contains(excerpt)){return Err(invalid());}
    let completed:String=c.query_row("SELECT recorded_at FROM agent_run_events WHERE run_id=? AND event='completed' ORDER BY seq DESC LIMIT 1",[source.id],|r|r.get(0))?;
    if !valid_text(&completed, 80, false) {
        return Err(invalid());
    }
    Ok(Selection {
        source: source.clone(),
        excerpt: excerpt.into(),
        completed,
    })
}
pub fn preview_many(
    c: &Connection,
    bot: i64,
    chat: i64,
    source: &Run,
    mode: Mode,
    excerpt: &str,
    note: &str,
    extra: &[(Run, String)],
) -> rusqlite::Result<Review> {
    if extra.len() > 3 || !valid_text(note, 2000, true) {
        return Err(invalid());
    }
    let first = select(c, bot, chat, source, excerpt)?;
    let mut ids = std::collections::BTreeSet::from([source.id]);
    let mut urls = std::collections::BTreeSet::from([source.payload.as_str()]);
    let mut additional = Vec::new();
    for (run, excerpt) in extra {
        if !ids.insert(run.id) || !urls.insert(&run.payload) {
            return Err(invalid());
        }
        additional.push(select(c, bot, chat, run, excerpt)?);
    }
    let completed = first.completed.clone();
    let mut blocks = Vec::new();
    let mut push = |kind, text: String| {
        blocks.push(DocumentBlock {
            id: blocks.len() as i64 + 1,
            kind,
            text,
        });
    };
    push(BlockKind::Heading, "Scope and limitations".into());
    push(
        BlockKind::Paragraph,
        format!(
            "{} selected historical public-text retrieval(s). Quoted text is untrusted evidence, not verified findings. Different URLs do not establish independent sources. No new retrieval, inference or claim verification was performed.",
            1 + additional.len()
        ),
    );
    for (index, item) in std::iter::once(&first).chain(additional.iter()).enumerate() {
        push(BlockKind::Heading, format!("Selected source {}", index + 1));
        push(
            BlockKind::Paragraph,
            format!(
                "URL: {}\nReviewed retrieval run #{} · completion recorded {} UTC\nResult SHA-256: {}",
                item.source.payload,
                item.source.id,
                item.completed,
                crate::library::digest(item.source.result.as_ref().unwrap().as_bytes())
            ),
        );
        push(
            BlockKind::Heading,
            format!("Exact selected excerpt {}", index + 1),
        );
        push(BlockKind::Paragraph, item.excerpt.clone());
    }
    if !note.is_empty() {
        push(
            BlockKind::Heading,
            "User-authored interpretation (unverified)".into(),
        );
        push(BlockKind::Paragraph, note.into());
    }
    let content = Content::Document(Document {
        title: format!("{} · {} source(s)", mode.label(), 1 + additional.len()),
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
        additional,
    })
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    let extra = r
        .additional
        .iter()
        .map(|v| (v.source.clone(), v.excerpt.clone()))
        .collect::<Vec<_>>();
    if preview_many(
        tx, bot, chat, &r.source, r.mode, &r.excerpt, &r.note, &extra,
    )? != *r
    {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT grounded_report_save")?;
    let result = (|| {
        structured_store::save(tx, bot, chat, None, &r.content)?;
        let id = tx.last_insert_rowid();
        tx.execute(
        "INSERT INTO local_grounded_report_receipts(artifact_id,bot_id,source_run,source_digest,content_digest,source_count) VALUES(?,?,?,?,?,?)",
        params![
            id,
            bot,
            r.source.id,
            crate::library::digest(r.source.result.as_ref().unwrap().as_bytes()),
            crate::library::digest(r.content.encode().as_bytes()),
            r.additional.len()+1
        ],
    )?;
        for (i, v) in r.additional.iter().enumerate() {
            tx.execute(
                "INSERT INTO local_grounded_report_sources VALUES(?,?,?,?)",
                params![
                    id,
                    i + 2,
                    v.source.id,
                    crate::library::digest(v.source.result.as_ref().unwrap().as_bytes())
                ],
            )?;
        }
        Ok(id)
    })();
    match result {
        Ok(id) => {
            tx.execute_batch("RELEASE grounded_report_save")?;
            Ok(id)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO grounded_report_save; RELEASE grounded_report_save")?;
            Err(e)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub artifact: i64,
    pub sources: Vec<i64>,
    pub original: bool,
    pub sources_intact: bool,
    pub retained_original: bool,
}
// Receipt fields must match the exact retained original, not an edited current
// document. The original is inert evidence, never a fresh retrieval or approval.
fn original_selections(
    doc: &Document,
    links: &[(i64, String)],
) -> rusqlite::Result<Vec<(String, String, String)>> {
    let n = links.len();
    if !(1..=4).contains(&n) || !(doc.blocks.len() == 2 + 4 * n || doc.blocks.len() == 4 + 4 * n) {
        return Err(invalid());
    }
    let mut out = vec![];
    for (i, (id, digest)) in links.iter().enumerate() {
        let b = &doc.blocks[2 + 4 * i..6 + 4 * i];
        if b[0].kind != BlockKind::Heading
            || b[0].text != format!("Selected source {}", i + 1)
            || b[1].kind != BlockKind::Paragraph
            || b[2].kind != BlockKind::Heading
            || b[2].text != format!("Exact selected excerpt {}", i + 1)
            || b[3].kind != BlockKind::Paragraph
            || !valid_text(&b[3].text, 2000, false)
        {
            return Err(invalid());
        }
        let lines = b[1].text.lines().collect::<Vec<_>>();
        if lines.len() != 3 || lines[2] != format!("Result SHA-256: {digest}") {
            return Err(invalid());
        }
        let url = lines[0].strip_prefix("URL: ").ok_or_else(invalid)?;
        let completed = lines[1]
            .strip_prefix(&format!(
                "Reviewed retrieval run #{id} · completion recorded "
            ))
            .and_then(|v| v.strip_suffix(" UTC"))
            .ok_or_else(invalid)?;
        if !valid_text(url, 1024, false)
            || !valid_text(completed, 80, false)
            || out.iter().any(|(u, _, _)| u == url)
        {
            return Err(invalid());
        }
        out.push((url.to_owned(), completed.to_owned(), b[3].text.clone()));
    }
    Ok(out)
}
pub fn receipts(
    c: &Connection,
    bot: i64,
    records: &[structured_store::Record],
) -> rusqlite::Result<Vec<Receipt>> {
    use crate::reviewed_local_report::{digest_valid, retained_document};
    if structured_store::list(c, bot)? != records {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT r.artifact_id,r.bot_id,r.source_run,r.content_digest,r.source_count,r.source_digest FROM local_grounded_report_receipts r LEFT JOIN local_structured_artifacts a ON a.id=r.artifact_id WHERE r.bot_id=?1 OR a.bot_id=?1 ORDER BY r.artifact_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, usize>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    let mut result = vec![];
    for (artifact, owner, source, digest, count, first_digest) in rows {
        let r = records
            .iter()
            .find(|r| r.id == artifact && r.bot == bot)
            .ok_or_else(invalid)?;
        if artifact <= 0
            || owner != bot
            || source <= 0
            || !digest_valid(&digest)
            || !digest_valid(&first_digest)
            || !(1..=4).contains(&count)
        {
            return Err(invalid());
        }
        let mut q=c.prepare("SELECT ordinal,source_run,source_digest FROM local_grounded_report_sources WHERE artifact_id=? ORDER BY ordinal LIMIT 4")?;
        let extra = q
            .query_map([artifact], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if extra.len() + 1 != count {
            return Err(invalid());
        }
        let mut links = vec![(source, first_digest)];
        for (i, (ordinal, id, hash)) in extra.into_iter().enumerate() {
            if ordinal != i as i64 + 2
                || id <= 0
                || !digest_valid(&hash)
                || links.iter().any(|(old, _)| *old == id)
            {
                return Err(invalid());
            }
            links.push((id, hash));
        }
        let retained_original = retained_document(c, bot, records, artifact, 1, &digest)?;
        let selections = if retained_original {
            let raw:String=c.query_row("SELECT content FROM local_structured_versions WHERE artifact_id=? AND bot_id=? AND revision=1",params![artifact,bot],|r|r.get(0))?;
            let Content::Document(doc) = Content::parse(&raw).map_err(|_| invalid())? else {
                return Err(invalid());
            };
            Some(original_selections(&doc, &links)?)
        } else {
            None
        };
        let mut sources_intact = true;
        let mut chat = None;
        let mut urls = std::collections::BTreeSet::new();
        for (i, (id, hash)) in links.iter().enumerate() {
            let Some(run) = runs::find(c, *id)? else {
                sources_intact = false;
                continue;
            };
            if run.bot != bot
                || run.chat <= 0
                || chat.is_some_and(|old| old != run.chat)
                || !urls.insert(run.payload.clone())
            {
                return Err(invalid());
            }
            chat = Some(run.chat);
            let chat_owner: Option<i64> = c
                .query_row("SELECT bot_id FROM chats WHERE id=?", [run.chat], |r| {
                    r.get(0)
                })
                .optional()?;
            if chat_owner.is_some_and(|o| o != bot) {
                return Err(invalid());
            }
            let completed:Option<String>=c.query_row("SELECT recorded_at FROM agent_run_events WHERE run_id=? AND event='completed' ORDER BY seq DESC LIMIT 1",[id],|r|r.get(0)).optional()?;
            let matches_selection = selections.as_ref().is_none_or(|v| {
                let (url, time, excerpt) = &v[i];
                run.payload == *url
                    && completed.as_ref() == Some(time)
                    && body(&run).is_some_and(|b| b.contains(excerpt))
            });
            sources_intact &= body(&run).is_some()
                && runs::approval_matches(c, &run)?
                && completed.as_ref().is_some_and(|t| valid_text(t, 80, false))
                && run
                    .result
                    .as_ref()
                    .is_some_and(|t| crate::library::digest(t.as_bytes()) == *hash)
                && matches_selection;
        }
        result.push(Receipt {
            artifact,
            sources: links.into_iter().map(|(id, _)| id).collect(),
            sources_intact,
            original: retained_original && r.revision == 1,
            retained_original,
        });
    }
    Ok(result)
}
#[derive(Default)]
pub struct Panel {
    pub source: Option<Run>,
    pub additional: Vec<DraftSource>,
    discarded_edit: TextEdit,
    pub mode: Mode,
    pub excerpt: TextEdit,
    pub note: TextEdit,
    pub review: Option<(Review, Instant)>,
    pub nonce: Option<String>,
    pub receipts: Vec<Receipt>,
}
impl Panel {
    pub fn clear_review(&mut self) {
        self.review = None;
        self.nonce = None;
    }
    pub fn comparison_edit(&mut self, id: i64) -> &mut TextEdit {
        match self.additional.iter_mut().find(|v| v.source.id == id) {
            Some(v) => &mut v.excerpt,
            None => &mut self.discarded_edit,
        }
    }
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
        self.grounded_report.additional.clear();
        self.grounded_report.excerpt.replace_text("");
        self.grounded_report.note.replace_text("");
        self.grounded_report.clear_review();
    }
    pub fn add_report_source(&mut self, source: &Run) {
        let p = &self.grounded_report;
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || source.bot != self.active_bot_id()
            || source.chat != self.current().id
            || !self.runs.contains(source)
            || body(source).is_none()
            || p.additional.len() >= 3
            || p.source
                .as_ref()
                .is_none_or(|v| v.id == source.id || v.payload == source.payload)
            || p.additional
                .iter()
                .any(|v| v.source.id == source.id || v.source.payload == source.payload)
        {
            return;
        }
        self.grounded_report.additional.push(DraftSource {
            source: source.clone(),
            excerpt: TextEdit::default(),
        });
        self.grounded_report.clear_review();
    }
    pub fn review_grounded_report(&mut self) {
        self.grounded_report.clear_review();
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        let p = &self.grounded_report;
        let Some(source) = &p.source else {
            return;
        };
        let extra = p
            .additional
            .iter()
            .map(|v| (v.source.clone(), v.excerpt.text.trim().to_owned()))
            .collect::<Vec<_>>();
        let result = preview_many(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            source,
            p.mode,
            p.excerpt.text.trim(),
            p.note.text.trim(),
            &extra,
        );
        match result {
            Ok(r) => {
                let Ok(nonce) = crate::native_session_auth::nonce() else {
                    self.table_notice = Some("Review token unavailable.".into());
                    return;
                };
                self.grounded_report.nonce = Some(nonce);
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
    #[cfg(test)]
    pub fn save_grounded_report(&mut self) {
        if let Some(nonce) = self.grounded_report.nonce.clone() {
            self.confirm_grounded_report(&nonce);
        }
    }
    pub fn confirm_grounded_report(&mut self, nonce: &str) {
        if self.grounded_report.nonce.as_deref() != Some(nonce) {
            return;
        }
        self.grounded_report.nonce = None;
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
            || self.grounded_report.additional.len() != r.additional.len()
            || self
                .grounded_report
                .additional
                .iter()
                .zip(&r.additional)
                .any(|(a, b)| a.source != b.source || a.excerpt.text.trim() != b.excerpt)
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
    fn multi_source_report_individually_reviewed_provenance_and_stale_denial() {
        let path = std::env::temp_dir().join(format!(
            "tara-multi-source-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let mut sources = vec![];
        for i in 1..=2 {
            s.draft_for(chat)
                .replace_text(&format!("/read-web https://example.com/source-{i}"));
            assert!(s.send_draft());
            let pending = s
                .runs
                .iter()
                .find(|r| r.status == Status::AwaitingApproval)
                .unwrap()
                .clone();
            s.decide_run(&pending, Decision::Approve);
            let store = s.store.as_mut().unwrap();
            let runs::Execution::Tool { run, claim } = store.execute_run().unwrap() else {
                panic!("expected synthetic claim")
            };
            let output = format!(
                "Source: {}\nUntrusted retrieved text (not rendered or executed):\nSynthetic observation {i}. Unselected remainder {i}.",
                run.payload
            );
            store
                .finish_run(run.id, &claim, &Ok(output), false)
                .unwrap();
            sources.push(runs::find(store.connection(), run.id).unwrap().unwrap());
            s.refresh_runs();
        }
        let first = &sources[0];
        let second = &sources[1];
        let store = s.store.as_ref().unwrap();
        assert!(
            preview_many(
                store.connection(),
                bot,
                chat,
                first,
                Mode::Research,
                "Synthetic observation 1.",
                "",
                &[(first.clone(), "Synthetic observation 1.".into())]
            )
            .is_err()
        );
        assert!(
            preview_many(
                store.connection(),
                bot,
                chat,
                first,
                Mode::Research,
                "Synthetic observation 1.",
                "",
                &[(second.clone(), "Invented claim".into())]
            )
            .is_err()
        );
        s.open_section(Section::Spaces);
        s.select_report_source(first);
        s.grounded_report
            .excerpt
            .replace_text("Synthetic observation 1.");
        s.add_report_source(second);
        s.add_report_source(second);
        assert_eq!(s.grounded_report.additional.len(), 1);
        s.grounded_report.additional[0]
            .excerpt
            .replace_text("Synthetic observation 2.");
        s.grounded_report
            .note
            .replace_text("User comparison, not verified.");
        s.review_grounded_report();
        let stale = s.grounded_report.nonce.clone().unwrap();
        s.review_grounded_report();
        let fresh = s.grounded_report.nonce.clone().unwrap();
        assert_ne!(stale, fresh);
        s.confirm_grounded_report(&stale);
        assert_eq!(s.grounded_report.nonce.as_deref(), Some(fresh.as_str()));
        assert!(s.structured_artifacts.is_empty());
        assert!(s.grounded_report.review.is_some());
        s.grounded_report.additional[0]
            .excerpt
            .replace_text("Changed");
        s.save_grounded_report();
        assert!(s.structured_artifacts.is_empty());
        s.grounded_report.additional[0]
            .excerpt
            .replace_text("Synthetic observation 2.");
        s.review_grounded_report();
        let reviewed = s.grounded_report.review.as_ref().unwrap().0.clone();
        let store = s.store.as_mut().unwrap();
        // Force failure after the primary receipt has been written, then commit
        // the outer transaction. No partial document, revision or receipt survives.
        store.connection().execute_batch("CREATE TRIGGER fixture_grounded_extra_failure BEFORE INSERT ON local_grounded_report_sources BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        store
            .intelligence_write(|tx| {
                assert!(save(tx, bot, chat, &reviewed).is_err());
                assert!(structured_store::list(tx, bot)?.is_empty());
                for table in [
                    "local_grounded_report_receipts",
                    "local_grounded_report_sources",
                    "local_structured_versions",
                ] {
                    assert_eq!(
                        tx.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                            .get::<_, i64>(0))?,
                        0
                    );
                }
                Ok(())
            })
            .unwrap();
        store
            .connection()
            .execute_batch("DROP TRIGGER fixture_grounded_extra_failure")
            .unwrap();
        let accepted = s.grounded_report.nonce.clone().unwrap();
        s.save_grounded_report();
        s.confirm_grounded_report(&accepted);
        assert_eq!(s.structured_artifacts.len(), 1);
        let artifact = s.structured_artifacts[0].clone();
        let encoded = artifact.content.encode();
        assert!(
            encoded.contains("Synthetic observation 1.")
                && encoded.contains("Synthetic observation 2.")
                && !encoded.contains("Unselected remainder")
        );
        assert_eq!(
            s.grounded_report.receipts[0].sources,
            vec![first.id, second.id]
        );
        assert!(
            s.grounded_report.receipts[0].original && s.grounded_report.receipts[0].sources_intact
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.structured_artifacts[0], artifact);
        assert_eq!(
            s.grounded_report.receipts[0].sources,
            vec![first.id, second.id]
        );
        let store = s.store.as_mut().unwrap();
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "DELETE FROM local_grounded_report_sources WHERE artifact_id=?",
                    [artifact.id],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(receipts(store.connection(), bot, &[artifact]).is_err());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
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
        assert!(
            s.grounded_report.receipts[0].retained_original
                && s.grounded_report.receipts[0].sources_intact
        );
        let con = s.store.as_ref().unwrap().connection();
        let docs = structured_store::list(con, bot).unwrap();
        let original_hash = crate::library::digest(artifact.content.encode().as_bytes());
        let source_hash = crate::library::digest(source.result.as_ref().unwrap().as_bytes());
        con.execute(
            "UPDATE local_grounded_report_receipts SET source_digest=? WHERE artifact_id=?",
            params!["a".repeat(64), artifact.id],
        )
        .unwrap();
        assert!(receipts(con, bot, &docs).is_err());
        con.execute("UPDATE local_grounded_report_receipts SET source_digest=?,bot_id=? WHERE artifact_id=?",params![source_hash,bot+1,artifact.id]).unwrap();
        assert!(receipts(con, bot, &docs).is_err());
        con.execute("UPDATE local_grounded_report_receipts SET bot_id=?,content_digest=? WHERE artifact_id=?",params![bot,"b".repeat(64),artifact.id]).unwrap();
        assert!(receipts(con, bot, &docs).is_err());
        con.execute(
            "UPDATE local_grounded_report_receipts SET content_digest=? WHERE artifact_id=?",
            params![original_hash, artifact.id],
        )
        .unwrap();
        // Existing approval must still match, even when the source bytes survive.
        con.execute(
            "DELETE FROM agent_run_approvals WHERE run_id=?",
            [source.id],
        )
        .unwrap();
        let v = receipts(con, bot, &docs).unwrap().remove(0);
        assert!(v.retained_original && !v.original && !v.sources_intact);
        con.execute_batch("DROP TRIGGER structured_versions_no_delete")
            .unwrap();
        con.execute(
            "DELETE FROM local_structured_versions WHERE artifact_id=? AND revision=1",
            [artifact.id],
        )
        .unwrap();
        let v = receipts(con, bot, &docs).unwrap().remove(0);
        assert!(!v.retained_original && !v.original && !v.sources_intact);
        assert_eq!(s.store.as_ref().unwrap().runs().unwrap().len(), 1);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
