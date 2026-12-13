//! Exact whole-dashboard arrangement review and responsive native display.
use crate::{
    app::State, dashboard_grid_layout::WidgetRect, dashboard_layout_store as model,
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::Connection;
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub bot: i64,
    pub chat: i64,
    pub layout: model::Layout,
    pub bytes: Vec<u8>,
}
pub fn load(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<Saved> {
    let invalid = || rusqlite::Error::InvalidQuery;
    if !crate::domain_revision_store::owned(c, bot, chat)? || crate::dispatch_pause::get(c)?.paused
    {
        return Err(invalid());
    }
    let ws = crate::dashboard_store::list(c, bot)?;
    let layout = model::get(c, bot, &ws)?;
    model::history(c, bot, chat, &layout)?;
    let mut reports = vec![];
    for r in &layout.rects {
        let w = ws.iter().find(|w| w.id == r.id).ok_or_else(invalid)?;
        let p = crate::dashboard_store::interactive_report::open(c, bot, chat, w, 200)?;
        if p.omitted != 0 {
            return Err(invalid());
        }
        let b = crate::dashboard_store::interactive_report::export(c, bot, chat, &p)?;
        reports.push(serde_json::from_slice::<serde_json::Value>(&b).map_err(|_| invalid())?);
    }
    let bytes=serde_json::to_vec(&serde_json::json!({"format":"tara.dashboard-arrangement.v1","bot":bot,"chat":chat,"layout":layout,"reports":reports})).map_err(|_|invalid())?;
    if bytes.len() > 1024 * 1024 {
        return Err(invalid());
    }
    Ok(Saved {
        bot,
        chat,
        layout,
        bytes,
    })
}
pub fn exact_saved(c: &Connection, r: &Saved) -> bool {
    load(c, r.bot, r.chat).is_ok_and(|v| v == *r)
}
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    rects: Vec<WidgetRect>,
    choices: Vec<model::WidgetChoice>,
}
#[derive(Default)]
pub struct Panel {
    pub input: TextEdit,
    pub notice: Option<String>,
    pub saved: Option<Saved>,
    scope: Option<(i64, i64)>,
    expected: Option<model::Layout>,
    review: Option<(model::ArrangementReview, String, String)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.expected = None;
        self.review = None;
        self.input.replace_text("");
    }
}
impl State {
    fn arrangement_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.space_filter == 0
            && !self.current().archived
            && !self.space_select
            && self.dashboard_rect_edit.is_none()
            && self.dashboard_edit.is_none()
            && self.table_edit.is_none()
            && self.structured_edit.is_none()
            && self.document_edit.is_none())
        .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn refresh_arrangement(&mut self) {
        self.arrangement.clear();
        self.arrangement.saved = None;
        let (bot, chat) = (self.active_bot_id(), self.current().id);
        if let Some(db) = &self.store {
            self.arrangement.saved = load(db.connection(), bot, chat).ok();
        }
    }
    pub fn begin_arrangement(&mut self) {
        let Some((bot, chat)) = self.arrangement_scope() else {
            return;
        };
        let Some(layout) = self.dashboard_layout.clone() else {
            return;
        };
        let d = Draft {
            rects: layout.rects.clone(),
            choices: self
                .dashboard_widgets
                .iter()
                .map(|w| model::WidgetChoice {
                    id: w.id,
                    config: w.config.clone(),
                })
                .collect(),
        };
        let Ok(raw) = serde_json::to_string_pretty(&d) else {
            return;
        };
        self.arrangement.clear();
        self.arrangement.scope = Some((bot, chat));
        self.arrangement.expected = Some(layout);
        self.arrangement.input.replace_text(&raw);
    }
    pub fn review_arrangement(&mut self) {
        self.arrangement.review = None;
        let Some((bot, chat)) = self.arrangement_scope() else {
            return;
        };
        if self.arrangement.scope != Some((bot, chat)) {
            return;
        }
        let Some(l) = &self.arrangement.expected else {
            return;
        };
        if self.dashboard_layout.as_ref() != Some(l) {
            return;
        }
        let raw = self.arrangement.input.text.clone();
        let result = (|| {
            if raw.len() > 65536 {
                return Err("Arrangement input too large.".to_owned());
            }
            let d: Draft = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let nonce =
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?;
            let r = model::preview_arrangement(
                self.store.as_ref().unwrap().connection(),
                bot,
                chat,
                l,
                &d.rects,
                &d.choices,
                &nonce,
            )
            .map_err(|_| "Arrangement or source invalid or stale.")?;
            Ok((r, nonce, raw))
        })();
        match result {
            Ok(v) => {
                self.arrangement.review = Some(v);
                self.arrangement.notice = None;
            }
            Err(e) => self.arrangement.notice = Some(e),
        }
    }
    pub fn confirm_arrangement(&mut self, token: &str) {
        if self
            .arrangement
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, raw) = self.arrangement.review.take().unwrap();
        let Some((bot, chat)) = self.arrangement_scope() else {
            return;
        };
        if self.arrangement.scope != Some((bot, chat))
            || self.arrangement.input.text != raw
            || self.dashboard_layout.as_ref() != Some(r.before())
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
            .intelligence_write(|tx| model::confirm_arrangement(tx, bot, chat, &r, token));
        self.arrangement.notice = Some(
            if result.is_ok() {
                "Exact arrangement saved."
            } else {
                "Arrangement/source changed; review again."
            }
            .into(),
        );
        self.refresh_tables();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .w_full()
        .gap(6.)
        .key("dashboard-arrangement-panel");
    let Some(scope) = s.arrangement_scope() else {
        return c;
    };
    if let Some(n) = &s.arrangement.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    c = c.child(
        Button::new("Personalize whole dashboard")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_arrangement)
            .build(k)
            .key("arrangement-new"),
    );
    if let Some(r) = &s.arrangement.saved {
        if (r.bot, r.chat) == scope && !r.layout.rects.is_empty() {
            let e = r.clone();
            c = c.child(
                Button::new("Export exact personalized dashboard JSON")
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.pick_generated_export(
                            crate::reviewed_file_export::GeneratedSource::Arrangement(e.clone()),
                            "json",
                            tx,
                        )
                    })
                    .build(k)
                    .key("arrangement-export"),
            );
        }
    }
    if s.arrangement.scope == Some(scope) {
        c=c.child(rune::text("Review complete zero-based logical rectangles and existing widget configs. All widget IDs must be present; size and kind are independent of rectangle geometry. Source links and report selections stay pinned.").font(k.ty.small).wrap_anywhere().color(k.c.text_base))
 .child(TextInput::new(&s.arrangement.input).label("Whole dashboard JSON").width(None).height(180.).on_edit(|s:&mut State|&mut s.arrangement.input).build(k).key("arrangement-input"))
 .child(Button::new("Review complete arrangement").on_press(State::review_arrangement).build(k).key("arrangement-review"))
 .child(Button::new("Discard arrangement").on_press(|s:&mut State|s.arrangement.clear()).build(k));
        if let Some((r, token, _)) = &s.arrangement.review {
            let nonce = token.clone();
            c = c.child(
                rune::text(format!(
                    "Before: {:?}\nAfter: {:?}\nWidget configs: {:?}",
                    r.before().rects,
                    r.rectangles(),
                    r.choices()
                ))
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
            );
            for p in r.reports() {
                c = c.child(
                    rune::text(format!(
                        "Selected current report #{} · {} matched rows",
                        p.widget.id, p.matched
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_base),
                );
            }
            c = c.child(
                Button::new("Save exact reviewed arrangement")
                    .variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut State| s.confirm_arrangement(&nonce))
                    .build(k)
                    .key("arrangement-save"),
            );
        }
    }
    c
}
