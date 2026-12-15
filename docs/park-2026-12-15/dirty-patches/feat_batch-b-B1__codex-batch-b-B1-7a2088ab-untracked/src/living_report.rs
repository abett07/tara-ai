//! SR-142: bounded editable pages; local snapshots are data, never authority.
//!
//! LEAD HOOKS (not registered by this disjoint contribution):
//! - Add `mod living_report;` in lib.rs. Extend BOTH domain_revision_store's
//!   kind_ok and SQL CHECK/upgrade/readiness to accept KIND, preserving old rows.
//!   No parallel page store or migration is needed. Until then storage denies.
//! - State: keep a Draft, Option<Record> expected head, Option<Review>, and
//!   Option<Opened>. Reuse Spaces' native editor scope checks (live_allowed,
//!   selected unarchived chat, no selection/other editor). Clear review/opened
//!   on any input, scope, source, history or pause change; use a fresh native
//!   session nonce. Display Review::preview and changed_sources before confirm.
//! - Implement Resolver against the SAME Connection/Transaction: resolve only
//!   authorized current local table/document/structured/report records. Validate
//!   retained source history/digest; never resolve from UI supplied snapshots.
//!   For A1 use dashboard interactive_report::open(...,200) and export to pin
//!   exact selection/config/source, never legacy unfiltered widget rows. The
//!   page service separately binds the current pause epoch at review/open.
//! - Native create/edit: preview_edit; source update: preview_refresh; take Review
//!   before confirm in Store::intelligence_write after checkpoint/snapshot check.
//!   Reopen with open; inspect retained revisions with inspect (historical only).
//!   Render Block/Projected as native text/table/metric; text is literal, including
//!   markup-looking strings. No href navigation, evaluation, fetch or new grants.
//! - Add reviewed_file_export::GeneratedSource variant holding Opened. At review
//!   AND write revalidate with export against the exact current head/resolver;
//!   send bytes through existing reviewed exclusive create-new destination path.
//!   Export bytes alone do not authorize writing. Keep full exact JSON review.
//! - Lead serial offline compile/focused/full and disposable native create/edit/
//!   save/reopen/inspect/refresh/export acceptance remain required. Use a project
//!   --inspect-socket, not the framework's default socket. No parity/PASS claim.
use crate::{artifact_table::ArtifactTable, domain_revision_store as store};
use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const KIND: &str = "living_report";
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_BLOCKS: usize = 32;
pub const MAX_SOURCES: usize = 8;
type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Scope,
    Missing,
    Foreign,
    Stale,
    Corrupt,
    Unknown,
    Storage,
    Review,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub bot: i64,
    pub chat: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    TextDocument,
    StructuredDocument,
    Table,
    DashboardReport,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceKey {
    pub kind: SourceKind,
    pub id: i64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}
