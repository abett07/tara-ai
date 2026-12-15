//! Reviewed owner/chat-scoped itinerary drafts and immutable local revisions.
use crate::{
    app::State, domain_revision_store as store, travel_planner_template::itinerary_plan as model,
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::Connection;
type Result<T> = std::result::Result<T, String>;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn id(key: &str) -> Result<i64> {
    let n = key
        .parse::<i64>()
        .map_err(|_| "Invalid positive record ID.")?;
    if n <= 0 || n.to_string() != key {
        return Err("Invalid positive record ID.".into());
    }
    Ok(n)
}
fn scope(bot: i64, chat: i64) -> model::Scope {
    model::Scope {
        owner_id: bot,
        chat_id: chat,
    }
}
fn history(
    c: &Connection,
    s: &model::Scope,
    key: &str,
) -> Result<Vec<(store::Record, model::SavedItinerary)>> {
    let n = id(key)?;
    store::history(c, "itinerary", s.owner_id, s.chat_id)
        .map_err(|_| "Itinerary history unavailable.".to_owned())?
        .into_iter()
        .filter(|r| r.key == key)
        .map(|r| {
            let v = model::SavedItinerary::reopen_json(s, &r.body)?;
            if v.id != n || v.revision != r.revision as u64 || v.save_json(s)? != r.body {
                return Err("Saved itinerary identity changed.".into());
            }
            Ok((r, v))
        })
        .collect()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub record: store::Record,
    pub title: String,
    pub export: String,
    pub inspection: String,
}
fn project(r: store::Record, v: &model::SavedItinerary, s: &model::Scope) -> Result<Saved> {
    Ok(Saved {
        record: r,
        title: v.draft.title.clone(),
        export: v.export_json(s)?,
        inspection: serde_json::to_string_pretty(&v.inspect(s)?).map_err(|e| e.to_string())?,
    })
}
pub fn list(c: &Connection, bot: i64, chat: i64) -> Result<Vec<Saved>> {
    let s = scope(bot, chat);
    let mut out = vec![];
    for r in
        store::heads(c, "itinerary", bot, chat).map_err(|_| "Itinerary inventory unavailable.")?
    {
        let h = history(c, &s, &r.key)?;
        let (head, v) = h.last().ok_or("Missing itinerary history.")?;
        if head != &r {
            return Err("Itinerary revision changed.".into());
        }
        out.push(project(r, v, &s)?);
    }
    Ok(out)
}
pub fn exact_saved(c: &Connection, r: &Saved) -> bool {
    list(c, r.record.bot, r.record.chat).is_ok_and(|v| v.contains(r))
}
struct Review {
    scope: model::Scope,
    key: String,
    old: Option<Saved>,
    raw: String,
    model: model::Review,
    display: String,
}
fn prepare(
    c: &Connection,
    s: &model::Scope,
    key: &str,
    old: Option<&Saved>,
    raw: &str,
) -> Result<Review> {
    if raw.len() > model::MAX_JSON_BYTES {
        return Err("Itinerary input too large.".into());
    }
    let n = id(key)?;
    let h = history(c, s, key)?;
    let head = h
        .last()
        .map(|(r, v)| project(r.clone(), v, s))
        .transpose()?;
    if head.as_ref() != old {
        return Err("Saved itinerary changed; reopen.".into());
    }
    let d: model::Draft = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let values = h.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
    let model = model::Review::prepare(s, n, &values, values.last(), &d)?;
    let display = format!(
        "{}\nInspection:\n{}",
        model.display_json()?,
        serde_json::to_string_pretty(&model.inspection()?).map_err(|e| e.to_string())?
    );
    Ok(Review {
        scope: s.clone(),
        key: key.into(),
        old: old.cloned(),
        raw: raw.into(),
        model,
        display,
    })
}
fn save(tx: &rusqlite::Transaction<'_>, r: Review) -> rusqlite::Result<()> {
    let h = history(tx, &r.scope, &r.key).map_err(|_| invalid())?;
    if h.last().map(|(row, _)| row) != r.old.as_ref().map(|x| &x.record) {
        return Err(invalid());
    }
    let values = h.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
    let d: model::Draft = serde_json::from_str(&r.raw).map_err(|_| invalid())?;
    let v = r
        .model
        .accept(
            &r.scope,
            id(&r.key).map_err(|_| invalid())?,
            &values,
            values.last(),
            &d,
        )
        .map_err(|_| invalid())?;
    store::append(
        tx,
        "itinerary",
        r.scope.owner_id,
        r.scope.chat_id,
        &r.key,
        r.old.as_ref().map(|x| &x.record),
        &v.save_json(&r.scope).map_err(|_| invalid())?,
    )?;
    Ok(())
}
#[derive(Default)]
pub struct Panel {
    pub rows: Vec<Saved>,
    pub input: TextEdit,
    pub key: TextEdit,
    pub notice: Option<String>,
    scope: Option<model::Scope>,
    old: Option<Saved>,
    review: Option<(Review, String)>,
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
    fn itinerary_scope(&self) -> Option<model::Scope> {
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
    pub fn refresh_itinerary(&mut self) {
        let s = scope(self.active_bot_id(), self.current().id);
        self.itinerary.clear();
        self.itinerary.rows.clear();
        if let Some(db) = &self.store {
            match list(db.connection(), s.owner_id, s.chat_id) {
                Ok(v) => self.itinerary.rows = v,
                Err(e) => self.itinerary.notice = Some(e),
            }
        }
    }
    pub fn begin_itinerary(&mut self) {
        let Some(s) = self.itinerary_scope() else {
            return;
        };
        self.itinerary.clear();
        self.itinerary.scope = Some(s);
        self.itinerary.key.replace_text("1");
        self.itinerary
            .input
            .replace_text(r#"{"title":"Local itinerary","items":[]}"#);
    }
    pub fn open_itinerary(&mut self, row: &Saved) {
        let Some(s) = self.itinerary_scope() else {
            return;
        };
        if row.record.bot != s.owner_id
            || row.record.chat != s.chat_id
            || !self.itinerary.rows.contains(row)
            || !self
                .store
                .as_ref()
                .is_some_and(|db| exact_saved(db.connection(), row))
        {
            return;
        }
        let Ok(v) = model::SavedItinerary::reopen_json(&s, &row.record.body) else {
            return;
        };
        let Ok(raw) = serde_json::to_string_pretty(&v.draft) else {
            return;
        };
        self.itinerary.clear();
        self.itinerary.scope = Some(s);
        self.itinerary.key.replace_text(&row.record.key);
        self.itinerary.input.replace_text(&raw);
        self.itinerary.old = Some(row.clone());
    }
    pub fn review_itinerary(&mut self) {
        self.itinerary.review = None;
        let Some(s) = self.itinerary_scope() else {
            return;
        };
        if self.itinerary.scope.as_ref() != Some(&s) {
            return;
        }
        let result = prepare(
            self.store.as_ref().unwrap().connection(),
            &s,
            &self.itinerary.key.text,
            self.itinerary.old.as_ref(),
            &self.itinerary.input.text,
        )
        .and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?,
            ))
        });
        match result {
            Ok(v) => {
                self.itinerary.review = Some(v);
                self.itinerary.notice = None;
            }
            Err(e) => self.itinerary.notice = Some(e),
        }
    }
    pub fn confirm_itinerary(&mut self, token: &str) {
        if self.itinerary.review.as_ref().is_none_or(|r| r.1 != token) {
            return;
        }
        let (r, _) = self.itinerary.review.take().unwrap();
        if self.itinerary_scope().as_ref() != Some(&r.scope)
            || self.itinerary.scope.as_ref() != Some(&r.scope)
            || self.itinerary.old != r.old
            || self.itinerary.key.text != r.key
            || self.itinerary.input.text != r.raw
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
            .intelligence_write(|tx| save(tx, r));
        self.itinerary.notice = Some(
            if result.is_ok() {
                "Exact local itinerary revision saved."
            } else {
                "Scope or itinerary changed; review again."
            }
            .into(),
        );
        self.refresh_itinerary();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .gap(8.)
        .w_full()
        .key("local-itinerary-panel")
        .child(
            rune::text("Travel itineraries")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            rune::text(model::LIMITATIONS)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    if let Some(n) = &s.itinerary.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    let Some(scope) = s.itinerary_scope() else {
        return c;
    };
    c = c.child(
        Button::new("New local itinerary")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_itinerary)
            .build(k)
            .key("itinerary-new"),
    );
    for row in &s.itinerary.rows {
        if row.record.bot != scope.owner_id || row.record.chat != scope.chat_id {
            continue;
        }
        let r = row.clone();
        let e = row.clone();
        let key = &row.record.key;
        c = c.child(
            rune::col()
                .gap(6.)
                .key(format!("itinerary-row-{key}"))
                .child(
                    rune::text(format!("{} · revision {}", row.title, row.record.revision))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(
                    rune::text(&row.inspection)
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    Button::new("Open saved itinerary")
                        .on_press(move |s: &mut State| s.open_itinerary(&r))
                        .build(k)
                        .key(format!("itinerary-open-{key}")),
                )
                .child(
                    Button::new("Export reviewed itinerary JSON")
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            s.pick_generated_export(
                                crate::reviewed_file_export::GeneratedSource::Itinerary(e.clone()),
                                "json",
                                tx,
                            )
                        })
                        .build(k)
                        .key(format!("itinerary-export-{key}")),
                ),
        );
    }
    if s.itinerary.scope.as_ref() == Some(&scope) {
        c=c.child(rune::text("Supply title and items: id, date, place, activity, clock (basis/start/end or null), cost_minor and currency (null when unknown).").font(k.ty.small).color(k.c.text_base).wrap_anywhere())
 .child(TextInput::new(&s.itinerary.key).label("Positive record ID").width(None).on_edit(|s:&mut State|&mut s.itinerary.key).height(crate::theme::TOUCH_TARGET).build(k).key("itinerary-id"))
 .child(TextInput::new(&s.itinerary.input).label("Itinerary JSON").width(None).height(160.).on_edit(|s:&mut State|&mut s.itinerary.input).build(k).key("itinerary-input"))
 .child(Button::new("Review itinerary and supplied totals").on_press(State::review_itinerary).build(k).key("itinerary-review"))
 .child(Button::new("Discard itinerary draft").on_press(|s:&mut State|s.itinerary.clear()).build(k));
        if let Some((r, t)) = &s.itinerary.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(&r.display)
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    Button::new("Save exact reviewed itinerary")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_itinerary(&token))
                        .build(k)
                        .key("itinerary-save"),
                );
        }
    }
    c
}
