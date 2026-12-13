//! Deterministic local budget report from an explicitly selected saved expense table.
use crate::{
    app::State,
    budget_variance::{self, BudgetCategory},
    document_block_model::{BlockKind, Document, DocumentBlock},
    structured_store::{self, Content},
    table_store::{self, Table},
    workspace::Section,
};
use rusqlite::{Connection, Transaction, params};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub source: Table,
    pub content: Content,
    pub source_digest: String,
}
pub fn eligible(t: &Table) -> bool {
    t.formulas.is_none()
        && t.data.columns == ["Category", "Currency", "Planned cents", "Actual cents"]
        && !t.data.rows.is_empty()
        && t.data.rows.len() <= 100
}
fn cents(s: &str) -> rusqlite::Result<i64> {
    let n = s.parse::<i64>().map_err(|_| invalid())?;
    if n < 0 || n.to_string() != s {
        return Err(invalid());
    }
    Ok(n)
}
fn display(v: Option<i64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "Unknown".into())
}
pub fn preview(c: &Connection, bot: i64, chat: i64, source: &Table) -> rusqlite::Result<Review> {
    if source.bot!=bot||!eligible(source)||!table_store::list(c,bot)?.contains(source)||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let currency = &source.data.rows[0][1];
    let mut categories = vec![];
    for row in &source.data.rows {
        if &row[1] != currency
            || row[0].trim() != row[0]
            || !crate::intelligence::safe_identity(&row[0])
        {
            return Err(invalid());
        }
        categories.push(BudgetCategory {
            name: &row[0],
            planned_cents: cents(&row[2])?,
            actual_cents: if row[3].is_empty() {
                None
            } else {
                Some(cents(&row[3])?)
            },
        });
    }
    let b = budget_variance::compare_budget(currency, &categories).map_err(|_| invalid())?;
    let source_digest = crate::library::digest(
        serde_json::to_vec(&(&source.title, &source.data.columns, &source.data.rows))
            .unwrap()
            .as_slice(),
    );
    let mut blocks = vec![];
    let mut push = |kind, text: String| {
        blocks.push(DocumentBlock {
            id: blocks.len() as i64 + 1,
            kind,
            text,
        })
    };
    push(BlockKind::Heading, "Scope".into());
    push(
        BlockKind::Paragraph,
        format!(
            "Local user-supplied expense table #{} revision {}. SHA-256: {}. All amounts are integer cents in the single user-specified currency label {}. No exchange rate, bank verification or financial recommendation.",
            source.id, source.revision, source_digest, currency
        ),
    );
    push(BlockKind::Heading, "Budget totals".into());
    push(
        BlockKind::Paragraph,
        format!(
            "Planned total: {}\nKnown actual subtotal: {}\nMissing actual categories: {}\nComplete actual total: {}\nTotal variance (actual minus planned): {}",
            b.planned_total_cents,
            b.known_actual_cents,
            b.missing_actuals,
            display(b.actual_total_cents),
            display(b.variance_cents)
        ),
    );
    push(BlockKind::Heading, "Category detail (cents)".into());
    let detail = b
        .categories
        .iter()
        .map(|r| {
            format!(
                "{} — planned {} | actual {} | variance {}",
                r.category.name,
                r.category.planned_cents,
                display(r.category.actual_cents),
                display(r.variance_cents)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    push(BlockKind::Paragraph, detail);
    let content = Content::Document(Document {
        title: format!(
            "Local budget variance · table #{} r{}",
            source.id, source.revision
        ),
        blocks,
    });
    content.validate().map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        source: source.clone(),
        content,
        source_digest,
    })
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_budget_report_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,source_table INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_digest TEXT NOT NULL CHECK(length(source_digest)=64),content_digest TEXT NOT NULL CHECK(length(content_digest)=64));")
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, &r.source)? != *r {
        return Err(invalid());
    }
    structured_store::save(tx, bot, chat, None, &r.content)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_budget_report_receipts VALUES(?,?,?,?,?,?)",
        params![
            id,
            bot,
            r.source.id,
            r.source.revision,
            r.source_digest,
            crate::library::digest(r.content.encode().as_bytes())
        ],
    )?;
    Ok(id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub artifact: i64,
    pub source: i64,
    pub revision: i64,
    pub original: bool,
    pub current: bool,
}
pub fn receipts(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Receipt>> {
    let docs = structured_store::list(c, bot)?;
    let tables = table_store::list(c, bot)?;
    let mut q=c.prepare("SELECT artifact_id,source_table,source_revision,source_digest,content_digest FROM local_budget_report_receipts WHERE bot_id=? ORDER BY artifact_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    Ok(rows
        .into_iter()
        .map(|(artifact, source, revision, digest, content)| Receipt {
            artifact,
            source,
            revision,
            original: docs.iter().any(|d| {
                d.id == artifact
                    && d.revision == 1
                    && crate::library::digest(d.content.encode().as_bytes()) == content
            }),
            current: tables.iter().any(|t| {
                t.id == source
                    && t.revision == revision
                    && eligible(t)
                    && crate::library::digest(
                        serde_json::to_vec(&(&t.title, &t.data.columns, &t.data.rows))
                            .unwrap()
                            .as_slice(),
                    ) == digest
            }),
        })
        .collect())
}
impl State {
    pub fn review_budget_report(&mut self, t: &Table) {
        self.budget_report_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || !self.tables.contains(t)
        {
            return;
        }
        match preview(self.store.as_ref().unwrap().connection(),self.active_bot_id(),self.current().id,t){
            Ok(r)=>self.budget_report_review=Some((r,Instant::now()+Duration::from_secs(300))),
            Err(_)=>self.table_notice=Some("Invalid expense table: require one explicit currency, unique categories and nonnegative integer cents. Unknown actual is empty.".into()),
        }
    }
    pub fn save_budget_report(&mut self) {
        let Some((r, until)) = self.budget_report_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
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
            .intelligence_write(|tx| save(tx, r.bot, r.chat, &r))
            .is_ok();
        self.refresh_tables();
        self.table_notice = Some(
            if ok {
                "Reviewed local budget report saved as a structured document. Source unchanged."
            } else {
                "Budget source changed or capacity reached; review again."
            }
            .into(),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{artifact_table::ArtifactTable, storage::Store};
    #[test]
    fn reviewed_budget_missing_actual_exact_totals_and_source_fence() {
        let path = std::env::temp_dir().join(format!(
            "tara-budget-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let table = ArtifactTable::new(
            ["Category", "Currency", "Planned cents", "Actual cents"]
                .map(String::from)
                .to_vec(),
            vec![
                vec!["A".into(), "USD".into(), "100".into(), "0".into()],
                vec!["B".into(), "USD".into(), "200".into(), "".into()],
            ],
        )
        .unwrap();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, None, "Synthetic budget", &table, None)
            .unwrap();
        s.open_section(Section::Spaces);
        let t = s.tables[0].clone();
        s.review_budget_report(&t);
        let text = s.budget_report_review.as_ref().unwrap().0.content.encode();
        assert!(
            text.contains("Planned total: 300")
                && text.contains("Known actual subtotal: 0")
                && text.contains("Complete actual total: Unknown")
                && text.contains("Total variance (actual minus planned): Unknown")
        );
        s.save_budget_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert_eq!(s.tables[0], t);
        s.review_budget_report(&t);
        let mut revised = table.clone();
        revised.rows[1][3] = "250".into();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&t), &t.title, &revised, None)
            .unwrap();
        s.save_budget_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        s.refresh_tables();
        let updated = s.tables[0].clone();
        s.review_budget_report(&updated);
        let text = s.budget_report_review.as_ref().unwrap().0.content.encode();
        assert!(
            text.contains("Complete actual total: 250")
                && text.contains("Total variance (actual minus planned): -50")
        );
        s.save_budget_report();
        assert_eq!(s.structured_artifacts.len(), 2);
        assert!(
            !s.budget_report_receipts
                .iter()
                .find(|r| r.revision == 1)
                .unwrap()
                .current
        );
        assert!(
            s.budget_report_receipts
                .iter()
                .find(|r| r.revision == 2)
                .unwrap()
                .current
        );
        let mut invalid = updated.data.clone();
        invalid.rows[1][1] = "EUR".into();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&updated), &updated.title, &invalid, None)
            .unwrap();
        s.refresh_tables();
        s.review_budget_report(&s.tables[0].clone());
        assert!(s.budget_report_review.is_none());
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.budget_report_receipts.len(), 2);
        assert!(
            s.budget_report_receipts
                .iter()
                .all(|r| r.original && !r.current)
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