impl Table {
    fn validate(&self) -> Result<()> {
        ArtifactTable::new(self.columns.clone(), self.rows.clone()).map_err(|_| Error::Invalid)?;
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", deny_unknown_fields)]
pub enum SourceData {
    Text(String),
    Table(Table),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub scope: Scope,
    pub key: SourceKey,
    pub revision: i64,
    /// Canonical exact native saved/export snapshot, not just a projected digest.
    /// This can include A1's full selection and source identity without exposing
    /// excluded columns. The trusted resolver must regenerate it on every read.
    pub evidence: String,
    pub data: SourceData,
    pub digest: String,
}
fn json<T: Serialize>(v: &T) -> Result<String> {
    let raw = serde_json::to_string(v).map_err(|_| Error::Invalid)?;
    if raw.len() > MAX_BYTES {
        return Err(Error::Invalid);
    }
    Ok(raw)
}
fn text(s: &str, max: usize, multiline: bool) -> Result<()> {
    if s.len() > max
        || s.chars()
            .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t')))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}
impl Snapshot {
    /// Adapter constructor, not authorization: only a trusted Resolver establishes
    /// current ownership, scope and native snapshot integrity.
    pub fn new(
        scope: Scope,
        key: SourceKey,
        revision: i64,
        evidence: String,
        data: SourceData,
    ) -> Result<Self> {
        let mut s = Self {
            scope,
            key,
            revision,
            evidence,
            data,
            digest: String::new(),
        };
        s.digest = s.hash()?;
        s.validate(scope)?;
        Ok(s)
    }
    fn hash(&self) -> Result<String> {
        Ok(crate::library::digest(
            json(&(
                self.scope,
                &self.key,
                self.revision,
                &self.evidence,
                &self.data,
            ))?
            .as_bytes(),
        ))
    }
    fn validate(&self, scope: Scope) -> Result<()> {
        if self.scope != scope {
            return Err(Error::Foreign);
        }
        if scope.bot < 0
            || scope.chat < 0
            || self.key.id <= 0
            || self.revision <= 0
            || self.evidence.is_empty()
        {
            return Err(Error::Invalid);
        }
        text(&self.evidence, 128 * 1024, true)?;
        match (&self.key.kind, &self.data) {
            (SourceKind::Table | SourceKind::DashboardReport, SourceData::Table(t)) => {
                t.validate()?
            }
            (SourceKind::TextDocument | SourceKind::StructuredDocument, SourceData::Text(s)) => {
                text(s, 64 * 1024, true)?
            }
            _ => return Err(Error::Invalid),
        }
        if self.hash()? != self.digest {
            return Err(Error::Corrupt);
        }
        Ok(())
    }
}
/// Existing A1 adapter: all selected rows, exact typed selection and reviewed
/// export evidence. No unfiltered fallback and no truncated projection accepted.
/// Resolver should first find the current owned widget by key.id, then call this.
pub fn dashboard_snapshot(
    c: &Connection,
    s: Scope,
    widget: &crate::dashboard_store::Widget,
) -> Result<Snapshot> {
    scope(c, s)?;
    let p = crate::dashboard_store::interactive_report::open(c, s.bot, s.chat, widget, 200)?;
    if p.omitted != 0 || p.rows.len() != p.matched {
        return Err(Error::Invalid);
    }
    let evidence = String::from_utf8(crate::dashboard_store::interactive_report::export(
        c, s.bot, s.chat, &p,
    )?)
    .map_err(|_| Error::Corrupt)?;
    let table = Table {
        columns: p.columns,
        rows: p.rows.into_iter().map(|r| r.cells).collect(),
    };
    Snapshot::new(
        s,
        SourceKey {
            kind: SourceKind::DashboardReport,
            id: widget.id,
        },
        widget.revision,
        evidence,
        SourceData::Table(table),
    )
}
/// Trusted local service boundary. Missing, foreign, corrupt or unknown status
/// must return Err; never synthesize an empty source or fetch a remote resource.
/// The supplied connection binds source and head checks to the write transaction.
pub trait Resolver {
    fn current(&self, c: &Connection, scope: Scope, key: &SourceKey) -> Result<Snapshot>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aggregate {
    Sum,
    Mean,
    Minimum,
    Maximum,
    NumericCount,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", deny_unknown_fields)]
pub enum View {
    Link,
    Text,
    Table,
    Metric {
        column: String,
        aggregate: Aggregate,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", deny_unknown_fields)]
pub enum Content {
    Text(String),
    Table(Table),
    /// None explicitly means unknown, never zero. User-entered metric.
    Metric {
        label: String,
        value: Option<f64>,
        unit: String,
    },
    Linked {
        source: SourceKey,
        view: View,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub id: i64,
    pub content: Content,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub title: String,
    pub blocks: Vec<Block>,
    pub sources: Vec<Snapshot>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub format: String,
    pub scope: Scope,
    pub key: String,
    pub revision: i64,
    pub draft: Draft,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Projected {
    Text(String),
    Table(Table),
    Metric {
        label: String,
        value: Option<f64>,
        unit: String,
        numeric: usize,
        missing: usize,
        text: usize,
    },
    Link {
        key: SourceKey,
        revision: i64,
        digest: String,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Inspection {
    pub page: Page,
    pub digest: String,
    pub blocks: Vec<(i64, Projected)>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Opened {
    pub inspection: Inspection,
    pub epoch: i64,
}
fn key_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}
impl Draft {
    pub fn parse(raw: &str) -> Result<Self> {
        if raw.len() > MAX_BYTES {
            return Err(Error::Invalid);
        }
        let d: Self = serde_json::from_str(raw).map_err(|_| Error::Invalid)?;
        // Scope is checked against the actual caller by preview_edit.
        d.project(
            d.sources
                .first()
                .map_or(Scope { bot: 0, chat: 0 }, |s| s.scope),
        )?;
        Ok(d)
    }
    /// Validates the complete draft before projecting any block. No partial page.
    pub fn project(&self, scope: Scope) -> Result<Vec<(i64, Projected)>> {
        text(&self.title, 160, false)?;
        if self.title.trim().is_empty()
            || self.title.trim() != self.title
            || self.blocks.is_empty()
            || self.blocks.len() > MAX_BLOCKS
            || self.sources.len() > MAX_SOURCES
        {
            return Err(Error::Invalid);
        }
        json(self)?;
        for (i, s) in self.sources.iter().enumerate() {
            s.validate(scope)?;
            if self.sources[..i].iter().any(|old| old.key == s.key) {
                return Err(Error::Invalid);
            }
            if !self
                .blocks
                .iter()
                .any(|b| matches!(&b.content,Content::Linked{source,..} if *source==s.key))
            {
                return Err(Error::Invalid);
            }
        }
        let mut out = Vec::new();
        for (i, b) in self.blocks.iter().enumerate() {
            if b.id <= 0 || self.blocks[..i].iter().any(|old| old.id == b.id) {
                return Err(Error::Invalid);
            }
            let p = match &b.content {
                Content::Text(s) => {
                    text(s, 8192, true)?;
                    Projected::Text(s.clone())
                }
                Content::Table(t) => {
                    t.validate()?;
                    Projected::Table(t.clone())
                }
                Content::Metric { label, value, unit } => {
                    text(label, 160, false)?;
                    text(unit, 64, false)?;
                    if label.trim().is_empty() || value.is_some_and(|v| !v.is_finite()) {
                        return Err(Error::Invalid);
                    }
                    Projected::Metric {
                        label: label.clone(),
                        value: *value,
                        unit: unit.clone(),
                        numeric: usize::from(value.is_some()),
                        missing: usize::from(value.is_none()),
                        text: 0,
                    }
                }
                Content::Linked { source, view } => {
                    let s = self
                        .sources
                        .iter()
                        .find(|s| s.key == *source)
                        .ok_or(Error::Missing)?;
                    match (view, &s.data) {
                        (View::Link, _) => Projected::Link {
                            key: s.key.clone(),
                            revision: s.revision,
                            digest: s.digest.clone(),
                        },
                        (View::Text, SourceData::Text(t)) => Projected::Text(t.clone()),
                        (View::Table, SourceData::Table(t)) => Projected::Table(t.clone()),
                        (View::Metric { column, aggregate }, SourceData::Table(t)) => {
                            let index = t
                                .columns
                                .iter()
                                .position(|s| s == column)
                                .ok_or(Error::Missing)?;
                            let rows: Vec<_> =
                                t.rows.iter().map(|r| vec![r[index].clone()]).collect();
                            let sum = crate::grid_range_summary::summarize_range(&rows)
                                .map_err(|_| Error::Invalid)?;
                            let value = match aggregate {
                                Aggregate::Sum => sum.sum,
                                Aggregate::Mean => sum.mean,
                                Aggregate::Minimum => sum.min,
                                Aggregate::Maximum => sum.max,
                                Aggregate::NumericCount => Some(sum.numeric as f64),
                            };
                            Projected::Metric {
                                label: column.clone(),
                                value,
                                unit: String::new(),
                                numeric: sum.numeric,
                                missing: sum.missing,
                                text: sum.text,
                            }
                        }
                        _ => return Err(Error::Invalid),
                    }
                }
            };
            out.push((b.id, p));
        }
        Ok(out)
    }
}
fn scope(c: &Connection, s: Scope) -> Result<i64> {
    if !store::owned(c, s.bot, s.chat)? {
        return Err(Error::Scope);
    }
    let p = crate::dispatch_pause::get(c)?;
    if p.paused {
        return Err(Error::Scope);
    }
    Ok(p.revision)
}
fn exact_sources(c: &Connection, s: Scope, d: &Draft, resolver: &impl Resolver) -> Result<()> {
    d.project(s)?;
    for old in &d.sources {
        let now = resolver.current(c, s, &old.key)?;
        now.validate(s)?;
        if now != *old {
            return Err(Error::Stale);
        }
    }
    Ok(())
}
// Decode and validate an immutable record; public inspection also checks storage/scope.
fn decode(r: &store::Record) -> Result<Inspection> {
    if r.kind != KIND
        || r.body.len() > MAX_BYTES
        || crate::library::digest(r.body.as_bytes()) != r.digest
    {
        return Err(Error::Corrupt);
    }
    let page: Page = serde_json::from_str(&r.body).map_err(|_| Error::Corrupt)?;
    if page.format != "tara.living-page.v1"
        || page.scope
            != (Scope {
                bot: r.bot,
                chat: r.chat,
            })
        || page.scope.bot < 0
        || page.scope.chat < 0
        || page.key != r.key
        || !key_ok(&page.key)
        || page.revision != r.revision
        || !(1..=32).contains(&page.revision)
        || json(&page)? != r.body
    {
        return Err(Error::Corrupt);
    }
    let blocks = page.draft.project(page.scope)?;
    Ok(Inspection {
        page,
        digest: r.digest.clone(),
        blocks,
    })
}
pub fn history(c: &Connection, s: Scope, key: &str) -> Result<Vec<store::Record>> {
    scope(c, s)?;
    if !key_ok(key) {
        return Err(Error::Invalid);
    }
    let all = store::history(c, KIND, s.bot, s.chat)?;
    for r in &all {
        decode(r)?;
    }
    Ok(all.into_iter().filter(|r| r.key == key).collect())
}
/// Inspect an exact retained owned revision, including its historical snapshots.
/// Does not label historical values as current. A forged, foreign or missing
/// record cannot be inspected through the service API.
pub fn inspect(c: &Connection, s: Scope, expected: &store::Record) -> Result<Inspection> {
    if expected.bot != s.bot || expected.chat != s.chat {
        return Err(Error::Foreign);
    }
    if !history(c, s, &expected.key)?.contains(expected) {
        return Err(Error::Missing);
    }
    decode(expected)
}
fn head(c: &Connection, s: Scope, key: &str) -> Result<Option<store::Record>> {
    Ok(history(c, s, key)?.pop())
}
pub fn open(c: &Connection, s: Scope, key: &str, resolver: &impl Resolver) -> Result<Opened> {
    let epoch = scope(c, s)?;
    let inspection = decode(&head(c, s, key)?.ok_or(Error::Missing)?)?;
    exact_sources(c, s, &inspection.page.draft, resolver)?;
    Ok(Opened { inspection, epoch })
}
/// Non-cloneable, private payload, finite one-shot review. Taken by value even on
/// denial/rollback; a failed transaction must be reviewed again.
pub struct Review {
    expected: Option<store::Record>,
    preview: Inspection,
    epoch: i64,
    nonce: String,
    until: Instant,
    changes: Vec<SourceKey>,
}
impl Review {
    pub fn preview(&self) -> &Inspection {
        &self.preview
    }
    pub fn changed_sources(&self) -> &[SourceKey] {
        &self.changes
    }
}
fn nonce_ok(n: &str) -> bool {
    n.len() == 32 && n.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn preview_edit(
    c: &Connection,
    s: Scope,
    key: &str,
    expected: Option<&store::Record>,
    d: &Draft,
    resolver: &impl Resolver,
    nonce: &str,
) -> Result<Review> {
    let epoch = scope(c, s)?;
    if !nonce_ok(nonce) || !key_ok(key) || head(c, s, key)?.as_ref() != expected {
        return Err(Error::Review);
    }
    exact_sources(c, s, d, resolver)?;
    let revision = expected.map_or(1, |r| r.revision + 1);
    if revision > 32 {
        return Err(Error::Invalid);
    }
    let page = Page {
        format: "tara.living-page.v1".into(),
        scope: s,
        key: key.into(),
        revision,
        draft: d.clone(),
    };
    let raw = json(&page)?;
    let record = store::Record {
        kind: KIND.into(),
        bot: s.bot,
        chat: s.chat,
        key: key.into(),
        revision,
        body: raw.clone(),
        digest: crate::library::digest(raw.as_bytes()),
    };
    Ok(Review {
        expected: expected.cloned(),
        preview: decode(&record)?,
        epoch,
        nonce: nonce.into(),
        until: Instant::now() + Duration::from_secs(300),
        changes: vec![],
    })
}
/// Resolve changed sources for an explicit preview. Regressed revisions and same
/// revision/different bytes fail closed. No background refresh or silent rewrites.
pub fn preview_refresh(
    c: &Connection,
    s: Scope,
    expected: &store::Record,
    resolver: &impl Resolver,
    nonce: &str,
) -> Result<Review> {
    scope(c, s)?;
    if head(c, s, &expected.key)?.as_ref() != Some(expected) {
        return Err(Error::Stale);
    }
    let mut d = decode(expected)?.page.draft;
    let mut changes = vec![];
    for old in &mut d.sources {
        let now = resolver.current(c, s, &old.key)?;
        now.validate(s)?;
        if now.key != old.key
            || now.revision < old.revision
            || (now.revision == old.revision && now != *old)
        {
            return Err(Error::Corrupt);
        }
        if now != *old {
            changes.push(old.key.clone());
            *old = now;
        }
    }
    if changes.is_empty() {
        return Err(Error::Invalid);
    }
    let mut r = preview_edit(c, s, &expected.key, Some(expected), &d, resolver, nonce)?;
    r.changes = changes;
    Ok(r)
}
pub fn confirm(
    tx: &Transaction<'_>,
    s: Scope,
    r: Review,
    nonce: &str,
    resolver: &impl Resolver,
) -> Result<store::Record> {
    if Instant::now() >= r.until
        || nonce != r.nonce
        || s != r.preview.page.scope
        || scope(tx, s)? != r.epoch
        || head(tx, s, &r.preview.page.key)? != r.expected
    {
        return Err(Error::Review);
    }
    exact_sources(tx, s, &r.preview.page.draft, resolver)?;
    Ok(store::append(
        tx,
        KIND,
        s.bot,
        s.chat,
        &r.preview.page.key,
        r.expected.as_ref(),
        &json(&r.preview.page)?,
    )?)
}
/// Exact current reviewed bytes. Shared export must additionally bind destination
/// and source at write time. Historical/stale pages cannot use this contract.
pub fn export(
    c: &Connection,
    s: Scope,
    expected: &Opened,
    resolver: &impl Resolver,
) -> Result<Vec<u8>> {
    if open(c, s, &expected.inspection.page.key, resolver)? != *expected {
        return Err(Error::Stale);
    }
    Ok(json(expected)?.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    const S: Scope = Scope { bot: 0, chat: 10 };
    const N: &str = "0123456789abcdef0123456789abcdef";
    struct Local(RefCell<std::result::Result<Snapshot, Error>>);
    impl Resolver for Local {
        fn current(&self, _: &Connection, _: Scope, _: &SourceKey) -> Result<Snapshot> {
            self.0.borrow().clone()
        }
    }
    fn source(revision: i64, value: &str) -> Snapshot {
        Snapshot::new(
            S,
            SourceKey {
                kind: SourceKind::Table,
                id: 1,
            },
            revision,
            format!("exact native snapshot {revision}: {value}"),
            SourceData::Table(Table {
                columns: vec!["Amount".into()],
                rows: vec![
                    vec![value.into()],
                    vec!["".into()],
                    vec!["unknown".into()],
                    vec!["0".into()],
                ],
            }),
        )
        .unwrap()
    }
    fn draft() -> Draft {
        Draft {
            title: "Living findings".into(),
            sources: vec![source(1, "-4")],
            blocks: vec![
                Block {
                    id: 1,
                    content: Content::Text("<script>literal only</script>".into()),
                },
                Block {
                    id: 2,
                    content: Content::Linked {
                        source: source(1, "-4").key,
                        view: View::Table,
                    },
                },
                Block {
                    id: 3,
                    content: Content::Linked {
                        source: source(1, "-4").key,
                        view: View::Metric {
                            column: "Amount".into(),
                            aggregate: Aggregate::Sum,
                        },
                    },
                },
                Block {
                    id: 4,
                    content: Content::Linked {
                        source: source(1, "-4").key,
                        view: View::Link,
                    },
                },
                Block {
                    id: 5,
                    content: Content::Metric {
                        label: "Unobserved".into(),
                        value: None,
                        unit: "USD".into(),
                    },
                },
            ],
        }
    }
    fn record(d: Draft, revision: i64) -> store::Record {
        let p = Page {
            format: "tara.living-page.v1".into(),
            scope: S,
            key: "page-1".into(),
            revision,
            draft: d,
        };
        let body = json(&p).unwrap();
        store::Record {
            kind: KIND.into(),
            bot: S.bot,
            chat: S.chat,
            key: p.key,
            revision,
            digest: crate::library::digest(body.as_bytes()),
            body,
        }
    }
    #[test]
    fn deterministic_typed_projection_retains_negative_zero_missing_and_literal_text() {
        let d = draft();
        let blocks = d.project(S).unwrap();
        assert_eq!(blocks, d.project(S).unwrap());
        assert_eq!(
            blocks[0].1,
            Projected::Text("<script>literal only</script>".into())
        );
        assert!(
            matches!(&blocks[2].1,Projected::Metric{value:Some(v),numeric:2,missing:1,text:1,..} if *v == -4.)
        );
        assert!(matches!(
            &blocks[4].1,
            Projected::Metric {
                value: None,
                missing: 1,
                ..
            }
        ));
        assert_eq!(Draft::parse(&json(&d).unwrap()).unwrap(), d);
    }
    #[test]
    fn edits_reorder_remove_and_reopen_preserve_immutable_original_revision() {
        let old = record(draft(), 1);
        let inspected = decode(&old).unwrap();
        let mut d = inspected.page.draft.clone();
        d.title = "Edited page".into();
        d.blocks[0].content = Content::Text("Changed".into());
        d.blocks.swap(0, 4);
        d.blocks.remove(3); // remove linked provenance card, still used by table/metric
        let edited = record(d.clone(), 2);
        assert_eq!(decode(&edited).unwrap().page.draft, d);
        assert_eq!(decode(&old).unwrap(), inspected);
        assert_ne!(old.digest, edited.digest);
        let reopened: Page = serde_json::from_str(&edited.body).unwrap();
        assert_eq!(reopened.revision, 2);
        assert_eq!(reopened.draft.blocks[0].id, 5);
        assert_eq!(reopened.draft.sources[0].revision, 1);
    }
    #[test]
    fn changed_corrupt_foreign_missing_unknown_sources_deny_all_current_content() {
        let c = Connection::open_in_memory().unwrap();
        let d = draft();
        let local = Local(RefCell::new(Ok(d.sources[0].clone())));
        assert_eq!(exact_sources(&c, S, &d, &local), Ok(()));
        *local.0.borrow_mut() = Ok(source(2, "9"));
        assert_eq!(exact_sources(&c, S, &d, &local), Err(Error::Stale));
        let mut bad = d.sources[0].clone();
        bad.evidence.push('x');
        *local.0.borrow_mut() = Ok(bad);
        assert_eq!(exact_sources(&c, S, &d, &local), Err(Error::Corrupt));
        let mut bad = d.sources[0].clone();
        bad.scope.bot = 1;
        *local.0.borrow_mut() = Ok(bad);
        assert_eq!(exact_sources(&c, S, &d, &local), Err(Error::Foreign));
        for e in [
            Error::Missing,
            Error::Unknown,
            Error::Foreign,
            Error::Corrupt,
        ] {
            *local.0.borrow_mut() = Err(e);
            assert_eq!(exact_sources(&c, S, &d, &local), Err(e));
        }
    }
    #[test]
    fn schema_unknowns_duplicates_limits_bad_metrics_and_missing_columns_deny() {
        let d = draft();
        let raw = json(&d).unwrap();
        assert!(Draft::parse(&raw.replacen("{", "{\"execute\":true,", 1)).is_err());
        assert!(Draft::parse(&raw.replace("\"Linked\"", "\"ExecutableHtml\"")).is_err());
        assert!(Draft::parse(&" ".repeat(MAX_BYTES + 1)).is_err());
        for mode in 0..9 {
            let mut d = draft();
            match mode {
                0 => d.blocks[1].id = 1,
                1 => d.sources.push(d.sources[0].clone()),
                2 => d.sources.clear(),
                3 => d.blocks = vec![d.blocks[0].clone(); MAX_BLOCKS + 1],
                4 => {
                    d.blocks[4].content = Content::Metric {
                        label: "bad".into(),
                        value: Some(f64::NAN),
                        unit: String::new(),
                    }
                }
                5 => {
                    d.blocks[2].content = Content::Linked {
                        source: d.sources[0].key.clone(),
                        view: View::Metric {
                            column: "Absent".into(),
                            aggregate: Aggregate::Mean,
                        },
                    }
                }
                6 => d.title = "bad\0title".into(),
                7 => d.blocks[0].content = Content::Text("x".repeat(8193)),
                _ => {
                    d.sources[0] = source(1, "NaN");
                }
            }
            assert!(d.project(S).is_err(), "mode {mode}");
        }
    }
    #[test]
    fn snapshot_and_revision_tamper_cannot_be_reopened_as_valid_history() {
        let old = record(draft(), 1);
        for mode in 0..5 {
            let mut bad = old.clone();
            match mode {
                0 => bad.body.push(' '),
                1 => bad.bot = 1,
                2 => bad.revision = 2,
                3 => bad.kind = "recipe".into(),
                _ => bad.digest = "0".repeat(64),
            }
            assert!(decode(&bad).is_err());
        }
        let mut d = draft();
        d.sources[0].digest = "0".repeat(64);
        assert_eq!(decode(&record(d, 1)), Err(Error::Corrupt));
    }
    #[test]
    fn absent_numbers_are_unknown_and_overflow_is_rejected() {
        let mut d = draft();
        d.sources[0] = source(1, "");
        if let SourceData::Table(t) = &mut d.sources[0].data {
            t.rows.pop();
        }
        d.sources[0].digest = d.sources[0].hash().unwrap();
        assert!(matches!(
            &d.project(S).unwrap()[2].1,
            Projected::Metric {
                value: None,
                numeric: 0,
                ..
            }
        ));
        if let SourceData::Table(t) = &mut d.sources[0].data {
            t.rows = vec![vec!["1e308".into()]; 2];
        }
        d.sources[0].digest = d.sources[0].hash().unwrap();
        assert!(d.project(S).is_err());
    }
    fn fixture() -> Connection {
        seed(Connection::open_in_memory().unwrap())
    }
    fn seed(mut c: Connection) -> Connection {
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1),(12,0);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        store::migrate(&tx).unwrap();
        tx.commit().unwrap();
        c
    }
    fn create(c: &mut Connection, local: &Local) -> store::Record {
        let r = preview_edit(c, S, "page-1", None, &draft(), local, N).unwrap();
        let tx = c.transaction().unwrap();
        let row = confirm(&tx, S, r, N, local).unwrap();
        tx.commit().unwrap();
        row
    }
    // These execute the real domain store, not a substitute schema. Lead removes
    // ignore only after KIND registration/migration; no Cargo execution in B1.
    #[test]
    #[ignore = "Lead KIND allowlist/SQL migration registration required"]
    fn domain_save_edit_reopen_inspect_export_and_immutable_history() {
        let mut c = fixture();
        let local = Local(RefCell::new(Ok(source(1, "-4"))));
        let first = create(&mut c, &local);
        let opened = open(&c, S, "page-1", &local).unwrap();
        assert!(!export(&c, S, &opened, &local).unwrap().is_empty());
        let mut d = draft();
        d.blocks[0].content = Content::Text("edit".into());
        let r = preview_edit(&c, S, "page-1", Some(&first), &d, &local, N).unwrap();
        let tx = c.transaction().unwrap();
        let second = confirm(&tx, S, r, N, &local).unwrap();
        tx.commit().unwrap();
        assert_eq!(second.revision, 2);
        assert_eq!(
            history(&c, S, "page-1").unwrap(),
            vec![first.clone(), second]
        );
        assert_eq!(inspect(&c, S, &first).unwrap().page.revision, 1);
        assert_eq!(
            open(&c, S, "page-1", &local).unwrap().inspection.page.draft,
            d
        );
        assert!(export(&c, S, &opened, &local).is_err());
        assert!(
            c.execute("UPDATE local_domain_revisions SET body='corrupt'", [])
                .is_err()
        );
        assert!(c.execute("DELETE FROM local_domain_revisions", []).is_err());
    }
    #[test]
    #[ignore = "Lead KIND allowlist/SQL migration registration required"]
    fn domain_reviewed_refresh_rechecks_exact_sources_and_never_refreshes_silently() {
        let mut c = fixture();
        let local = Local(RefCell::new(Ok(source(1, "-4"))));
        let first = create(&mut c, &local);
        *local.0.borrow_mut() = Ok(source(2, "9"));
        assert!(open(&c, S, "page-1", &local).is_err());
        let r = preview_refresh(&c, S, &first, &local, N).unwrap();
        assert_eq!(r.changed_sources(), &[source(1, "-4").key]);
        assert_eq!(head(&c, S, "page-1").unwrap(), Some(first.clone()));
        *local.0.borrow_mut() = Ok(source(3, "10"));
        let tx = c.transaction().unwrap();
        assert!(confirm(&tx, S, r, N, &local).is_err());
        tx.commit().unwrap();
        let r = preview_refresh(&c, S, &first, &local, N).unwrap();
        let tx = c.transaction().unwrap();
        confirm(&tx, S, r, N, &local).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            open(&c, S, "page-1", &local)
                .unwrap()
                .inspection
                .page
                .draft
                .sources[0]
                .revision,
            3
        );
        assert_eq!(
            inspect(&c, S, &first).unwrap().page.draft.sources[0].revision,
            1
        );
    }
    #[test]
    #[ignore = "Lead KIND allowlist/SQL migration registration required"]
    fn domain_foreign_scope_expiry_wrong_nonce_pause_cycle_and_stale_head_deny() {
        let mut c = fixture();
        let local = Local(RefCell::new(Ok(source(1, "-4"))));
        let first = create(&mut c, &local);
        for s in [
            Scope { bot: 1, chat: 10 },
            Scope { bot: 0, chat: 11 },
            Scope { bot: 0, chat: 12 },
        ] {
            assert!(open(&c, s, "page-1", &local).is_err());
        }
        for mode in 0..4 {
            let mut d = draft();
            d.title = format!("edit {mode}");
            let mut r = preview_edit(&c, S, "page-1", Some(&first), &d, &local, N).unwrap();
            if mode == 0 {
                r.until = Instant::now();
            }
            let tx = c.transaction().unwrap();
            if mode == 2 {
                let p = crate::dispatch_pause::get(&tx).unwrap();
                crate::dispatch_pause::set(&tx, p, true).unwrap();
                let p = crate::dispatch_pause::get(&tx).unwrap();
                crate::dispatch_pause::set(&tx, p, false).unwrap();
            }
            if mode == 3 {
                store::append(
                    &tx,
                    KIND,
                    S.bot,
                    S.chat,
                    "page-1",
                    Some(&first),
                    &record(d, 2).body,
                )
                .unwrap();
            }
            assert!(confirm(&tx, S, r, if mode == 1 { "bad" } else { N }, &local).is_err());
            drop(tx); // rollback synthetic competing write/pause
        }
        assert_eq!(head(&c, S, "page-1").unwrap(), Some(first));
    }
    #[test]
    fn local_tables_and_linked_text_are_editable_but_never_executable() {
        let snapshot = Snapshot::new(
            S,
            SourceKey {
                kind: SourceKind::TextDocument,
                id: 4,
            },
            2,
            "exact saved document revision 2".into(),
            SourceData::Text("Literal <b>facts</b>".into()),
        )
        .unwrap();
        let mut d = Draft {
            title: "Notes".into(),
            sources: vec![snapshot.clone()],
            blocks: vec![
                Block {
                    id: 1,
                    content: Content::Table(Table {
                        columns: vec!["Observation".into()],
                        rows: vec![vec!["=2+2".into()]],
                    }),
                },
                Block {
                    id: 2,
                    content: Content::Linked {
                        source: snapshot.key,
                        view: View::Text,
                    },
                },
            ],
        };
        assert_eq!(
            d.project(S).unwrap()[1].1,
            Projected::Text("Literal <b>facts</b>".into())
        );
        if let Content::Table(t) = &mut d.blocks[0].content {
            t.rows[0][0] = "Changed".into();
        }
        assert!(
            matches!(&d.project(S).unwrap()[0].1,Projected::Table(t) if t.rows[0][0]=="Changed")
        );
    }
    #[test]
    #[ignore = "Lead KIND allowlist/SQL migration registration required"]
    fn actual_database_reopen_preserves_versions_and_rejects_corrupted_history() {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let scratch = Scratch(std::env::temp_dir().join(format!(
                "tara-living-b1-{}-{}.sqlite3",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            )));
        let mut c = seed(Connection::open(&scratch.0).unwrap());
        let local = Local(RefCell::new(Ok(source(1, "-4"))));
        let first = create(&mut c, &local);
        let opened = open(&c, S, "page-1", &local).unwrap();
        drop(c);
        let c = Connection::open(&scratch.0).unwrap();
        assert_eq!(open(&c, S, "page-1", &local).unwrap(), opened);
        assert_eq!(inspect(&c, S, &first).unwrap(), opened.inspection);
        assert_eq!(history(&c, S, "page-1").unwrap().len(), 1);
        c.execute_batch("DROP TRIGGER local_domain_revision_immutable; UPDATE local_domain_revisions SET digest=printf('%064d',0);").unwrap();
        assert!(open(&c, S, "page-1", &local).is_err());
        assert!(history(&c, S, "page-1").is_err());
    }
    #[test]
    #[ignore = "Lead KIND allowlist/SQL migration registration required"]
    fn refresh_denies_same_revision_rewrites_regressions_missing_and_unknown() {
        let mut c = fixture();
        let local = Local(RefCell::new(Ok(source(1, "-4"))));
        let first = create(&mut c, &local);
        for result in [
            Ok(source(1, "changed")),
            Err(Error::Missing),
            Err(Error::Unknown),
            Err(Error::Foreign),
        ] {
            *local.0.borrow_mut() = result;
            assert!(preview_refresh(&c, S, &first, &local, N).is_err());
        }
        *local.0.borrow_mut() = Ok(source(2, "9"));
        let r = preview_refresh(&c, S, &first, &local, N).unwrap();
        let tx = c.transaction().unwrap();
        let second = confirm(&tx, S, r, N, &local).unwrap();
        tx.commit().unwrap();
        *local.0.borrow_mut() = Ok(source(1, "-4"));
        assert!(preview_refresh(&c, S, &second, &local, N).is_err());
        assert_eq!(head(&c, S, "page-1").unwrap(), Some(second));
    }
}
