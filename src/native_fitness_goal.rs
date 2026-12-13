//! Private user goal planning, explicit observations, and reviewed local export.
use crate::{
    app::State,
    context_access::Kind,
    fitness_tracker_template::goal_plan::{self as fitness, Observation, Plan, Scope},
    personal::{self, Record},
    structured_store::{self, Content},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction};
use std::time::{Duration, Instant};
type Result<T> = std::result::Result<T, String>;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn scope(g: &Record) -> Scope {
    Scope {
        goal_id: g.id,
        goal_revision: g.revision,
        space_id: None,
    }
}
fn current(c: &Connection, bot: i64, chat: i64, g: &Record) -> Result<()> {
    if g.kind != Kind::Goal
        || g.archived
        || g.done
        || !crate::domain_revision_store::owned(c, bot, chat)
            .map_err(|_| "Workspace unavailable.")?
        || personal::get(c, g.id)
            .map_err(|_| "Goal unavailable.")?
            .as_ref()
            != Some(g)
    {
        return Err("Exact active private goal and conversation required.".into());
    }
    Ok(())
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SuppliedObservation {
    id: String,
    session_id: String,
    date: String,
    actual: Option<fitness::Amount>,
}
fn verify_source(c: &Connection, bot: i64, o: &Observation) -> Result<()> {
    let Some(src) = &o.source else {
        return Ok(());
    };
    let rows = structured_store::list(c, bot).map_err(|_| "Source inventory unavailable.")?;
    let row = rows
        .iter()
        .find(|r| r.id == src.document_id && r.revision == src.revision && r.bot == bot)
        .ok_or("Owned source revision missing.")?;
    let Content::Document(d) = &row.content else {
        return Err("Expected structured source document.".into());
    };
    let b = d
        .blocks
        .iter()
        .find(|b| b.id == src.block_id)
        .ok_or("Source block missing.")?;
    if crate::library::digest(b.text.as_bytes()) != src.digest {
        return Err("Source block changed.".into());
    }
    let x: SuppliedObservation = serde_json::from_str(&b.text)
        .map_err(|_| "Source must contain exact supplied observation JSON.")?;
    if x.id != o.id || x.session_id != o.session_id || x.date != o.date || x.actual != o.actual {
        return Err("Source observation differs.".into());
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub bot: i64,
    pub chat: i64,
    pub goal: Record,
    pub value: fitness::Saved,
}
impl Saved {
    pub fn title(&self) -> &str {
        &self.value.plan.metric
    }
    pub fn export(&self, format: &str) -> Result<Vec<u8>> {
        match format {
            "json" => self.value.plan.export_json(),
            "csv" => self.value.plan.export_csv(),
            _ => Err("Unsupported fitness export.".into()),
        }
        .map(String::into_bytes)
    }
}
fn load(c: &Connection, bot: i64, chat: i64, g: &Record) -> Result<Option<Saved>> {
    current(c, bot, chat, g)?;
    let Some(value) = fitness::load(c, &scope(g))? else {
        return Ok(None);
    };
    for o in &value.plan.observations {
        verify_source(c, bot, o)?;
    }
    Ok(Some(Saved {
        bot,
        chat,
        goal: g.clone(),
        value,
    }))
}
pub fn exact_saved(c: &Connection, r: &Saved) -> bool {
    load(c, r.bot, r.chat, &r.goal).is_ok_and(|v| v.as_ref() == Some(r))
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Review {
    bot: i64,
    chat: i64,
    goal: Record,
    old: Option<Saved>,
    raw: String,
    plan: Plan,
}
fn prepare(
    c: &Connection,
    bot: i64,
    chat: i64,
    g: &Record,
    old: Option<&Saved>,
    raw: &str,
) -> Result<Review> {
    if raw.len() > 128 * 1024 {
        return Err("Fitness input too large.".into());
    }
    if load(c, bot, chat, g)?.as_ref() != old {
        return Err("Saved fitness plan changed; reopen.".into());
    }
    let plan: Plan = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if plan.scope != scope(g) {
        return Err("Goal revision or Space binding changed.".into());
    }
    plan.export_json()?;
    for o in &plan.observations {
        verify_source(c, bot, o)?;
    }
    Ok(Review {
        bot,
        chat,
        goal: g.clone(),
        old: old.cloned(),
        raw: raw.into(),
        plan,
    })
}
fn save(tx: &Transaction<'_>, r: &Review) -> rusqlite::Result<()> {
    if prepare(tx, r.bot, r.chat, &r.goal, r.old.as_ref(), &r.raw).map_err(|_| invalid())? != *r {
        return Err(invalid());
    }
    fitness::save(
        tx,
        &scope(&r.goal),
        r.old.as_ref().map(|x| x.value.revision),
        &r.plan,
        |tx, _, o| verify_source(tx, r.bot, o),
    )
    .map_err(|_| invalid())?;
    Ok(())
}
#[derive(Default)]
pub struct Panel {
    pub rows: Vec<Saved>,
    pub blocked: Vec<(i64, String)>,
    pub input: TextEdit,
    pub notice: Option<String>,
    selected: Option<Record>,
    old: Option<Saved>,
    scope: Option<(i64, i64)>,
    review: Option<(Review, String, Instant)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.selected = None;
        self.old = None;
        self.scope = None;
        self.review = None;
        self.input.replace_text("");
    }
}
impl State {
    fn fitness_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed() && self.section == Some(Section::Goals) && !self.current().archived)
            .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn refresh_fitness_goal(&mut self) {
        let (bot, chat) = (self.active_bot_id(), self.current().id);
        self.fitness_goal.rows.clear();
        self.fitness_goal.blocked.clear();
        if self.fitness_goal.scope.is_some_and(|s| s != (bot, chat)) {
            self.fitness_goal.clear();
        }
        if let Some(db) = &self.store {
            for g in self
                .personal
                .iter()
                .filter(|g| g.kind == Kind::Goal && !g.archived && !g.done)
            {
                match load(db.connection(), bot, chat, g) {
                    Ok(Some(v)) => self.fitness_goal.rows.push(v),
                    Ok(None) => {}
                    Err(e) => self.fitness_goal.blocked.push((g.id, e)),
                }
            }
        }
    }
    pub fn begin_fitness_goal(&mut self, g: &Record) {
        let Some((bot, chat)) = self.fitness_scope() else {
            return;
        };
        if !self.personal.contains(g) {
            return;
        }
        match load(self.store.as_ref().unwrap().connection(), bot, chat, g) {
            Ok(old) => {
                let raw = if let Some(x) = &old {
                    x.value.plan.export_json()
                } else {
                    Ok(serde_json::json!({"scope":scope(g),"metric":"","target":{"value":1,"unit":"minutes"},"start":"","end":"","sessions":[],"observations":[]}).to_string())
                };
                match raw {
                    Ok(raw) => {
                        self.fitness_goal.clear();
                        self.fitness_goal.scope = Some((bot, chat));
                        self.fitness_goal.selected = Some(g.clone());
                        self.fitness_goal.old = old;
                        self.fitness_goal.input.replace_text(&raw);
                    }
                    Err(e) => self.fitness_goal.notice = Some(e),
                }
            }
            Err(e) => self.fitness_goal.notice = Some(e),
        }
    }
    pub fn review_fitness_goal(&mut self) {
        self.fitness_goal.review = None;
        let Some((bot, chat)) = self.fitness_scope() else {
            return;
        };
        if self.fitness_goal.scope != Some((bot, chat)) {
            return;
        }
        let Some(g) = &self.fitness_goal.selected else {
            return;
        };
        match prepare(
            self.store.as_ref().unwrap().connection(),
            bot,
            chat,
            g,
            self.fitness_goal.old.as_ref(),
            &self.fitness_goal.input.text,
        )
        .and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?,
                Instant::now() + Duration::from_secs(300),
            ))
        }) {
            Ok(v) => {
                self.fitness_goal.review = Some(v);
                self.fitness_goal.notice = None;
            }
            Err(e) => self.fitness_goal.notice = Some(e),
        }
    }
    pub fn confirm_fitness_goal(&mut self, token: &str) {
        if self
            .fitness_goal
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, until) = self.fitness_goal.review.take().unwrap();
        if Instant::now() >= until
            || self.fitness_scope() != Some((r.bot, r.chat))
            || self.fitness_goal.scope != Some((r.bot, r.chat))
            || self.fitness_goal.selected.as_ref() != Some(&r.goal)
            || self.fitness_goal.old != r.old
            || self.fitness_goal.input.text != r.raw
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
            self.fitness_goal.clear();
            self.fitness_goal.notice = Some(
                "Exact private fitness plan saved; goal completion and grants unchanged.".into(),
            );
        } else {
            self.fitness_goal.notice =
                Some("Goal, source or revision changed; review again.".into());
        }
        self.refresh_fitness_goal();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit, g: &Record) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .w_full()
        .gap(6.)
        .key(format!("fitness-goal-panel-{}", g.id));
    let Some((bot, chat)) = s.fitness_scope() else {
        return c;
    };
    if g.archived || g.done || g.kind != Kind::Goal {
        return c;
    }
    if let Some((_, e)) = s.fitness_goal.blocked.iter().find(|(id, _)| *id == g.id) {
        return c.child(
            rune::text(format!("Fitness plan unavailable: {e}"))
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    let snap = g.clone();
    c = c.child(
        Button::new("Open private fitness plan")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut State| s.begin_fitness_goal(&snap))
            .build(k)
            .key(format!("fitness-open-{}", g.id)),
    );
    for r in s
        .fitness_goal
        .rows
        .iter()
        .filter(|r| r.goal == *g && r.bot == bot && r.chat == chat)
    {
        if let Ok(p) = r.value.plan.progress() {
            c = c.child(
                rune::text(format!("Fitness plan r{} · {:?}", r.value.revision, p))
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
            );
        }
        for format in ["json", "csv"] {
            let snap = r.clone();
            c = c.child(
                Button::new(format!("Export fitness {format}"))
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.pick_generated_export(
                            crate::reviewed_file_export::GeneratedSource::Fitness(snap.clone()),
                            format,
                            tx,
                        )
                    })
                    .build(k)
                    .key(format!("fitness-export-{}-{format}", g.id)),
            );
        }
    }
    if s.fitness_goal.scope == Some((bot, chat)) && s.fitness_goal.selected.as_ref() == Some(g) {
        c=c.child(rune::text("Supply explicit metric, dates, target, sessions and actual observations. Missing, unknown and zero remain distinct. No medical advice, sensor access, or inferred completion.").font(k.ty.small).color(k.c.text_base).wrap_anywhere())
 .child(TextInput::new(&s.fitness_goal.input).label("Fitness plan JSON").width(None).height(180.).on_edit(|s:&mut State|&mut s.fitness_goal.input).build(k).key("fitness-input"))
 .child(Button::new("Review exact fitness plan").on_press(State::review_fitness_goal).build(k).key("fitness-review"))
 .child(Button::new("Discard draft").on_press(|s:&mut State|s.fitness_goal.clear()).build(k));
        if let Some((r, t, _)) = &s.fitness_goal.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(format!("Review supplied progress: {:?}", r.plan.progress()))
                        .font(k.ty.small)
                        .wrap_anywhere()
                        .color(k.c.text_base),
                )
                .child(
                    Button::new("Save exact reviewed fitness plan")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_fitness_goal(&token))
                        .build(k)
                        .key("fitness-save"),
                );
        }
    }
    c
}
