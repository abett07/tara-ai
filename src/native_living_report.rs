//! Native living page adapter; local source resolution is always from the store.
use crate::{app::State, domain_revision_store as store, living_report as m, workspace::Section};
use rune::TextEdit;
use rusqlite::Connection;
pub struct Resolver;
impl m::Resolver for Resolver {
    fn current(
        &self,
        c: &Connection,
        s: m::Scope,
        key: &m::SourceKey,
    ) -> Result<m::Snapshot, m::Error> {
        if !store::owned(c, s.bot, s.chat)? {
            return Err(m::Error::Scope);
        }
        let (revision, evidence, data) = match key.kind {
            m::SourceKind::Table => {
                let t = crate::table_store::list(c, s.bot)?
                    .into_iter()
                    .find(|t| t.id == key.id)
                    .ok_or(m::Error::Missing)?;
                let h = crate::table_store::history(c, s.bot, s.chat, &t)?;
                let v = h.first().ok_or(m::Error::Corrupt)?;
                (t.revision,serde_json::json!({"id":t.id,"revision":t.revision,"digest":v.digest,"title":t.title,"formulas":t.formulas}).to_string(),m::SourceData::Table(m::Table{columns:t.data.columns,rows:t.data.rows}))
            }
            m::SourceKind::TextDocument => {
                let t = crate::document_store::list(c, s.bot)?
                    .into_iter()
                    .find(|t| t.id == key.id)
                    .ok_or(m::Error::Missing)?;
                let h = crate::document_store::history(c, s.bot, s.chat, &t)?;
                let v = h.first().ok_or(m::Error::Corrupt)?;
                (t.revision,serde_json::json!({"id":t.id,"revision":t.revision,"digest":v.digest,"title":t.title}).to_string(),m::SourceData::Text(t.body))
            }
            m::SourceKind::StructuredDocument => {
                let t = crate::structured_store::list(c, s.bot)?
                    .into_iter()
                    .find(|t| t.id == key.id)
                    .ok_or(m::Error::Missing)?;
                let h = crate::structured_store::history(c, s.bot, s.chat, &t)?;
                let v = h.first().ok_or(m::Error::Corrupt)?;
                let crate::structured_store::Content::Document(d) = t.content else {
                    return Err(m::Error::Invalid);
                };
                (t.revision,serde_json::json!({"id":t.id,"revision":t.revision,"digest":v.digest,"title":d.title}).to_string(),m::SourceData::Text(d.blocks.iter().map(|b|b.text.as_str()).collect::<Vec<_>>().join("\n\n")))
            }
            m::SourceKind::DashboardReport => {
                let w = crate::dashboard_store::list(c, s.bot)?
                    .into_iter()
                    .find(|w| w.id == key.id)
                    .ok_or(m::Error::Missing)?;
                return m::dashboard_snapshot(c, s, &w);
            }
        };
        m::Snapshot::new(s, key.clone(), revision, evidence, data)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub record: store::Record,
    pub opened: m::Opened,
    pub bytes: Vec<u8>,
}
fn saved(c: &Connection, r: &store::Record) -> Result<Saved, m::Error> {
    let s = m::Scope {
        bot: r.bot,
        chat: r.chat,
    };
    let opened = m::open(c, s, &r.key, &Resolver)?;
    if opened.inspection.page.revision != r.revision || opened.inspection.digest != r.digest {
        return Err(m::Error::Stale);
    }
    let bytes = m::export(c, s, &opened, &Resolver)?;
    Ok(Saved {
        record: r.clone(),
        opened,
        bytes,
    })
}
pub fn exact_saved(c: &Connection, r: &Saved) -> bool {
    saved(c, &r.record).is_ok_and(|v| v == *r)
}
#[derive(Default)]
pub struct Panel {
    pub heads: Vec<store::Record>,
    pub current: Vec<Saved>,
    pub input: TextEdit,
    pub key: TextEdit,
    pub notice: Option<String>,
    scope: Option<m::Scope>,
    old: Option<store::Record>,
    review: Option<(m::Review, String, String, String)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.old = None;
        self.review = None;
        self.input.replace_text("");
        self.key.replace_text("");
    }
}
impl State {
    fn living_scope(&self) -> Option<m::Scope> {
        (self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.space_filter == 0
            && !self.current().archived
            && !self.space_select
            && self.table_edit.is_none()
            && self.structured_edit.is_none()
            && self.document_edit.is_none()
            && self.dashboard_edit.is_none())
        .then(|| m::Scope {
            bot: self.active_bot_id(),
            chat: self.current().id,
        })
    }
    pub fn refresh_living_report(&mut self) {
        self.living_report.clear();
        self.living_report.heads.clear();
        self.living_report.current.clear();
        let s = m::Scope {
            bot: self.active_bot_id(),
            chat: self.current().id,
        };
        if let Some(db) = &self.store {
            match store::heads(db.connection(), m::KIND, s.bot, s.chat) {
                Ok(rows) => {
                    for r in rows {
                        if m::inspect(db.connection(), s, &r).is_err() {
                            self.living_report.notice =
                                Some("Retained page history invalid.".into());
                            self.living_report.heads.clear();
                            self.living_report.current.clear();
                            return;
                        }
                        if let Ok(v) = saved(db.connection(), &r) {
                            self.living_report.current.push(v);
                        }
                        self.living_report.heads.push(r);
                    }
                }
                Err(_) => self.living_report.notice = Some("Page inventory unavailable.".into()),
            }
        }
    }
    pub fn begin_living_report(&mut self) {
        let Some(s) = self.living_scope() else {
            return;
        };
        self.living_report.clear();
        self.living_report.scope = Some(s);
        self.living_report.key.replace_text("page-1");
        self.living_report.input.replace_text(r#"{"title":"Living page","blocks":[{"id":1,"content":{"type":"Text","data":"Supplied notes"}}],"sources":[]}"#);
    }
    pub fn open_living_report(&mut self, row: &store::Record) {
        let Some(s) = self.living_scope() else {
            return;
        };
        if row.bot != s.bot || row.chat != s.chat || !self.living_report.heads.contains(row) {
            return;
        }
        let Ok(h) = m::history(self.store.as_ref().unwrap().connection(), s, &row.key) else {
            return;
        };
        if h.last() != Some(row) {
            return;
        }
        let Ok(v) = m::inspect(self.store.as_ref().unwrap().connection(), s, row) else {
            return;
        };
        let Ok(raw) = serde_json::to_string_pretty(&v.page.draft) else {
            return;
        };
        self.living_report.clear();
        self.living_report.scope = Some(s);
        self.living_report.old = Some(row.clone());
        self.living_report.key.replace_text(&row.key);
        self.living_report.input.replace_text(&raw);
    }
    pub fn attach_living_source(&mut self, key: m::SourceKey) {
        use m::Resolver as _;
        self.living_report.review = None;
        let Some(s) = self.living_scope() else {
            return;
        };
        if self.living_report.scope != Some(s) {
            return;
        }
        let result = (|| {
            let mut d = m::Draft::parse(&self.living_report.input.text)?;
            if d.sources.iter().any(|v| v.key == key) {
                return Err(m::Error::Invalid);
            }
            let src = Resolver.current(self.store.as_ref().unwrap().connection(), s, &key)?;
            let id = d
                .blocks
                .iter()
                .map(|b| b.id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or(m::Error::Invalid)?;
            let view = match &src.data {
                m::SourceData::Text(_) => m::View::Text,
                m::SourceData::Table(_) => m::View::Table,
            };
            d.sources.push(src);
            d.blocks.push(m::Block {
                id,
                content: m::Content::Linked { source: key, view },
            });
            d.project(s)?;
            serde_json::to_string_pretty(&d).map_err(|_| m::Error::Invalid)
        })();
        match result {
            Ok(v) => {
                self.living_report.input.replace_text(&v);
                self.living_report.notice = None;
            }
            Err(e) => self.living_report.notice = Some(format!("Source not attached: {e:?}")),
        }
    }
    pub fn review_living_report(&mut self, refresh: bool) {
        self.living_report.review = None;
        let Some(s) = self.living_scope() else {
            return;
        };
        if self.living_report.scope != Some(s) {
            return;
        }
        let raw = self.living_report.input.text.clone();
        let key = self.living_report.key.text.clone();
        let result = (|| {
            let nonce = crate::native_session_auth::nonce().map_err(|_| m::Error::Review)?;
            let c = self.store.as_ref().ok_or(m::Error::Storage)?.connection();
            let review = if refresh {
                let old = self.living_report.old.as_ref().ok_or(m::Error::Missing)?;
                if key != old.key || m::Draft::parse(&raw)? != m::inspect(c, s, old)?.page.draft {
                    return Err(m::Error::Review);
                }
                m::preview_refresh(c, s, old, &Resolver, &nonce)?
            } else {
                m::preview_edit(
                    c,
                    s,
                    &key,
                    self.living_report.old.as_ref(),
                    &m::Draft::parse(&raw)?,
                    &Resolver,
                    &nonce,
                )?
            };
            Ok::<_, m::Error>((review, nonce, raw, key))
        })();
        match result {
            Ok(v) => {
                self.living_report.review = Some(v);
                self.living_report.notice = None;
            }
            Err(e) => self.living_report.notice = Some(format!("Page review unavailable: {e:?}")),
        }
    }
    pub fn confirm_living_report(&mut self, nonce: &str) {
        if self
            .living_report
            .review
            .as_ref()
            .is_none_or(|r| r.1 != nonce)
        {
            return;
        }
        let (r, _, raw, key) = self.living_report.review.take().unwrap();
        let Some(s) = self.living_scope() else {
            return;
        };
        if self.living_report.scope != Some(s)
            || self.living_report.input.text != raw
            || self.living_report.key.text != key
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            m::confirm(tx, s, r, nonce, &Resolver).map_err(|_| rusqlite::Error::InvalidQuery)
        });
        self.living_report.notice = Some(
            if result.is_ok() {
                "Exact reviewed page revision saved."
            } else {
                "Page, source or scope changed; review again."
            }
            .into(),
        );
        self.refresh_living_report();
    }
}
fn render(i: &m::Inspection, k: &rune_kit::Kit) -> rune::El {
    let mut c = rune::col().gap(4.).w_full().child(
        rune::text(format!(
            "{} · revision {}",
            i.page.draft.title, i.page.revision
        ))
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap_anywhere(),
    );
    for (id, p) in &i.blocks {
        let text = match p {
            m::Projected::Text(t) => t.clone(),
            m::Projected::Table(t) => std::iter::once(t.columns.join(" | "))
                .chain(t.rows.iter().map(|r| r.join(" | ")))
                .collect::<Vec<_>>()
                .join("\n"),
            m::Projected::Metric {
                label,
                value,
                unit,
                numeric,
                missing,
                text,
            } => format!(
                "{label}: {value:?} {unit} · numeric {numeric}, missing {missing}, text {text}"
            ),
            m::Projected::Link {
                key,
                revision,
                digest,
            } => format!(
                "Local source {:?} #{} r{} · {}",
                key.kind, key.id, revision, digest
            ),
        };
        c = c.child(
            rune::text(format!("Block {id}: {text}"))
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    c
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .gap(8.)
        .w_full()
        .key("living-report-panel")
        .child(
            rune::text("Living pages and local reports")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        );
    let Some(scope) = s.living_scope() else {
        return c;
    };
    if let Some(n) = &s.living_report.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    c = c.child(
        Button::new("New living page")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_living_report)
            .build(k)
            .key("living-new"),
    );
    for r in &s.living_report.heads {
        if r.bot != scope.bot || r.chat != scope.chat {
            continue;
        }
        let snap = r.clone();
        if let Some(v) = s.living_report.current.iter().find(|v| v.record == *r) {
            c = c.child(render(&v.opened.inspection, k));
            let e = v.clone();
            c = c.child(
                Button::new("Export exact current page JSON")
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.pick_generated_export(
                            crate::reviewed_file_export::GeneratedSource::LivingReport(e.clone()),
                            "json",
                            tx,
                        )
                    })
                    .build(k)
                    .key(format!("living-export-{}", r.key)),
            );
        } else if let Some(i) = s
            .store
            .as_ref()
            .and_then(|db| m::inspect(db.connection(), scope, r).ok())
        {
            c=c.child(rune::text("Historical snapshot only; source currentness unavailable. Review refresh before export.").font(k.ty.small).color(k.c.text_base)).child(render(&i,k));
        }
        c = c.child(
            Button::new("Open page revision")
                .on_press(move |s: &mut State| s.open_living_report(&snap))
                .build(k)
                .key(format!("living-open-{}", r.key)),
        );
    }
    if s.living_report.scope == Some(scope) {
        c = c
            .child(
                TextInput::new(&s.living_report.key)
                    .label("Page key")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.living_report.key)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key("living-key"),
            )
            .child(
                TextInput::new(&s.living_report.input)
                    .label("Page blocks JSON")
                    .width(None)
                    .height(180.)
                    .on_edit(|s: &mut State| &mut s.living_report.input)
                    .build(k)
                    .key("living-input"),
            );
        let sources = s
            .documents
            .iter()
            .map(|r| (m::SourceKind::TextDocument, r.id, r.title.as_str()))
            .chain(
                s.tables
                    .iter()
                    .map(|r| (m::SourceKind::Table, r.id, r.title.as_str())),
            )
            .chain(
                s.structured_artifacts
                    .iter()
                    .filter(|r| matches!(r.content, crate::structured_store::Content::Document(_)))
                    .map(|r| (m::SourceKind::StructuredDocument, r.id, r.content.title())),
            )
            .chain(s.dashboard_widgets.iter().map(|r| {
                (
                    m::SourceKind::DashboardReport,
                    r.id,
                    r.config.title.as_str(),
                )
            }));
        for (kind, id, title) in sources.take(64) {
            let key = m::SourceKey { kind, id };
            let tag = format!("living-attach-{kind:?}-{id}");
            c = c.child(
                Button::new(format!("Attach exact local source: {title}"))
                    .on_press(move |s: &mut State| s.attach_living_source(key.clone()))
                    .build(k)
                    .key(tag),
            );
        }
        c = c
            .child(
                Button::new("Review exact page edit")
                    .on_press(|s: &mut State| s.review_living_report(false))
                    .build(k)
                    .key("living-review"),
            )
            .child(
                Button::new("Review source refresh")
                    .on_press(|s: &mut State| s.review_living_report(true))
                    .build(k)
                    .key("living-refresh"),
            )
            .child(
                Button::new("Discard page draft")
                    .on_press(|s: &mut State| s.living_report.clear())
                    .build(k),
            );
        if let Some((r, nonce, _, _)) = &s.living_report.review {
            let token = nonce.clone();
            c = c
                .child(
                    rune::text(format!("Changed sources: {:?}", r.changed_sources()))
                        .font(k.ty.small)
                        .color(k.c.text_base),
                )
                .child(render(r.preview(), k))
                .child(
                    Button::new("Save exact reviewed page")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_living_report(&token))
                        .build(k)
                        .key("living-save"),
                );
        }
    }
    c
}
