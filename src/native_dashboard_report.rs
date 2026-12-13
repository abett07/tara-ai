//! Native exact revision-bound interactive local report.
use crate::{
    app::State,
    dashboard_store::{Widget, interactive_report as report},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::Connection;
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub bot: i64,
    pub chat: i64,
    pub projection: report::Projection,
    pub bytes: Vec<u8>,
}
pub fn load(c: &Connection, bot: i64, chat: i64, w: &Widget) -> rusqlite::Result<Saved> {
    let projection = report::open(c, bot, chat, w, 100)?;
    let bytes = report::export(c, bot, chat, &projection)?;
    Ok(Saved {
        bot,
        chat,
        projection,
        bytes,
    })
}
pub fn exact_saved(c: &Connection, r: &Saved) -> bool {
    load(c, r.bot, r.chat, &r.projection.widget).is_ok_and(|v| v == *r)
}
#[derive(Default)]
pub struct Panel {
    pub input: TextEdit,
    pub rows: Vec<Saved>,
    selected: Option<Saved>,
    review: Option<(report::SelectionReview, String, String)>,
    pub notice: Option<String>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.selected = None;
        self.review = None;
        self.input.replace_text("");
    }
}
impl State {
    fn report_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.space_filter == 0
            && !self.current().archived
            && !self.space_select
            && self.dashboard_edit.is_none()
            && self.table_edit.is_none()
            && self.structured_edit.is_none()
            && self.document_edit.is_none())
        .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn refresh_interactive_reports(&mut self) {
        self.interactive_report.clear();
        self.interactive_report.rows.clear();
        let (bot, chat) = (self.active_bot_id(), self.current().id);
        if let Some(db) = &self.store {
            for w in &self.dashboard_widgets {
                if let Ok(r) = load(db.connection(), bot, chat, w) {
                    self.interactive_report.rows.push(r);
                }
            }
        }
    }
    pub fn begin_interactive_report(&mut self, w: &Widget) {
        let Some((bot, chat)) = self.report_scope() else {
            return;
        };
        if !self.dashboard_widgets.contains(w) {
            return;
        }
        self.interactive_report.clear();
        match load(self.store.as_ref().unwrap().connection(), bot, chat, w) {
            Ok(r) => {
                self.interactive_report.input.replace_text(
                    &serde_json::to_string(&r.projection.selection).unwrap_or_default(),
                );
                self.interactive_report.selected = Some(r);
                self.interactive_report.notice = None;
            }
            Err(_) => {
                self.interactive_report.notice =
                    Some("Exact report source unavailable; refresh card first.".into())
            }
        }
    }
    pub fn review_interactive_report(&mut self) {
        self.interactive_report.review = None;
        let Some((bot, chat)) = self.report_scope() else {
            return;
        };
        let Some(old) = &self.interactive_report.selected else {
            return;
        };
        let raw = self.interactive_report.input.text.clone();
        let result = (|| {
            if raw.len() > 8192
                || old.bot != bot
                || old.chat != chat
                || !exact_saved(self.store.as_ref().unwrap().connection(), old)
            {
                return Err("Saved report changed; reopen.".to_owned());
            }
            let selection =
                serde_json::from_str::<report::Selection>(&raw).map_err(|e| e.to_string())?;
            let nonce =
                crate::native_session_auth::nonce().map_err(|_| "Review token unavailable.")?;
            let r = report::preview_selection(
                self.store.as_ref().unwrap().connection(),
                bot,
                chat,
                &old.projection.widget,
                &selection,
                100,
                &nonce,
            )
            .map_err(|_| "Invalid or changed report selection.")?;
            Ok((r, nonce, raw))
        })();
        match result {
            Ok(v) => {
                self.interactive_report.review = Some(v);
                self.interactive_report.notice = None;
            }
            Err(e) => self.interactive_report.notice = Some(e),
        }
    }
    pub fn confirm_interactive_report(&mut self, token: &str) {
        if self
            .interactive_report
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (review, _, raw) = self.interactive_report.review.take().unwrap();
        let Some((bot, chat)) = self.report_scope() else {
            return;
        };
        if raw != self.interactive_report.input.text {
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
            .intelligence_write(|tx| report::confirm_selection(tx, bot, chat, &review, token));
        self.interactive_report.notice = Some(
            if result.is_ok() {
                "Exact report filter revision saved."
            } else {
                "Report source, policy or revision changed; review again."
            }
            .into(),
        );
        self.refresh_tables();
    }
}
fn projection(p: &report::Projection, k: &rune_kit::Kit) -> rune::El {
    let mut c = rune::col().gap(5.).w_full().child(
        rune::text(format!(
            "Interactive report · {} matched / {} source rows · {} omitted",
            p.matched, p.total, p.omitted
        ))
        .font(k.ty.ui_medium)
        .color(k.c.text_base),
    );
    if let Some(s) = &p.summary {
        c = c.child(
            rune::text(format!(
                "{}: {:?} · numeric {} · missing {} · text {}",
                p.widget.config.aggregate.label(),
                p.widget.config.aggregate.value(s),
                s.numeric,
                s.missing,
                s.text
            ))
            .font(k.ty.small)
            .color(k.c.text_base)
            .wrap_anywhere(),
        );
    }
    c = c.child(
        rune::text(p.columns.join(" | "))
            .font(k.ty.small)
            .color(k.c.text_base)
            .wrap_anywhere(),
    );
    for r in &p.rows {
        c = c.child(
            rune::text(format!("Row {} · {}", r.source_row, r.cells.join(" | ")))
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    c
}
pub fn card(s: &State, k: &rune_kit::Kit, w: &Widget) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .gap(6.)
        .w_full()
        .key(format!("interactive-report-{}", w.id));
    let Some((bot, chat)) = s.report_scope() else {
        return c;
    };
    let Some(row) = s
        .interactive_report
        .rows
        .iter()
        .find(|r| r.bot == bot && r.chat == chat && r.projection.widget == *w)
    else {
        return c.child(
            rune::text("Exact report projection unavailable.")
                .font(k.ty.small)
                .color(k.c.text_base),
        );
    };
    // Even an empty selection is explicit and exportable.
    c = c.child(projection(&row.projection, k));
    let snap = w.clone();
    let e = row.clone();
    c = c
        .child(
            Button::new("Edit interactive report selection")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.begin_interactive_report(&snap))
                .build(k)
                .key(format!("interactive-report-edit-{}", w.id)),
        )
        .child(
            Button::new("Export exact selected report JSON")
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.pick_generated_export(
                        crate::reviewed_file_export::GeneratedSource::DashboardReport(e.clone()),
                        "json",
                        tx,
                    )
                })
                .build(k)
                .key(format!("interactive-report-export-{}", w.id)),
        );
    if s.interactive_report.selected.as_ref() == Some(row) {
        c=c.child(rune::text("Filters are ANDed. Example: {\u{22}filters\u{22}:[{\u{22}column\u{22}:\u{22}Amount\u{22},\u{22}predicate\u{22}:{\u{22}NumberRange\u{22}:{\u{22}minimum\u{22}:0,\u{22}maximum\u{22}:null}}}],\u{22}columns\u{22}:[]}. Missing, Present and TextEquals also supported.").font(k.ty.small).color(k.c.text_base).wrap_anywhere())
 .child(TextInput::new(&s.interactive_report.input).label("Selected filters and columns JSON").width(None).height(130.).on_edit(|s:&mut State|&mut s.interactive_report.input).build(k).key("interactive-report-input"))
 .child(Button::new("Review selected rows").on_press(State::review_interactive_report).build(k).key("interactive-report-review"))
 .child(Button::new("Discard selection").on_press(|s:&mut State|s.interactive_report.clear()).build(k));
        if let Some((r, token, _)) = &s.interactive_report.review {
            let token = token.clone();
            c = c.child(projection(r.preview(), k)).child(
                Button::new("Save exact reviewed selection")
                    .variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut State| s.confirm_interactive_report(&token))
                    .build(k)
                    .key("interactive-report-save"),
            );
        }
    }
    c
}
