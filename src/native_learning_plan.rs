//! Reviewed owner/chat-scoped learning_plan drafts and immutable local revisions.
use crate::{
    app::State, domain_revision_store as store,
    study_tracker_template::learning_plan_personalized as model, workspace::Section,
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
        bot_id: bot,
        chat_id: chat,
    }
}
fn history(
    c: &Connection,
    s: &model::Scope,
    key: &str,
) -> Result<Vec<(store::Record, model::SavedPlan)>> {
    let n = id(key)?;
    store::history(c, "learning", s.bot_id, s.chat_id)
        .map_err(|_| "Learning plan history unavailable.".to_owned())?
        .into_iter()
        .filter(|r| r.key == key)
        .map(|r| {
            let v = model::SavedPlan::reopen_json(*s, &r.body)?;
            if v.id != n || v.revision != r.revision as u64 || v.export_json(*s)? != r.body {
                return Err("Saved learning_plan identity changed.".into());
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
fn project(r: store::Record, v: &model::SavedPlan, s: &model::Scope) -> Result<Saved> {
    Ok(Saved {
        record: r,
        title: v.draft.goal.clone(),
        export: v.export_json(*s)?,
        inspection: serde_json::to_string_pretty(&v.inspect(*s)?).map_err(|e| e.to_string())?,
    })
}
pub fn list(c: &Connection, bot: i64, chat: i64) -> Result<Vec<Saved>> {
    let s = scope(bot, chat);
    let mut out = vec![];
    for r in store::heads(c, "learning", bot, chat)
        .map_err(|_| "Learning plan inventory unavailable.")?
    {
        let h = history(c, &s, &r.key)?;
        let (head, v) = h.last().ok_or("Missing learning_plan history.")?;
        if head != &r {
            return Err("Learning plan revision changed.".into());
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
        return Err("Learning plan input too large.".into());
    }
    let n = id(key)?;
    let h = history(c, s, key)?;
    let head = h
        .last()
        .map(|(r, v)| project(r.clone(), v, s))
        .transpose()?;
    if head.as_ref() != old {
        return Err("Saved learning_plan changed; reopen.".into());
    }
    let d: model::Draft = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let values = h.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
    let model = model::review(*s, n, values.last(), &d)?;
    let display=serde_json::to_string_pretty(&serde_json::json!({"scope":model.scope(),"id":model.id(),"expected":model.expected(),"draft":model.draft(),"inspection":model.inspection()})).map_err(|e|e.to_string())?;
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
        .commit(r.scope, id(&r.key).map_err(|_| invalid())?, &values, &d)
        .map_err(|_| invalid())?;
    store::append(
        tx,
        "learning",
        r.scope.bot_id,
        r.scope.chat_id,
        &r.key,
        r.old.as_ref().map(|x| &x.record),
        &v.export_json(r.scope).map_err(|_| invalid())?,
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
    fn learning_plan_scope(&self) -> Option<model::Scope> {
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
    pub fn refresh_learning_plan(&mut self) {
        let s = scope(self.active_bot_id(), self.current().id);
        self.learning_plan.clear();
        self.learning_plan.rows.clear();
        if let Some(db) = &self.store {
            match list(db.connection(), s.bot_id, s.chat_id) {
                Ok(v) => self.learning_plan.rows = v,
                Err(e) => self.learning_plan.notice = Some(e),
            }
        }
    }
    pub fn begin_learning_plan(&mut self) {
        let Some(s) = self.learning_plan_scope() else {
            return;
        };
        self.learning_plan.clear();
        self.learning_plan.scope = Some(s);
        self.learning_plan.key.replace_text("1");
        self.learning_plan.input.replace_text(r#"{"goal":"Learning goal","level":null,"preferences":[],"daily_minutes":30,"horizon_days":7,"lessons":[]}"#);
    }
    pub fn open_learning_plan(&mut self, row: &Saved) {
        let Some(s) = self.learning_plan_scope() else {
            return;
        };
        if row.record.bot != s.bot_id
            || row.record.chat != s.chat_id
            || !self.learning_plan.rows.contains(row)
            || !self
                .store
                .as_ref()
                .is_some_and(|db| exact_saved(db.connection(), row))
        {
            return;
        }
        let Ok(v) = model::SavedPlan::reopen_json(s, &row.record.body) else {
            return;
        };
        let Ok(raw) = serde_json::to_string_pretty(&v.draft) else {
            return;
        };
        self.learning_plan.clear();
        self.learning_plan.scope = Some(s);
        self.learning_plan.key.replace_text(&row.record.key);
        self.learning_plan.input.replace_text(&raw);
        self.learning_plan.old = Some(row.clone());
    }
    pub fn review_learning_plan(&mut self) {
        self.learning_plan.review = None;
        let Some(s) = self.learning_plan_scope() else {
            return;
        };
        if self.learning_plan.scope.as_ref() != Some(&s) {
            return;
        }
        let result = prepare(
            self.store.as_ref().unwrap().connection(),
            &s,
            &self.learning_plan.key.text,
            self.learning_plan.old.as_ref(),
            &self.learning_plan.input.text,
        )
        .and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?,
            ))
        });
        match result {
            Ok(v) => {
                self.learning_plan.review = Some(v);
                self.learning_plan.notice = None;
            }
            Err(e) => self.learning_plan.notice = Some(e),
        }
    }
    pub fn confirm_learning_plan(&mut self, token: &str) {
        if self
            .learning_plan
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _) = self.learning_plan.review.take().unwrap();
        if self.learning_plan_scope().as_ref() != Some(&r.scope)
            || self.learning_plan.scope.as_ref() != Some(&r.scope)
            || self.learning_plan.old != r.old
            || self.learning_plan.key.text != r.key
            || self.learning_plan.input.text != r.raw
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
        self.learning_plan.notice = Some(
            if result.is_ok() {
                "Exact local learning plan revision saved."
            } else {
                "Scope or learning_plan changed; review again."
            }
            .into(),
        );
        self.refresh_learning_plan();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c=rune::col().gap(8.).w_full().key("local-learning-plan-panel")
 .child(rune::text("Personalized learning plans").font(k.ty.ui_medium).color(k.c.text_base))
 .child(rune::text("Supplied goals and observations only; relative planning days, no inferred mastery, grading or enrollment.").font(k.ty.small).color(k.c.text_base).wrap_anywhere());
    if let Some(n) = &s.learning_plan.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    let Some(scope) = s.learning_plan_scope() else {
        return c;
    };
    c = c.child(
        Button::new("New local learning plan")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_learning_plan)
            .build(k)
            .key("learning-plan-new"),
    );
    for row in &s.learning_plan.rows {
        if row.record.bot != scope.bot_id || row.record.chat != scope.chat_id {
            continue;
        }
        let r = row.clone();
        let e = row.clone();
        let key = &row.record.key;
        c = c.child(
            rune::col()
                .gap(6.)
                .key(format!("learning-plan-row-{key}"))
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
                    Button::new("Open saved learning_plan")
                        .on_press(move |s: &mut State| s.open_learning_plan(&r))
                        .build(k)
                        .key(format!("learning-plan-open-{key}")),
                )
                .child(
                    Button::new("Export reviewed learning plan JSON")
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            s.pick_generated_export(
                                crate::reviewed_file_export::GeneratedSource::LearningPlan(
                                    e.clone(),
                                ),
                                "json",
                                tx,
                            )
                        })
                        .build(k)
                        .key(format!("learning-plan-export-{key}")),
                ),
        );
    }
    if s.learning_plan.scope.as_ref() == Some(&scope) {
        c=c.child(rune::text("Supply goal, level, preferences, daily_minutes, horizon_days and lessons with stable IDs, prerequisites, planned minutes and explicit observed_status/progress. Unknown is null.").font(k.ty.small).color(k.c.text_base).wrap_anywhere())
 .child(TextInput::new(&s.learning_plan.key).label("Positive record ID").width(None).on_edit(|s:&mut State|&mut s.learning_plan.key).height(crate::theme::TOUCH_TARGET).build(k).key("learning-plan-id"))
 .child(TextInput::new(&s.learning_plan.input).label("Learning plan JSON").width(None).height(160.).on_edit(|s:&mut State|&mut s.learning_plan.input).build(k).key("learning-plan-input"))
 .child(Button::new("Review exact learning plan and schedule").on_press(State::review_learning_plan).build(k).key("learning-plan-review"))
 .child(Button::new("Discard learning_plan draft").on_press(|s:&mut State|s.learning_plan.clear()).build(k));
        if let Some((r, t)) = &s.learning_plan.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(&r.display)
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    Button::new("Save exact reviewed learning_plan")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_learning_plan(&token))
                        .build(k)
                        .key("learning-plan-save"),
                );
        }
    }
    c
}
