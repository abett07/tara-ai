//! Reviewed travel research requests and retained sourced local reports; no direct I/O.
use crate::{
    app::State,
    domain_revision_store as store,
    runs::{self, Operation, Status},
    travel_research as m,
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::Connection;
const KIND: &str = "travel_research";
const REQUEST_KIND: &str = "travel_request";
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn scope(bot: i64, chat: i64) -> m::Scope {
    m::Scope {
        owner_id: bot,
        chat_id: chat,
    }
}
fn now() -> u64 {
    runs::unix_now()
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuppliedMaterial {
    pub request: m::Request,
    pub url: String,
    pub title: String,
    pub captured_at: u64,
    pub text: String,
}
fn supplied(
    c: &Connection,
    s: &m::Scope,
    document: i64,
    block: i64,
) -> rusqlite::Result<m::Source> {
    let doc = crate::structured_store::list(c, s.owner_id)?
        .into_iter()
        .find(|r| r.id == document)
        .ok_or_else(invalid)?;
    crate::structured_store::history(c, s.owner_id, s.chat_id, &doc)?;
    let crate::structured_store::Content::Document(d) = doc.content else {
        return Err(invalid());
    };
    let b = d
        .blocks
        .into_iter()
        .find(|b| b.id == block)
        .ok_or_else(invalid)?;
    let material: SuppliedMaterial = serde_json::from_str(&b.text).map_err(|_| invalid())?;
    material.request.validate(s).map_err(|_| invalid())?;
    let revision = u64::try_from(doc.revision).map_err(|_| invalid())?;
    Ok(m::Source {
        id: format!("doc-{document}-{block}"),
        revision,
        scope: s.clone(),
        request: material.request,
        origin: m::Origin::Supplied {
            document_id: document,
            document_revision: revision,
            block_id: block,
        },
        url: material.url,
        title: material.title,
        captured_at: material.captured_at,
        text_sha256: crate::library::digest(material.text.as_bytes()),
        text: material.text,
    })
}
fn page(c: &Connection, s: &m::Scope, id: i64) -> rusqlite::Result<m::Source> {
    let key = format!("run-{id}");
    let row = store::heads(c, REQUEST_KIND, s.owner_id, s.chat_id)?
        .into_iter()
        .find(|r| r.key == key && r.revision == 1)
        .ok_or_else(invalid)?;
    let request: m::Request = serde_json::from_str(&row.body).map_err(|_| invalid())?;
    request.validate(s).map_err(|_| invalid())?;
    let m::Target::Inspect(url) = &request.target else {
        return Err(invalid());
    };
    let url = url.clone();
    let run = runs::find(c, id)?.ok_or_else(invalid)?;
    if run.bot != s.owner_id
        || run.chat != s.chat_id
        || run.status != Status::Completed
        || run.operation != Operation::FetchWebsite
        || run.payload != url
        || !runs::approval_matches(c, &run)?
    {
        return Err(invalid());
    }
    let result = run.result.as_deref().ok_or_else(invalid)?;
    let prefix = format!("Source: {url}\nUntrusted retrieved text (not rendered or executed):\n");
    let text = result.strip_prefix(&prefix).ok_or_else(invalid)?.to_owned();
    if text.len() > 8192 {
        return Err(invalid());
    }
    let (seq,at):(u64,u64)=c.query_row("SELECT seq,unixepoch(recorded_at) FROM agent_run_events WHERE run_id=? AND event='completed' ORDER BY seq DESC LIMIT 1",[id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let request_sha256 = request.sha256().map_err(|_| invalid())?;
    Ok(m::Source {
        id: key,
        revision: 1,
        scope: s.clone(),
        request,
        origin: m::Origin::PublicPage {
            run_id: id,
            approval_id: id,
            completed_event: seq,
            request_sha256,
            result_sha256: crate::library::digest(result.as_bytes()),
        },
        url,
        title: "Retrieved public page".into(),
        captured_at: at,
        text_sha256: crate::library::digest(text.as_bytes()),
        text,
    })
}
fn resolve(
    c: &Connection,
    s: &m::Scope,
    sources: &[m::Source],
) -> rusqlite::Result<Vec<m::Source>> {
    if !store::owned(c, s.owner_id, s.chat_id)? || crate::dispatch_pause::get(c)?.paused {
        return Err(invalid());
    }
    sources
        .iter()
        .map(|x| match x.origin {
            m::Origin::Supplied {
                document_id,
                block_id,
                ..
            } => supplied(c, s, document_id, block_id),
            m::Origin::PublicPage { run_id, .. } => page(c, s, run_id),
            m::Origin::Discovery { .. } => Err(invalid()), // discovery snippets not accepted as research evidence here
        })
        .collect()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub record: store::Record,
    pub receipt: m::Receipt,
    pub bytes: Vec<u8>,
}
fn parse(r: &store::Record) -> rusqlite::Result<m::Receipt> {
    let s = scope(r.bot, r.chat);
    let x = m::Receipt::reopen_json(&s, &r.body).map_err(|_| invalid())?;
    if x.export_json(&s).map_err(|_| invalid())? != r.body {
        return Err(invalid());
    }
    Ok(x)
}
fn load(c: &Connection, r: &store::Record) -> rusqlite::Result<Saved> {
    if !store::heads(c, KIND, r.bot, r.chat)?.contains(r) {
        return Err(invalid());
    }
    let s = scope(r.bot, r.chat);
    let receipt = parse(r)?;
    receipt
        .inspect_current(&s, &resolve(c, &s, &receipt.draft.sources)?, now())
        .map_err(|_| invalid())?;
    let bytes = receipt.export_json(&s).map_err(|_| invalid())?.into_bytes();
    Ok(Saved {
        record: r.clone(),
        receipt,
        bytes,
    })
}
pub fn exact_saved(c: &Connection, r: &Saved) -> bool {
    load(c, &r.record).is_ok_and(|v| v == *r)
}
#[derive(Default)]
pub struct Panel {
    pub heads: Vec<store::Record>,
    pub current: Vec<Saved>,
    pub input: TextEdit,
    pub key: TextEdit,
    pub request: TextEdit,
    pub notice: Option<String>,
    scope: Option<m::Scope>,
    old: Option<store::Record>,
    review: Option<(m::ResearchReview, String, String, String)>,
    request_review: Option<(m::RequestReview, String, String, m::Scope)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.old = None;
        self.review = None;
        self.request_review = None;
        self.input.replace_text("");
        self.key.replace_text("");
        self.request.replace_text("");
    }
}
impl State {
    fn travel_research_scope(&self) -> Option<m::Scope> {
        (self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.space_filter == 0
            && !self.current().archived
            && !self.space_select
            && self.table_edit.is_none()
            && self.structured_edit.is_none()
            && self.document_edit.is_none()
            && self.dashboard_edit.is_none())
        .then(|| scope(self.active_bot_id(), self.current().id))
    }
    pub fn refresh_travel_research(&mut self) {
        self.travel_research.clear();
        self.travel_research.heads.clear();
        self.travel_research.current.clear();
        let s = scope(self.active_bot_id(), self.current().id);
        if let Some(db) = &self.store {
            match store::heads(db.connection(), KIND, s.owner_id, s.chat_id) {
                Ok(rows) => {
                    for r in rows {
                        if parse(&r).is_err() {
                            self.travel_research.notice = Some("Retained report invalid.".into());
                            self.travel_research.heads.clear();
                            self.travel_research.current.clear();
                            return;
                        }
                        if let Ok(v) = load(db.connection(), &r) {
                            self.travel_research.current.push(v);
                        }
                        self.travel_research.heads.push(r);
                    }
                }
                Err(_) => {
                    self.travel_research.notice = Some("Report inventory unavailable.".into())
                }
            }
        }
    }
    pub fn begin_travel_research(&mut self) {
        let Some(s) = self.travel_research_scope() else {
            return;
        };
        self.travel_research.clear();
        self.travel_research.scope = Some(s.clone());
        self.travel_research.key.replace_text("travel-1");
        self.travel_research.input.replace_text(
            &serde_json::to_string_pretty(&m::Draft {
                scope: s.clone(),
                title: "Travel research".into(),
                sources: vec![],
                observations: vec![],
            })
            .unwrap_or_default(),
        );
        let unknown = m::Fact::Unknown("Not supplied".to_owned());
        let req = m::Request {
            scope: s,
            category: m::Category::Destination,
            context: m::Context {
                destination: "Supply destination".into(),
                origin: unknown.clone(),
                dates: m::Fact::Unknown("Not supplied".into()),
                travelers: 1,
                rooms: m::Fact::Unknown("Not supplied".into()),
                requested_currency: unknown.clone(),
                constraints: unknown,
            },
            target: m::Target::Search("Supply public query".into()),
        };
        self.travel_research
            .request
            .replace_text(&serde_json::to_string_pretty(&req).unwrap_or_default());
    }
    pub fn open_travel_research(&mut self, r: &store::Record) {
        let Some(s) = self.travel_research_scope() else {
            return;
        };
        if (r.bot, r.chat) != (s.owner_id, s.chat_id) || !self.travel_research.heads.contains(r) {
            return;
        }
        let Ok(p) = parse(r) else {
            return;
        };
        self.begin_travel_research();
        self.travel_research.old = Some(r.clone());
        self.travel_research.key.replace_text(&r.key);
        self.travel_research
            .input
            .replace_text(&serde_json::to_string_pretty(&p.draft).unwrap_or_default());
    }
    pub fn review_travel_request(&mut self) {
        self.travel_research.request_review = None;
        let Some(s) = self.travel_research_scope() else {
            return;
        };
        if self.travel_research.scope.as_ref() != Some(&s) {
            return;
        }
        let raw = self.travel_research.request.text.clone();
        let result = (|| {
            if raw.len() > 16384 {
                return Err(invalid());
            }
            let req: m::Request = serde_json::from_str(&raw).map_err(|_| invalid())?;
            if matches!(&req.target,m::Target::Search(x) if x=="Supply public query") {
                return Err(invalid());
            }
            let review = m::RequestReview::prepare(&s, &req).map_err(|_| invalid())?;
            let token = crate::native_session_auth::nonce().map_err(|_| invalid())?;
            Ok((review, token, raw, s))
        })();
        match result {
            Ok(v) => {
                self.travel_research.request_review = Some(v);
                self.travel_research.notice = None;
            }
            Err(_) => self.travel_research.notice = Some("Invalid travel request.".into()),
        }
    }
    pub fn confirm_travel_request(&mut self, token: &str) {
        if self
            .travel_research
            .request_review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, raw, s) = self.travel_research.request_review.take().unwrap();
        if self.travel_research_scope().as_ref() != Some(&s)
            || self.travel_research.scope.as_ref() != Some(&s)
            || self.travel_research.request.text != raw
        {
            return;
        }
        let Ok(request) = serde_json::from_str::<m::Request>(&raw) else {
            return;
        };
        let Ok(intent) = r.into_intent(&s, &request) else {
            return;
        };
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            if !store::owned(tx, s.owner_id, s.chat_id)? || crate::dispatch_pause::get(tx)?.paused {
                return Err(invalid());
            }
            let (op, payload) = match intent {
                m::RetrievalIntent::PublicSearch { payload } => (Operation::McpCall, payload),
                m::RetrievalIntent::PublicPage { url } => (Operation::FetchWebsite, url),
            };
            let run = runs::insert_proposal(tx, s.owner_id, s.chat_id, op, &payload, None)?;
            store::append(
                tx,
                REQUEST_KIND,
                s.owner_id,
                s.chat_id,
                &format!("run-{}", run.id),
                None,
                &serde_json::to_string(&request).map_err(|_| invalid())?,
            )?;
            Ok(run.id)
        });
        self.travel_research.notice = Some(match result {
            Ok(id) => {
                format!("Request #{id} awaiting separate tool approval. No retrieval performed.")
            }
            Err(_) => "Registered retrieval proposal blocked; no request created.".into(),
        });
        self.refresh_runs();
    }
    pub fn attach_travel_source(&mut self, document: i64, block: i64) {
        self.travel_research.review = None;
        let Some(s) = self.travel_research_scope() else {
            return;
        };
        if self.travel_research.scope.as_ref() != Some(&s) {
            return;
        }
        let result = (|| {
            let c = self.store.as_ref().unwrap().connection();
            let source = if document == 0 {
                page(c, &s, block)?
            } else {
                supplied(c, &s, document, block)?
            };
            let mut d: m::Draft =
                serde_json::from_str(&self.travel_research.input.text).map_err(|_| invalid())?;
            if d.scope != s || d.sources.iter().any(|x| x.id == source.id) {
                return Err(invalid());
            }
            d.sources.push(source);
            serde_json::to_string_pretty(&d).map_err(|_| invalid())
        })();
        match result {
            Ok(v) => {
                self.travel_research.input.replace_text(&v);
                self.travel_research.notice = None;
            }
            Err(_) => {
                self.travel_research.notice =
                    Some("Source unavailable, not exact or already attached.".into())
            }
        }
    }
    pub fn review_travel_research(&mut self) {
        self.travel_research.review = None;
        let Some(s) = self.travel_research_scope() else {
            return;
        };
        if self.travel_research.scope.as_ref() != Some(&s) {
            return;
        }
        let raw = self.travel_research.input.text.clone();
        let key = self.travel_research.key.text.clone();
        let result = (|| {
            if raw.len() > m::MAX_JSON_BYTES
                || key.is_empty()
                || key.len() > 64
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(invalid());
            }
            let c = self.store.as_ref().unwrap().connection();
            let head = store::heads(c, KIND, s.owner_id, s.chat_id)?
                .into_iter()
                .find(|r| r.key == key);
            if head != self.travel_research.old {
                return Err(invalid());
            }
            let d = m::Draft::from_json(&s, &raw, now()).map_err(|_| invalid())?;
            let r = m::ResearchReview::prepare(&s, &d, &resolve(c, &s, &d.sources)?, now())
                .map_err(|_| invalid())?;
            let token = crate::native_session_auth::nonce().map_err(|_| invalid())?;
            Ok((r, token, raw, key))
        })();
        match result {
            Ok(v) => {
                self.travel_research.review = Some(v);
                self.travel_research.notice = None;
            }
            Err(_) => {
                self.travel_research.notice =
                    Some("Invalid, stale or foreign research; review unavailable.".into())
            }
        }
    }
    pub fn confirm_travel_research(&mut self, token: &str) {
        if self
            .travel_research
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, raw, key) = self.travel_research.review.take().unwrap();
        let Some(s) = self.travel_research_scope() else {
            return;
        };
        if self.travel_research.scope.as_ref() != Some(&s)
            || raw != self.travel_research.input.text
            || key != self.travel_research.key.text
        {
            return;
        }
        let old = self.travel_research.old.clone();
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            let d = m::Draft::from_json(&s, &raw, now()).map_err(|_| invalid())?;
            let receipt = r
                .accept(&s, &d, &resolve(tx, &s, &d.sources)?, now())
                .map_err(|_| invalid())?;
            store::append(
                tx,
                KIND,
                s.owner_id,
                s.chat_id,
                &key,
                old.as_ref(),
                &receipt.export_json(&s).map_err(|_| invalid())?,
            )?;
            Ok(())
        });
        self.travel_research.notice = Some(
            if result.is_ok() {
                "Exact sourced local research report saved."
            } else {
                "Source, scope or revision changed; review again."
            }
            .into(),
        );
        self.refresh_travel_research();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .gap(6.)
        .w_full()
        .key("travel-research-panel")
        .child(
            rune::text("Travel research — reviewed sources")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        );
    let Some(scope) = s.travel_research_scope() else {
        return c;
    };
    c = c.child(
        rune::text(m::LIMITATIONS)
            .font(k.ty.small)
            .wrap_anywhere()
            .color(k.c.text_base),
    );
    if let Some(n) = &s.travel_research.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    c = c.child(
        Button::new("New travel research report")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_travel_research)
            .build(k)
            .key("travel-research-new"),
    );
    for r in &s.travel_research.heads {
        if (r.bot, r.chat) != (scope.owner_id, scope.chat_id) {
            continue;
        }
        let snap = r.clone();
        if let Some(v) = s.travel_research.current.iter().find(|v| v.record == *r) {
            c = c.child(
                rune::text(format!(
                    "{} · revision {} · {:?}",
                    v.receipt.draft.title,
                    r.revision,
                    v.receipt.inspection()
                ))
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
            );
            let e = v.clone();
            c = c.child(
                Button::new("Export exact research JSON")
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.pick_generated_export(
                            crate::reviewed_file_export::GeneratedSource::TravelResearch(e.clone()),
                            "json",
                            tx,
                        )
                    })
                    .build(k)
                    .key(format!("travel-research-export-{}", r.key)),
            );
        } else {
            c = c.child(
                rune::text("Historical receipt — source no longer current; export blocked.")
                    .font(k.ty.small)
                    .color(k.c.text_base),
            );
        }
        c = c.child(
            Button::new("Open saved research")
                .on_press(move |s: &mut State| s.open_travel_research(&snap))
                .build(k)
                .key(format!("travel-research-open-{}", r.key)),
        );
    }
    if s.travel_research.scope.as_ref() == Some(&scope) {
        c = c
            .child(
                TextInput::new(&s.travel_research.request)
                    .label("Public travel retrieval request JSON")
                    .width(None)
                    .height(140.)
                    .on_edit(|s: &mut State| &mut s.travel_research.request)
                    .build(k)
                    .key("travel-request-input"),
            )
            .child(
                Button::new("Review exact retrieval request")
                    .on_press(State::review_travel_request)
                    .build(k)
                    .key("travel-request-review"),
            );
        if let Some((r, t, _, _)) = &s.travel_research.request_review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(r.display_json().unwrap_or_default())
                        .font(k.ty.small)
                        .wrap_anywhere()
                        .color(k.c.text_base),
                )
                .child(
                    Button::new("Create separate tool approval proposal")
                        .on_press(move |s: &mut State| s.confirm_travel_request(&token))
                        .build(k)
                        .key("travel-request-confirm"),
                );
        }
        c=c.child(TextInput::new(&s.travel_research.key).label("Research key").width(None).on_edit(|s:&mut State|&mut s.travel_research.key).height(crate::theme::TOUCH_TARGET).build(k).key("travel-research-key"))
 .child(TextInput::new(&s.travel_research.input).label("Research observations and exact source citations JSON").width(None).height(180.).on_edit(|s:&mut State|&mut s.travel_research.input).build(k).key("travel-research-input"))
 .child(rune::text("Attach a supplied document block containing request, url, title, captured_at and text JSON, or an exact completed reviewed travel page. Discovery snippets are not accepted as observations.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
        for r in s.structured_artifacts.iter().take(32) {
            if let crate::structured_store::Content::Document(d) = &r.content {
                for b in d.blocks.iter().take(16) {
                    if serde_json::from_str::<SuppliedMaterial>(&b.text).is_ok() {
                        let id = r.id;
                        let block = b.id;
                        c = c.child(
                            Button::new(format!("Attach supplied {} block {}", d.title, block))
                                .on_press(move |s: &mut State| s.attach_travel_source(id, block))
                                .build(k)
                                .key(format!("travel-source-{id}-{block}")),
                        );
                    }
                }
            }
        }
        for r in s
            .runs
            .iter()
            .filter(|r| {
                r.bot == scope.owner_id
                    && r.chat == scope.chat_id
                    && r.operation == Operation::FetchWebsite
                    && r.status == Status::Completed
            })
            .take(20)
        {
            let id = r.id;
            c = c.child(
                Button::new(format!("Attach exact reviewed page run {id}"))
                    .on_press(move |s: &mut State| s.attach_travel_source(0, id))
                    .build(k)
                    .key(format!("travel-page-{id}")),
            );
        }
        c = c
            .child(
                Button::new("Review exact research sources and observations")
                    .on_press(State::review_travel_research)
                    .build(k)
                    .key("travel-research-review"),
            )
            .child(
                Button::new("Discard report draft")
                    .on_press(|s: &mut State| s.travel_research.clear())
                    .build(k),
            );
        if let Some((r, t, _, _)) = &s.travel_research.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(format!(
                        "{:?}\n{}",
                        r.inspection(),
                        r.display_json().unwrap_or_default()
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere()
                    .color(k.c.text_base),
                )
                .child(
                    Button::new("Save exact reviewed research")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_travel_research(&token))
                        .build(k)
                        .key("travel-research-save"),
                );
        }
    }
    c
}
