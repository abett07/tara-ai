//! Reviewed local document projections. No execution, transmission or provider access.
use crate::{
    app::State,
    document_block_model::{BlockKind, Document, DocumentBlock},
    structured_store::{self, Content, Record},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Meeting,
    Invoice,
}
impl Kind {
    pub const ALL: &'static [Self] = &[Self::Meeting, Self::Invoice];
    pub fn label(self) -> &'static str {
        match self {
            Self::Meeting => "Meeting notes and action items",
            Self::Invoice => "Local invoice draft",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Meeting => "meeting",
            Self::Invoice => "invoice",
        }
    }
    pub fn guidance(self) -> &'static str {
        match self {
            Self::Invoice => {
                "JSON: invoice_ref, seller, customer, currency, issue_date, optional due_date, lines [{description,quantity,unit_minor}], optional tax_minor. Nonnegative integer minor units; positive integer quantity. Tax is unknown when omitted. No issuance or payment."
            }
            Self::Meeting => {
                "JSON: source_id, excerpts [{block_id,text}], actions [{text,role,due}]. Exact source excerpts; role and ISO civil due date optional. User action items only, no assignments."
            }
        }
    }
    pub fn example(self) -> &'static str {
        match self {
            Self::Invoice => {
                r#"{"invoice_ref":"Example-1","seller":"Example seller","customer":"Example customer","currency":"USD","issue_date":"2027-01-01","due_date":null,"lines":[{"description":"Example service","quantity":2,"unit_minor":1500}],"tax_minor":null}"#
            }
            Self::Meeting => {
                r#"{"source_id":1,"excerpts":[{"block_id":1,"text":"Exact excerpt"}],"actions":[{"text":"Review next step","role":null,"due":null}]}"#
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: i64,
    pub revision: i64,
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub kind: Kind,
    pub raw: String,
    pub title: String,
    pub content: Content,
    pub links: Vec<Link>,
}
fn valid(s: &str, max: usize, multi: bool) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.len() <= max
        && s.chars()
            .all(|c| !c.is_control() || (multi && matches!(c, '\n' | '\t')))
        && crate::intelligence::safe_identity(s)
}
fn date(s: &str) -> bool {
    s.parse::<jiff::civil::Date>()
        .is_ok_and(|d| d.to_string() == s && (1970..=2100).contains(&d.year()))
}
fn link(d: &Record) -> Link {
    Link {
        id: d.id,
        revision: d.revision,
        digest: crate::library::digest(d.content.encode().as_bytes()),
    }
}
fn exact_excerpt(docs: &[Record], id: i64, block: i64, excerpt: &str) -> rusqlite::Result<Link> {
    if !valid(excerpt, 2000, true) {
        return Err(invalid());
    }
    let doc = docs.iter().find(|d| d.id == id).ok_or_else(invalid)?;
    let Content::Document(d) = &doc.content else {
        return Err(invalid());
    };
    if !d
        .blocks
        .iter()
        .any(|b| b.id == block && b.text.contains(excerpt))
    {
        return Err(invalid());
    }
    Ok(link(doc))
}
fn reference(l: &Link) -> String {
    format!("Document #{} r{} · SHA-256 {}", l.id, l.revision, l.digest)
}
fn paragraph(blocks: &mut Vec<DocumentBlock>, text: String) {
    blocks.push(DocumentBlock {
        id: blocks.len() as i64 + 1,
        kind: BlockKind::Paragraph,
        text,
    });
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Excerpt {
    block_id: i64,
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    text: String,
    role: Option<String>,
    due: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Meeting {
    source_id: i64,
    excerpts: Vec<Excerpt>,
    actions: Vec<Action>,
}
fn meeting(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    let m: Meeting = serde_json::from_str(raw).map_err(|_| invalid())?;
    if m.excerpts.is_empty() || m.excerpts.len() > 20 || m.actions.len() > 20 {
        return Err(invalid());
    }
    let mut links = vec![];
    let mut seen = std::collections::BTreeSet::new();
    paragraph(blocks,"Supplied meeting notes; selected quotations are unverified. No recording, transcription service or external assignment.".into());
    for e in m.excerpts {
        if !seen.insert((e.block_id, e.text.clone())) {
            return Err(invalid());
        }
        let l = exact_excerpt(docs, m.source_id, e.block_id, &e.text)?;
        paragraph(
            blocks,
            format!(
                "Selected excerpt · {} · block #{}\n{}",
                reference(&l),
                e.block_id,
                e.text
            ),
        );
        if !links.contains(&l) {
            links.push(l);
        }
    }
    paragraph(
        blocks,
        "User-entered action items (not inferred from source or assigned):".into(),
    );
    if m.actions.is_empty() {
        paragraph(blocks, "No action items supplied.".into());
    }
    for a in m.actions {
        if !valid(&a.text, 1000, true)
            || a.role.as_ref().is_some_and(|v| !valid(v, 120, false))
            || a.due.as_ref().is_some_and(|v| !date(v))
        {
            return Err(invalid());
        }
        paragraph(
            blocks,
            format!(
                "{}\nResponsible role: {}\nCivil due date: {}",
                a.text,
                a.role.as_deref().unwrap_or("Not supplied"),
                a.due.as_deref().unwrap_or("Not supplied")
            ),
        );
    }
    Ok(links)
}
fn currency(s: &str) -> bool {
    s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvoiceLine {
    description: String,
    quantity: i64,
    unit_minor: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invoice {
    invoice_ref: String,
    seller: String,
    customer: String,
    currency: String,
    issue_date: String,
    due_date: Option<String>,
    lines: Vec<InvoiceLine>,
    tax_minor: Option<i64>,
}
fn invoice(raw: &str, blocks: &mut Vec<DocumentBlock>) -> rusqlite::Result<Vec<Link>> {
    let v: Invoice = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !valid(&v.invoice_ref, 80, false)
        || !valid(&v.seller, 160, false)
        || !valid(&v.customer, 160, false)
        || !currency(&v.currency)
        || !date(&v.issue_date)
        || v.due_date
            .as_ref()
            .is_some_and(|d| !date(d) || d < &v.issue_date)
        || v.lines.is_empty()
        || v.lines.len() > 40
        || v.tax_minor.is_some_and(|n| n < 0)
    {
        return Err(invalid());
    }
    paragraph(
        blocks,
        format!(
            "UNISSUED LOCAL INVOICE DRAFT — supplied labels and amounts, not verified billing or tax advice. No delivery, settlement or payment.\nReference: {}\nSeller: {}\nCustomer: {}\nCurrency label: {} (integer minor units; no currency conversion)\nIssue date (proposed): {}\nDue date: {}",
            v.invoice_ref,
            v.seller,
            v.customer,
            v.currency,
            v.issue_date,
            v.due_date.as_deref().unwrap_or("Not supplied")
        ),
    );
    let mut subtotal = 0i64;
    for (i, l) in v.lines.iter().enumerate() {
        if !valid(&l.description, 500, true) || l.quantity <= 0 || l.unit_minor < 0 {
            return Err(invalid());
        }
        let total = l.quantity.checked_mul(l.unit_minor).ok_or_else(invalid)?;
        subtotal = subtotal.checked_add(total).ok_or_else(invalid)?;
        paragraph(
            blocks,
            format!(
                "Line {} · {}\nQuantity: {} · Unit minor units: {} · Line total minor units: {}",
                i + 1,
                l.description,
                l.quantity,
                l.unit_minor,
                total
            ),
        );
    }
    let totals = match v.tax_minor {
        Some(t) => format!(
            "Subtotal minor units: {subtotal}\nSupplied tax minor units: {t}\nTotal including supplied tax minor units: {}",
            subtotal.checked_add(t).ok_or_else(invalid)?
        ),
        None => format!(
            "Subtotal minor units: {subtotal}\nTax: Unknown (not supplied)\nTotal including tax: Unknown"
        ),
    };
    paragraph(blocks, totals);
    Ok(vec![])
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    kind: Kind,
    title: &str,
    raw: &str,
) -> rusqlite::Result<Review> {
    if !valid(title,110,false)||raw.len()>65536||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let docs = structured_store::list(c, bot)?;
    let mut blocks = vec![];
    let links = match kind {
        Kind::Meeting => meeting(&docs, raw, &mut blocks)?,
        Kind::Invoice => invoice(raw, &mut blocks)?,
    };
    let content = Content::Document(Document {
        title: format!("{} · {}", kind.label(), title),
        blocks,
    });
    content.validate().map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        kind,
        raw: raw.into(),
        title: title.into(),
        content,
        links,
    })
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_reviewed_report_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,kind TEXT NOT NULL,input_digest TEXT NOT NULL CHECK(length(input_digest)=64),content_digest TEXT NOT NULL CHECK(length(content_digest)=64),links TEXT NOT NULL CHECK(length(links)<=16384),link_count INTEGER NOT NULL CHECK(link_count BETWEEN 0 AND 40));")
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, r.kind, &r.title, &r.raw)? != *r {
        return Err(invalid());
    }
    structured_store::save(tx, bot, chat, None, &r.content)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_reviewed_report_receipts VALUES(?,?,?,?,?,?,?,?)",
        params![
            id,
            bot,
            chat,
            r.kind.key(),
            crate::library::digest(r.raw.as_bytes()),
            crate::library::digest(r.content.encode().as_bytes()),
            serde_json::to_string(&r.links).map_err(|_| invalid())?,
            r.links.len()
        ],
    )?;
    Ok(id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub artifact: i64,
    pub kind: String,
    pub original: bool,
    pub links: usize,
    pub current: usize,
}
pub fn receipts(c: &Connection, bot: i64, docs: &[Record]) -> rusqlite::Result<Vec<Receipt>> {
    let mut q=c.prepare("SELECT artifact_id,kind,content_digest,links,link_count FROM local_reviewed_report_receipts WHERE bot_id=? ORDER BY artifact_id LIMIT 65")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, usize>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Err(invalid());
    }
    let mut out = vec![];
    for (id, kind, digest, raw, n) in rows {
        if !Kind::ALL.iter().any(|k| k.key() == kind) || raw.len() > 16384 || n > 40 {
            return Err(invalid());
        }
        let links: Vec<Link> = serde_json::from_str(&raw).map_err(|_| invalid())?;
        let mut seen = std::collections::BTreeSet::new();
        if links.len() != n
            || links.iter().any(|l| {
                l.id <= 0
                    || l.revision <= 0
                    || l.digest.len() != 64
                    || !l
                        .digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    || !seen.insert(l.id)
            })
        {
            return Err(invalid());
        }
        let original = docs.iter().any(|d| {
            d.id == id
                && d.bot == bot
                && d.revision == 1
                && crate::library::digest(d.content.encode().as_bytes()) == digest
        });
        let current = links
            .iter()
            .filter(|l| docs.iter().any(|d| d.bot == bot && link(d) == **l))
            .count();
        out.push(Receipt {
            artifact: id,
            kind,
            original,
            links: n,
            current,
        });
    }
    Ok(out)
}
#[derive(Default)]
pub struct Panel {
    pub kind: Option<Kind>,
    pub title: TextEdit,
    pub input: TextEdit,
    pub review: Option<(Review, Instant)>,
    pub receipts: Vec<Receipt>,
}
impl Panel {
    pub fn clear_draft(&mut self) {
        self.kind = None;
        self.title.replace_text("");
        self.input.replace_text("");
        self.review = None;
    }
}
impl State {
    pub fn begin_local_report(&mut self, kind: Kind) {
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        self.local_report.clear_draft();
        self.local_report.kind = Some(kind);
        self.local_report.title.replace_text("Local draft");
        self.local_report.input.replace_text(kind.example());
    }
    pub fn review_local_report(&mut self) {
        self.local_report.review = None;
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        let Some(kind) = self.local_report.kind else {
            return;
        };
        match preview(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            kind,
            self.local_report.title.text.trim(),
            &self.local_report.input.text,
        ) {
            Ok(r) => {
                self.local_report.review = Some((r, Instant::now() + Duration::from_secs(300)))
            }
            Err(_) => {
                self.table_notice =
                    Some("Local report input or source invalid. Nothing saved.".into())
            }
        }
    }
    pub fn save_local_report(&mut self) {
        let Some((r, until)) = self.local_report.review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || self.active_bot_id() != r.bot
            || self.current().id != r.chat
            || self.local_report.kind != Some(r.kind)
            || self.local_report.title.text.trim() != r.title
            || self.local_report.input.text != r.raw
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
        if ok {
            self.local_report.clear_draft();
        }
        self.refresh_tables();
        self.table_notice = Some(
            if ok {
                "Reviewed local report saved. No external action."
            } else {
                "Report or source changed; review again."
            }
            .into(),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Store;
    #[test]
    fn invoice_checked_totals_missing_tax_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-invoice-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let raw = Kind::Invoice.example();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::Invoice, "Example", raw).unwrap();
        let text = r.content.encode();
        assert!(
            text.contains("Subtotal minor units: 3000")
                && text.contains("Total including tax: Unknown")
        );
        let known = raw.replace("null}", "0}");
        assert!(
            preview(c, bot, chat, Kind::Invoice, "Example", &known)
                .unwrap()
                .content
                .encode()
                .contains("Total including supplied tax minor units: 3000")
        );
        for bad in [
            raw.replace("1500", "9223372036854775807"),
            raw.replace("1500", "-1"),
            raw.replace("1500", "1.5"),
            raw.replace("\"quantity\":2", "\"quantity\":0"),
            raw.replace("USD", "usd"),
            raw.replace("2027-01-01", "2027-02-30"),
            raw.replace("\"due_date\":null", "\"due_date\":\"2026-12-31\""),
            raw.replace("\"tax_minor\":null", "\"tax_minor\":9223372036854775807"),
        ] {
            assert!(
                preview(c, bot, chat, Kind::Invoice, "Example", &bad).is_err(),
                "{bad}"
            );
        }
        assert!(preview(c, bot, chat + 1, Kind::Invoice, "Example", raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Invoice);
        s.review_local_report();
        assert!(s.local_report.review.is_some());
        s.local_report.input.replace_text(&known);
        s.save_local_report();
        assert!(s.structured_artifacts.is_empty());
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert_eq!(s.local_report.receipts[0].kind, "invoice");
        assert!(s.local_report.receipts[0].original);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.local_report.receipts.len(), 1);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn meeting_exact_review_source_change_and_restart() {
        let path = std::env::temp_dir().join(format!(
            "tara-meeting-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let source = Content::Document(Document {
            title: "Synthetic notes".into(),
            blocks: vec![DocumentBlock {
                id: 7,
                kind: BlockKind::Paragraph,
                text: "Selected meeting observation. Unselected remainder.".into(),
            }],
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!({"source_id":doc.id,"excerpts":[{"block_id":7,"text":"Selected meeting observation."}],"actions":[{"text":"User action","role":null,"due":"2027-01-01"}]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        assert!(preview(c, bot + 1, chat, Kind::Meeting, "Notes", &raw).is_err());
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::Meeting,
                "Notes",
                &raw.replace("Selected meeting observation.", "Invented")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::Meeting,
                "Notes",
                &raw.replace("2027-01-01", "2027-02-30")
            )
            .is_err()
        );
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Meeting);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        let r = &s.local_report.review.as_ref().unwrap().0;
        assert!(!r.content.encode().contains("Unselected remainder"));
        s.local_report.title.replace_text("Changed");
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        s.review_local_report();
        let mut edited = source.clone();
        if let Content::Document(d) = &mut edited {
            d.title = "Edited notes".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &edited)
            .unwrap();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 2);
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .schedules()
                .unwrap()
                .valid
                .is_empty()
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.local_report.receipts.len(), 1);
        assert_eq!(s.local_report.receipts[0].current, 1);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
