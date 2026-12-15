//! Native reviewed, revision-bound inventory and business metric dashboards.
use crate::{
    app::State, domain_revision_store as store, inventory_tracker_template::dashboard as m,
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::Connection;
const KIND: &str = "inventory_dashboard";
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub record: store::Record,
    pub projection: m::Projection,
    pub bytes: Vec<u8>,
}
fn parse(r: &store::Record) -> rusqlite::Result<m::Projection> {
    let p: m::Projection = serde_json::from_str(&r.body).map_err(|_| invalid())?;
    if p.bot != r.bot
        || p.chat != r.chat
        || serde_json::to_string(&p).map_err(|_| invalid())? != r.body
    {
        return Err(invalid());
    }
    Ok(p)
}
fn load(c: &Connection, r: &store::Record) -> rusqlite::Result<Saved> {
    if !store::heads(c, KIND, r.bot, r.chat)?.contains(r) {
        return Err(invalid());
    }
    let projection = parse(r)?;
    let bytes = m::export(c, r.bot, r.chat, &projection)?;
    Ok(Saved {
        record: r.clone(),
        projection,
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
    pub notice: Option<String>,
    scope: Option<(i64, i64)>,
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
    fn inventory_dashboard_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.space_filter == 0
            && !self.current().archived
            && !self.space_select
            && self.table_edit.is_none()
            && self.structured_edit.is_none()
            && self.document_edit.is_none()
            && self.dashboard_edit.is_none())
        .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn refresh_inventory_dashboard(&mut self) {
        self.inventory_dashboard.clear();
        self.inventory_dashboard.heads.clear();
        self.inventory_dashboard.current.clear();
        let (bot, chat) = (self.active_bot_id(), self.current().id);
        if let Some(db) = &self.store {
            match store::heads(db.connection(), KIND, bot, chat) {
                Ok(rows) => {
                    for r in rows {
                        if parse(&r).is_err() {
                            self.inventory_dashboard.notice =
                                Some("Retained dashboard invalid.".into());
                            self.inventory_dashboard.heads.clear();
                            self.inventory_dashboard.current.clear();
                            return;
                        }
                        if let Ok(v) = load(db.connection(), &r) {
                            self.inventory_dashboard.current.push(v);
                        }
                        self.inventory_dashboard.heads.push(r);
                    }
                }
                Err(_) => {
                    self.inventory_dashboard.notice =
                        Some("Dashboard inventory unavailable.".into())
                }
            }
        }
    }
    pub fn begin_inventory_dashboard(&mut self, id: i64) {
        let Some((bot, chat)) = self.inventory_dashboard_scope() else {
            return;
        };
        let Ok(source) = m::pin(self.store.as_ref().unwrap().connection(), bot, chat, id) else {
            return;
        };
        let spec = m::Spec {
            source,
            inventory: None,
            metrics: vec![],
        };
        self.inventory_dashboard.clear();
        self.inventory_dashboard.scope = Some((bot, chat));
        self.inventory_dashboard
            .key
            .replace_text(&format!("stock-{id}"));
        self.inventory_dashboard
            .input
            .replace_text(&serde_json::to_string_pretty(&spec).unwrap_or_default());
    }
    pub fn open_inventory_dashboard(&mut self, r: &store::Record) {
        let Some((bot, chat)) = self.inventory_dashboard_scope() else {
            return;
        };
        if (r.bot, r.chat) != (bot, chat) || !self.inventory_dashboard.heads.contains(r) {
            return;
        }
        let Ok(p) = parse(r) else {
            return;
        };
        self.inventory_dashboard.clear();
        self.inventory_dashboard.scope = Some((bot, chat));
        self.inventory_dashboard.old = Some(r.clone());
        self.inventory_dashboard.key.replace_text(&r.key);
        self.inventory_dashboard
            .input
            .replace_text(&serde_json::to_string_pretty(&p.spec).unwrap_or_default());
    }
    pub fn repin_inventory_dashboard(&mut self) {
        self.inventory_dashboard.review = None;
        let Some((bot, chat)) = self.inventory_dashboard_scope() else {
            return;
        };
        if self.inventory_dashboard.scope != Some((bot, chat)) {
            return;
        }
        let result = (|| {
            let mut p: m::Spec = serde_json::from_str(&self.inventory_dashboard.input.text)
                .map_err(|_| invalid())?;
            p.source = m::pin(
                self.store.as_ref().unwrap().connection(),
                bot,
                chat,
                p.source.table_id,
            )?;
            serde_json::to_string_pretty(&p).map_err(|_| invalid())
        })();
        match result {
            Ok(v) => {
                self.inventory_dashboard.input.replace_text(&v);
                self.inventory_dashboard.notice =
                    Some("Current table pinned; review projected values before saving.".into());
            }
            Err(_) => self.inventory_dashboard.notice = Some("Source unavailable.".into()),
        }
    }
    pub fn review_inventory_dashboard(&mut self) {
        self.inventory_dashboard.review = None;
        let Some((bot, chat)) = self.inventory_dashboard_scope() else {
            return;
        };
        if self.inventory_dashboard.scope != Some((bot, chat)) {
            return;
        }
        let raw = self.inventory_dashboard.input.text.clone();
        let key = self.inventory_dashboard.key.text.clone();
        let result = (|| {
            if raw.len() > 32768
                || key.is_empty()
                || key.len() > 64
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(invalid());
            }
            let c = self.store.as_ref().unwrap().connection();
            let head = store::heads(c, KIND, bot, chat)?
                .into_iter()
                .find(|r| r.key == key);
            if head != self.inventory_dashboard.old {
                return Err(invalid());
            }
            let spec = serde_json::from_str::<m::Spec>(&raw).map_err(|_| invalid())?;
            let token = crate::native_session_auth::nonce().map_err(|_| invalid())?;
            let r = m::review(c, bot, chat, &spec, &token)?;
            Ok((r, token, raw, key))
        })();
        match result {
            Ok(v) => {
                self.inventory_dashboard.review = Some(v);
                self.inventory_dashboard.notice = None;
            }
            Err(_) => {
                self.inventory_dashboard.notice = Some(
                    "Invalid, stale or foreign source/spec/revision; review unavailable.".into(),
                )
            }
        }
    }
    pub fn confirm_inventory_dashboard(&mut self, nonce: &str) {
        if self
            .inventory_dashboard
            .review
            .as_ref()
            .is_none_or(|r| r.1 != nonce)
        {
            return;
        }
        let (r, _, raw, key) = self.inventory_dashboard.review.take().unwrap();
        let Some((bot, chat)) = self.inventory_dashboard_scope() else {
            return;
        };
        if self.inventory_dashboard.scope != Some((bot, chat))
            || raw != self.inventory_dashboard.input.text
            || key != self.inventory_dashboard.key.text
        {
            return;
        }
        let old = self.inventory_dashboard.old.clone();
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            let p = m::confirm(tx, bot, chat, r, nonce)?;
            store::append(
                tx,
                KIND,
                bot,
                chat,
                &key,
                old.as_ref(),
                &serde_json::to_string(&p).map_err(|_| invalid())?,
            )?;
            Ok(())
        });
        self.inventory_dashboard.notice = Some(
            if result.is_ok() {
                "Exact reviewed dashboard revision saved."
            } else {
                "Source, scope or revision changed; review again."
            }
            .into(),
        );
        self.refresh_inventory_dashboard();
    }
}
fn render(p: &m::Projection, k: &rune_kit::Kit) -> rune::El {
    let mut c = rune::col().gap(4.).w_full().child(
        rune::text(format!(
            "Table #{} r{} · supplied observations only",
            p.spec.source.table_id, p.spec.source.revision
        ))
        .font(k.ty.ui_medium)
        .color(k.c.text_base),
    );
    for row in &p.inventory {
        c = c.child(
            rune::text(format!(
                "{} · {} · {:?} · quantity {:?} {:?} · observed {:?} · threshold {:?} · below {:?}",
                row.sku,
                row.title,
                row.location,
                row.quantity,
                row.unit,
                row.observed,
                row.threshold,
                row.below_supplied_threshold
            ))
            .font(k.ty.small)
            .wrap_anywhere()
            .color(k.c.text_base),
        );
    }
    for metric in &p.metrics {
        c = c.child(
            rune::text(format!(
                "{} · {:?} · selected {} · missing {}/{} · unknown unit {}",
                metric.name,
                metric.value,
                metric.selected_rows.len(),
                metric.missing_numerator,
                metric.missing_denominator,
                metric.unknown_unit
            ))
            .font(k.ty.small)
            .wrap_anywhere()
            .color(k.c.text_base),
        );
    }
    c
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .gap(6.)
        .w_full()
        .key("inventory-dashboard-panel")
        .child(
            rune::text("Inventory and business-metric dashboards")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        );
    let Some((bot, chat)) = s.inventory_dashboard_scope() else {
        return c;
    };
    c=c.child(rune::text("Supplied saved tables only; no live stock, merchant availability, restock or automatic purchasing.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
    if let Some(n) = &s.inventory_dashboard.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    for t in s.tables.iter().take(64) {
        let id = t.id;
        c = c.child(
            Button::new(format!("New dashboard from {}", t.title))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.begin_inventory_dashboard(id))
                .build(k)
                .key(format!("inventory-dashboard-new-{id}")),
        );
    }
    for r in &s.inventory_dashboard.heads {
        if (r.bot, r.chat) != (bot, chat) {
            continue;
        }
        let snap = r.clone();
        c = c.child(
            rune::text(format!("{} · revision {}", r.key, r.revision))
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        );
        if let Some(v) = s
            .inventory_dashboard
            .current
            .iter()
            .find(|v| v.record == *r)
        {
            c = c.child(render(&v.projection, k));
            let e = v.clone();
            c = c.child(
                Button::new("Export exact current dashboard JSON")
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.pick_generated_export(
                            crate::reviewed_file_export::GeneratedSource::InventoryDashboard(
                                e.clone(),
                            ),
                            "json",
                            tx,
                        )
                    })
                    .build(k)
                    .key(format!("inventory-dashboard-export-{}", r.key)),
            );
        } else {
            c=c.child(rune::text("Source stale or unavailable; values suppressed. Open and explicitly repin to review refresh.").font(k.ty.small).color(k.c.text_base).wrap_anywhere());
        }
        c = c.child(
            Button::new("Open saved dashboard")
                .on_press(move |s: &mut State| s.open_inventory_dashboard(&snap))
                .build(k)
                .key(format!("inventory-dashboard-open-{}", r.key)),
        );
    }
    if s.inventory_dashboard.scope == Some((bot, chat)) {
        c = c
            .child(
                TextInput::new(&s.inventory_dashboard.key)
                    .label("Dashboard key")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.inventory_dashboard.key)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key("inventory-dashboard-key"),
            )
            .child(
                TextInput::new(&s.inventory_dashboard.input)
                    .label("Exact inventory columns and metric definitions JSON")
                    .width(None)
                    .height(180.)
                    .on_edit(|s: &mut State| &mut s.inventory_dashboard.input)
                    .build(k)
                    .key("inventory-dashboard-input"),
            )
            .child(
                Button::new("Repin current table revision")
                    .on_press(State::repin_inventory_dashboard)
                    .build(k)
                    .key("inventory-dashboard-repin"),
            )
            .child(
                Button::new("Review exact dashboard")
                    .on_press(State::review_inventory_dashboard)
                    .build(k)
                    .key("inventory-dashboard-review"),
            )
            .child(
                Button::new("Discard dashboard draft")
                    .on_press(|s: &mut State| s.inventory_dashboard.clear())
                    .build(k),
            );
        if let Some((r, nonce, _, _)) = &s.inventory_dashboard.review {
            let token = nonce.clone();
            c = c.child(render(r.projection(), k)).child(
                Button::new("Save exact reviewed dashboard")
                    .variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut State| s.confirm_inventory_dashboard(&token))
                    .build(k)
                    .key("inventory-dashboard-save"),
            );
        }
    }
    c
}
