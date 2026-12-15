//! Native review and storage adapter for exact local recipe revisions and weekly plans.
use crate::{
    app::State,
    domain_revision_store as store,
    meal_planner_template::{
        self as meal, SavedWeeklyPlan, WeeklyPlanDraft,
        recipe_organization::{self as recipe, RecipeDraft, SavedRecipe},
    },
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction};
use std::time::{Duration, Instant};
type Result<T> = std::result::Result<T, String>;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn id(r: &store::Record) -> Result<i64> {
    let id = r.key.parse::<i64>().map_err(|_| "Invalid identity.")?;
    if id <= 0 || id.to_string() != r.key {
        return Err("Invalid identity.".into());
    }
    Ok(id)
}
fn recipes(c: &Connection, bot: i64, chat: i64) -> Result<Vec<SavedRecipe>> {
    let mut out = vec![];
    for r in store::history(c, "recipe", bot, chat).map_err(|_| "Recipe history unavailable.")? {
        let x = SavedRecipe::reopen_json(bot, &r.body)?;
        if x.reference.id != id(&r)?
            || x.reference.revision != r.revision as u64
            || serde_json::to_string(&x).map_err(|e| e.to_string())? != r.body
        {
            return Err("Recipe history changed.".into());
        }
        out.push(x);
    }
    Ok(out)
}
fn plan(c: &Connection, r: &store::Record, rs: &[SavedRecipe]) -> Result<SavedWeeklyPlan> {
    if !store::owned(c, r.bot, r.chat).map_err(|_| "Scope unavailable.")? {
        return Err("Scope unavailable.".into());
    }
    let x: SavedWeeklyPlan = serde_json::from_str(&r.body).map_err(|e| e.to_string())?;
    if x.id != id(r)?
        || x.revision != r.revision as u64
        || x.owner != r.bot
        || serde_json::to_string(&x).map_err(|e| e.to_string())? != r.body
    {
        return Err("Plan history changed.".into());
    }
    x.inspect(r.bot, rs)?;
    Ok(x)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub record: store::Record,
    pub title: String,
    pub export: String,
    pub inspection: String,
}
fn project(c: &Connection, r: store::Record, rs: &[SavedRecipe]) -> Result<Saved> {
    let (title, export, inspection) = match r.kind.as_str() {
        "recipe" => {
            let x = SavedRecipe::reopen_json(r.bot, &r.body)?;
            if x.reference.id != id(&r)? || x.reference.revision != r.revision as u64 {
                return Err("Recipe identity changed.".into());
            }
            let e = x.export_json(r.bot)?;
            (x.recipe.title, e.clone(), e)
        }
        "meal" => {
            let x = plan(c, &r, rs)?;
            let view = x.inspect(r.bot, rs)?;
            let e = x.export_json(r.bot, rs)?;
            (
                x.draft.title,
                e,
                serde_json::to_string_pretty(&view).map_err(|e| e.to_string())?,
            )
        }
        _ => return Err("Unsupported local record.".into()),
    };
    Ok(Saved {
        record: r,
        title,
        export,
        inspection,
    })
}
pub fn list(c: &Connection, bot: i64, chat: i64) -> Result<Vec<Saved>> {
    let rs = recipes(c, bot, chat)?;
    let mut out = vec![];
    for k in ["recipe", "meal"] {
        for r in store::heads(c, k, bot, chat).map_err(|_| "Domain history unavailable.")? {
            out.push(project(c, r, &rs)?);
        }
    }
    Ok(out)
}
pub fn exact_saved(c: &Connection, r: &Saved) -> bool {
    list(c, r.record.bot, r.record.chat).is_ok_and(|v| v.contains(r))
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Review {
    bot: i64,
    chat: i64,
    kind: String,
    key: String,
    old: Option<Saved>,
    raw: String,
    body: String,
    display: String,
}
fn prepare(
    c: &Connection,
    bot: i64,
    chat: i64,
    kind: &str,
    key: &str,
    old: Option<&Saved>,
    raw: &str,
) -> Result<Review> {
    if raw.len() > 128 * 1024 || !matches!(kind, "recipe" | "meal") {
        return Err("Invalid or oversized input.".into());
    }
    let n = key
        .parse::<i64>()
        .map_err(|_| "Enter positive numeric ID.")?;
    if n <= 0 || n.to_string() != key {
        return Err("Enter positive numeric ID.".into());
    }
    let rs = recipes(c, bot, chat)?;
    let hist = store::history(c, kind, bot, chat)
        .map_err(|_| "History unavailable.")?
        .into_iter()
        .filter(|r| r.key == key)
        .collect::<Vec<_>>();
    let current = hist
        .last()
        .cloned()
        .map(|r| project(c, r, &rs))
        .transpose()?;
    if current.as_ref() != old {
        return Err("Stale or foreign selection; reopen.".into());
    }
    let (body, display) = if kind == "recipe" {
        let d: RecipeDraft = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let h = rs
            .iter()
            .filter(|r| r.reference.id == n)
            .cloned()
            .collect::<Vec<_>>();
        let x = recipe::save_recipe(bot, n, &h, h.last().map(|r| &r.reference), &d)?;
        (
            serde_json::to_string(&x).map_err(|e| e.to_string())?,
            x.export_json(bot)?,
        )
    } else {
        let d: WeeklyPlanDraft = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let h = hist
            .iter()
            .map(|r| plan(c, r, &rs))
            .collect::<Result<Vec<_>>>()?;
        let x = meal::save_weekly_plan(bot, n, &h, h.last(), &d, &rs)?;
        let display =
            serde_json::to_string_pretty(&x.inspect(bot, &rs)?).map_err(|e| e.to_string())?;
        (
            serde_json::to_string(&x).map_err(|e| e.to_string())?,
            display,
        )
    };
    Ok(Review {
        bot,
        chat,
        kind: kind.into(),
        key: key.into(),
        old: old.cloned(),
        raw: raw.into(),
        body,
        display,
    })
}
fn save(tx: &Transaction<'_>, r: &Review) -> rusqlite::Result<()> {
    if prepare(tx, r.bot, r.chat, &r.kind, &r.key, r.old.as_ref(), &r.raw).map_err(|_| invalid())?
        != *r
    {
        return Err(invalid());
    }
    store::append(
        tx,
        &r.kind,
        r.bot,
        r.chat,
        &r.key,
        r.old.as_ref().map(|x| &x.record),
        &r.body,
    )?;
    Ok(())
}
#[derive(Default)]
pub struct Panel {
    pub rows: Vec<Saved>,
    pub input: TextEdit,
    pub key: TextEdit,
    kind: Option<String>,
    scope: Option<(i64, i64)>,
    old: Option<Saved>,
    review: Option<(Review, String, Instant)>,
    pub notice: Option<String>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.kind = None;
        self.scope = None;
        self.old = None;
        self.review = None;
        self.input.replace_text("");
        self.key.replace_text("");
    }
}
impl State {
    fn recipe_scope(&self) -> Option<(i64, i64)> {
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
    pub fn refresh_recipe_plan(&mut self) {
        self.recipe_plan.rows.clear();
        let (bot, chat) = (self.active_bot_id(), self.current().id);
        if self.recipe_plan.scope.is_some_and(|s| s != (bot, chat)) {
            self.recipe_plan.clear();
        }
        if let Some(db) = &self.store {
            match list(db.connection(), bot, chat) {
                Ok(v) => self.recipe_plan.rows = v,
                Err(e) => self.recipe_plan.notice = Some(e),
            }
        }
    }
    pub fn begin_recipe_plan(&mut self, kind: &str) {
        let Some(scope) = self.recipe_scope() else {
            return;
        };
        if !matches!(kind, "recipe" | "meal") {
            return;
        }
        self.recipe_plan.clear();
        self.recipe_plan.scope = Some(scope);
        self.recipe_plan.kind = Some(kind.into());
        self.recipe_plan.key.replace_text("1");
        self.recipe_plan.input.replace_text(if kind=="recipe"{r#"{"title":"Recipe","ingredients":[],"instructions":[],"servings":null}"#}else{r#"{"title":"Weekly plan","week_start":"2026-12-14","slots":[{"day":1,"meal":"Dinner","planned":null}]}"#});
    }
    pub fn open_recipe_plan(&mut self, row: &Saved) {
        let Some(scope) = self.recipe_scope() else {
            return;
        };
        if (row.record.bot, row.record.chat) != scope
            || !self.recipe_plan.rows.contains(row)
            || !self
                .store
                .as_ref()
                .is_some_and(|db| exact_saved(db.connection(), row))
        {
            return;
        }
        let data = if row.record.kind == "recipe" {
            SavedRecipe::reopen_json(scope.0, &row.record.body)
                .and_then(|x| serde_json::to_string(&x.recipe).map_err(|e| e.to_string()))
        } else {
            serde_json::from_str::<SavedWeeklyPlan>(&row.record.body)
                .and_then(|x| serde_json::to_string(&x.draft))
                .map_err(|e| e.to_string())
        };
        let Ok(raw) = data else {
            return;
        };
        self.recipe_plan.clear();
        self.recipe_plan.kind = Some(row.record.kind.clone());
        self.recipe_plan.scope = Some(scope);
        self.recipe_plan.old = Some(row.clone());
        self.recipe_plan.key.replace_text(&row.record.key);
        self.recipe_plan.input.replace_text(&raw);
    }
    pub fn review_recipe_plan(&mut self) {
        self.recipe_plan.review = None;
        let Some((bot, chat)) = self.recipe_scope() else {
            return;
        };
        if self.recipe_plan.scope != Some((bot, chat)) {
            return;
        }
        let Some(k) = &self.recipe_plan.kind else {
            return;
        };
        match prepare(
            self.store.as_ref().unwrap().connection(),
            bot,
            chat,
            k,
            &self.recipe_plan.key.text,
            self.recipe_plan.old.as_ref(),
            &self.recipe_plan.input.text,
        )
        .and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review token unavailable.")?,
                Instant::now() + Duration::from_secs(300),
            ))
        }) {
            Ok(v) => {
                self.recipe_plan.review = Some(v);
                self.recipe_plan.notice = None;
            }
            Err(e) => self.recipe_plan.notice = Some(e),
        }
    }
    pub fn confirm_recipe_plan(&mut self, nonce: &str) {
        if self
            .recipe_plan
            .review
            .as_ref()
            .is_none_or(|r| r.1 != nonce)
        {
            return;
        }
        let (r, _, until) = self.recipe_plan.review.take().unwrap();
        if Instant::now() >= until
            || self.recipe_scope() != Some((r.bot, r.chat))
            || self.recipe_plan.scope != Some((r.bot, r.chat))
            || self.recipe_plan.kind.as_deref() != Some(&r.kind)
            || self.recipe_plan.key.text != r.key
            || self.recipe_plan.old != r.old
            || self.recipe_plan.input.text != r.raw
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
            .intelligence_write(|tx| save(tx, &r));
        if result.is_ok() {
            self.recipe_plan.clear();
            self.recipe_plan.notice = Some("Exact reviewed recipe/plan revision saved.".into());
        } else {
            self.recipe_plan.notice =
                Some("Scope, source or revision changed; review again.".into());
        }
        self.refresh_recipe_plan();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c=rune::col().gap(8.).w_full().key("recipe-plan-panel")
 .child(rune::text("Recipe organization and weekly meal plans").font(k.ty.ui_medium).color(k.c.text_base))
 .child(rune::text("Exact supplied ingredients, servings and instructions; historical recipe revisions retained in plans. No nutrition, allergen or shopping inference.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
    if let Some(n) = &s.recipe_plan.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    if let Some(scope) = s.recipe_scope() {
        for kind in ["recipe", "meal"] {
            c = c.child(
                Button::new(if kind == "recipe" {
                    "New recipe"
                } else {
                    "New weekly recipe plan"
                })
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.begin_recipe_plan(kind))
                .build(k)
                .key(format!("recipe-plan-new-{kind}")),
            );
        }
        for row in &s.recipe_plan.rows {
            if (row.record.bot, row.record.chat) != scope {
                continue;
            }
            let r = row.clone();
            let e = row.clone();
            let suffix = format!("{}-{}", row.record.kind, row.record.key);
            c = c.child(
                rune::col()
                    .gap(6.)
                    .key(format!("recipe-plan-row-{suffix}"))
                    .child(
                        rune::text(format!(
                            "{} #{} · revision {}",
                            row.title, row.record.key, row.record.revision
                        ))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                    )
                    .child(
                        rune::text(&row.inspection)
                            .font(k.ty.small)
                            .wrap_anywhere()
                            .color(k.c.text_base),
                    )
                    .child(
                        Button::new("Open exact saved revision")
                            .on_press(move |s: &mut State| s.open_recipe_plan(&r))
                            .build(k)
                            .key(format!("recipe-plan-open-{suffix}")),
                    )
                    .child(
                        Button::new("Export reviewed JSON")
                            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                s.pick_generated_export(
                                    crate::reviewed_file_export::GeneratedSource::RecipePlan(
                                        e.clone(),
                                    ),
                                    "json",
                                    tx,
                                )
                            })
                            .build(k)
                            .key(format!("recipe-plan-export-{suffix}")),
                    ),
            );
        }
        if s.recipe_plan.scope == Some(scope) {
            c=c.child(rune::text("For plans, copy the exact recipe reference (owner, id, revision, digest) displayed in the saved recipe; scale with {\u{22}servings\u{22}:4} or {\u{22}batches\u{22}:2}. Null planned means blank.").font(k.ty.small).wrap_anywhere().color(k.c.text_base))
 .child(TextInput::new(&s.recipe_plan.key).label("Numeric record ID").width(None).on_edit(|s:&mut State|&mut s.recipe_plan.key).height(crate::theme::TOUCH_TARGET).build(k).key("recipe-plan-id"))
 .child(TextInput::new(&s.recipe_plan.input).label("Recipe or weekly plan JSON").width(None).height(170.).on_edit(|s:&mut State|&mut s.recipe_plan.input).build(k).key("recipe-plan-input"))
 .child(Button::new("Review exact recipe or plan").on_press(State::review_recipe_plan).build(k).key("recipe-plan-review"))
 .child(Button::new("Discard draft").on_press(|s:&mut State|s.recipe_plan.clear()).build(k));
            if let Some((r, nonce, _)) = &s.recipe_plan.review {
                let nonce = nonce.clone();
                c = c
                    .child(
                        rune::text(&r.display)
                            .font(k.ty.small)
                            .wrap_anywhere()
                            .color(k.c.text_base),
                    )
                    .child(
                        Button::new("Save exact reviewed revision")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| s.confirm_recipe_plan(&nonce))
                            .build(k)
                            .key("recipe-plan-save"),
                    );
            }
        }
    }
    c
}
