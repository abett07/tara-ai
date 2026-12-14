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

fn stored_plan(c: &Connection, g: &Record) -> Result<(i64, String, Plan)> {
    let (revision, raw): (i64, String) = c
        .query_row(
            "SELECT revision,body FROM local_fitness_goal_plans WHERE goal_id=?",
            [g.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| "Saved fitness plan unavailable.")?;
    if revision <= 0 || raw.len() > 128 * 1024 {
        return Err("Invalid saved plan.".into());
    }
    let plan: Plan = serde_json::from_str(&raw).map_err(|_| "Invalid saved plan.")?;
    plan.progress()?;
    Ok((revision, raw, plan))
}
/// Same private goal only: foreign goal, Space-bound, future-revision or
/// foreign-observation-scope plans are never recovered, detached or deleted here.
fn plan_scope_ok(old: &Plan, g: &Record) -> Result<()> {
    if old.scope.goal_id != g.id
        || old.scope.space_id.is_some()
        || old.scope.goal_revision > g.revision
        || old.observations.iter().any(|o| o.scope != old.scope)
    {
        return Err("Foreign, future or Space-bound plan cannot be changed here.".into());
    }
    Ok(())
}
fn original_revision_ok(c: &Connection, bot: i64, chat: i64, g: &Record, old: &Plan) -> Result<()> {
    let history = personal::history(c, bot, chat, g).map_err(|_| "Goal history unavailable.")?;
    if !history.iter().any(|v| {
        v.record.revision == old.scope.goal_revision
            && v.record.kind == Kind::Goal
            && !v.record.archived
            && !v.record.done
    }) {
        return Err("Original active goal revision unavailable.".into());
    }
    Ok(())
}

/// An exact user-local recovery review. No data can be added or removed;
/// only a still-current goal and identical source bytes may be rebound.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Recovery {
    bot: i64,
    chat: i64,
    goal: Record,
    revision: i64,
    old_raw: String,
    old: Plan,
    candidate: Plan,
}
fn recovery_preview(c: &Connection, bot: i64, chat: i64, g: &Record) -> Result<Recovery> {
    current(c, bot, chat, g)?;
    let (revision, old_raw, old) = stored_plan(c, g)?;
    plan_scope_ok(&old, g)?;
    original_revision_ok(c, bot, chat, g, &old)?;
    let mut candidate = old.clone();
    candidate.scope = scope(g);
    let sources = structured_store::list(c, bot).map_err(|_| "Source inventory unavailable.")?;
    for o in &mut candidate.observations {
        o.scope = candidate.scope.clone();
        if let Some(src) = &mut o.source {
            let row = sources
                .iter()
                .find(|r| r.id == src.document_id && r.bot == bot && r.revision >= src.revision)
                .ok_or("Original owned source unavailable.")?;
            // Only an exact unchanged observation block may be rebound.
            // A changed value, moved block, missing or foreign document is denied.
            src.revision = row.revision;
        }
        verify_source(c, bot, o)?;
    }
    candidate.export_json()?;
    if candidate == old {
        return Err("Plan is already current.".into());
    }
    Ok(Recovery {
        bot,
        chat,
        goal: g.clone(),
        revision,
        old_raw,
        old,
        candidate,
    })
}
fn recover(tx: &Transaction<'_>, r: &Recovery) -> rusqlite::Result<()> {
    if recovery_preview(tx, r.bot, r.chat, &r.goal).map_err(|_| invalid())? != *r {
        return Err(invalid());
    }
    let next = r.revision.checked_add(1).ok_or_else(invalid)?;
    let raw = r.candidate.export_json().map_err(|_| invalid())?;
    if tx.execute("UPDATE local_fitness_goal_plans SET revision=?,body=? WHERE goal_id=? AND revision=? AND body=?",rusqlite::params![next,raw,r.goal.id,r.revision,r.old_raw])?!=1 {return Err(invalid());}
    Ok(())
}

/// Reviewed changed/missing-source detachment. Only observations whose exact
/// owned source no longer verifies lose their binding, after an explicit
/// review listing each detached observation with its old source provenance
/// (document, block, revision, digest). Supplied session/observation values
/// are retained verbatim; no value is inferred, no completion or grant
/// changes, and no Space link is created. Verified sources stay bound.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Detach {
    bot: i64,
    chat: i64,
    goal: Record,
    revision: i64,
    old_raw: String,
    old: Plan,
    candidate: Plan,
    detached: Vec<(String, fitness::Source)>,
}
fn detach_candidate(
    old: &Plan,
    current_scope: Scope,
    mut verify: impl FnMut(&mut Observation) -> bool,
) -> Result<(Plan, Vec<(String, fitness::Source)>)> {
    let mut candidate = old.clone();
    candidate.scope = current_scope;
    let mut detached = Vec::new();
    for o in &mut candidate.observations {
        o.scope = candidate.scope.clone();
        if o.source.is_some() && !verify(o) {
            detached.push((o.id.clone(), o.source.take().unwrap()));
        }
    }
    if detached.is_empty() {
        return Err("No changed or missing source to detach; use exact binding recovery.".into());
    }
    candidate.export_json()?;
    Ok((candidate, detached))
}
fn detach_preview(c: &Connection, bot: i64, chat: i64, g: &Record) -> Result<Detach> {
    current(c, bot, chat, g)?;
    let (revision, old_raw, old) = stored_plan(c, g)?;
    plan_scope_ok(&old, g)?;
    original_revision_ok(c, bot, chat, g, &old)?;
    let sources = structured_store::list(c, bot).map_err(|_| "Source inventory unavailable.")?;
    let (candidate, detached) = detach_candidate(&old, scope(g), |o| {
        let Some(src) = &o.source else {
            return true;
        };
        let (document_id, original_revision) = (src.document_id, src.revision);
        let Some(row_revision) = sources
            .iter()
            .find(|r| r.id == document_id && r.bot == bot && r.revision >= original_revision)
            .map(|r| r.revision)
        else {
            return false;
        };
        o.source.as_mut().unwrap().revision = row_revision;
        let ok = verify_source(c, bot, o).is_ok();
        if !ok {
            // Provenance shown in review is the exact original binding.
            o.source.as_mut().unwrap().revision = original_revision;
        }
        ok
    })?;
    Ok(Detach {
        bot,
        chat,
        goal: g.clone(),
        revision,
        old_raw,
        old,
        candidate,
        detached,
    })
}
fn detach(tx: &Transaction<'_>, r: &Detach) -> rusqlite::Result<()> {
    if detach_preview(tx, r.bot, r.chat, &r.goal).map_err(|_| invalid())? != *r {
        return Err(invalid());
    }
    let next = r.revision.checked_add(1).ok_or_else(invalid)?;
    let raw = r.candidate.export_json().map_err(|_| invalid())?;
    if tx.execute("UPDATE local_fitness_goal_plans SET revision=?,body=? WHERE goal_id=? AND revision=? AND body=?",rusqlite::params![next,raw,r.goal.id,r.revision,r.old_raw])?!=1 {return Err(invalid());}
    Ok(())
}
/// Reviewed plan-only deletion: exact stored revision/body fence, goal record
/// untouched. Works for current and blocked (stale/changed-source) plans of
/// the same private goal; foreign, future or Space-bound plans are rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PlanDelete {
    bot: i64,
    chat: i64,
    goal: Record,
    revision: i64,
    old_raw: String,
    old: Plan,
}
fn delete_preview(c: &Connection, bot: i64, chat: i64, g: &Record) -> Result<PlanDelete> {
    current(c, bot, chat, g)?;
    let (revision, old_raw, old) = stored_plan(c, g)?;
    plan_scope_ok(&old, g)?;
    Ok(PlanDelete {
        bot,
        chat,
        goal: g.clone(),
        revision,
        old_raw,
        old,
    })
}
fn delete_plan(tx: &Transaction<'_>, r: &PlanDelete) -> rusqlite::Result<()> {
    if delete_preview(tx, r.bot, r.chat, &r.goal).map_err(|_| invalid())? != *r {
        return Err(invalid());
    }
    if tx.execute(
        "DELETE FROM local_fitness_goal_plans WHERE goal_id=? AND revision=? AND body=?",
        rusqlite::params![r.goal.id, r.revision, r.old_raw],
    )? != 1
    {
        return Err(invalid());
    }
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
    recovery: Option<Box<(Recovery, String, Instant)>>,
    detach: Option<Box<(Detach, String, Instant)>>,
    delete: Option<Box<(PlanDelete, String, Instant)>>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.selected = None;
        self.old = None;
        self.scope = None;
        self.review = None;
        self.recovery = None;
        self.detach = None;
        self.delete = None;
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
    pub fn review_fitness_recovery(&mut self, g: &Record) {
        self.fitness_goal.clear();
        let Some((bot, chat)) = self.fitness_scope() else {
            return;
        };
        if !self.personal.contains(g) {
            return;
        }
        let Some(db) = &self.store else {
            return;
        };
        match recovery_preview(db.connection(), bot, chat, g).and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?,
                Instant::now() + Duration::from_secs(300),
            ))
        }) {
            Ok(v) => {
                self.fitness_goal.recovery = Some(Box::new(v));
                self.fitness_goal.notice = None;
            }
            Err(e) => self.fitness_goal.notice = Some(e),
        }
    }
    pub fn confirm_fitness_recovery(&mut self, token: &str) {
        if self
            .fitness_goal
            .recovery
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, until) = *self.fitness_goal.recovery.take().unwrap();
        if Instant::now() >= until
            || self.fitness_scope() != Some((r.bot, r.chat))
            || !self.personal.contains(&r.goal)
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
            .intelligence_write(|tx| recover(tx, &r));
        self.fitness_goal.notice=Some(if result.is_ok(){"Reviewed goal/source bindings updated. Observations, goal completion and grants unchanged."}else{"Recovery rejected; exact source or goal changed. Review again."}.into());
        self.refresh_fitness_goal();
    }

    pub fn review_fitness_detach(&mut self, g: &Record) {
        self.fitness_goal.clear();
        let Some((bot, chat)) = self.fitness_scope() else {
            return;
        };
        if !self.personal.contains(g) {
            return;
        }
        let Some(db) = &self.store else {
            return;
        };
        match detach_preview(db.connection(), bot, chat, g).and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?,
                Instant::now() + Duration::from_secs(300),
            ))
        }) {
            Ok(v) => {
                self.fitness_goal.detach = Some(Box::new(v));
                self.fitness_goal.notice = None;
            }
            Err(e) => self.fitness_goal.notice = Some(e),
        }
    }
    pub fn confirm_fitness_detach(&mut self, token: &str) {
        if self
            .fitness_goal
            .detach
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, until) = *self.fitness_goal.detach.take().unwrap();
        if Instant::now() >= until
            || self.fitness_scope() != Some((r.bot, r.chat))
            || !self.personal.contains(&r.goal)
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
            .intelligence_write(|tx| detach(tx, &r));
        self.fitness_goal.notice=Some(if result.is_ok(){"Changed/missing source bindings detached as reviewed. Supplied values, goal completion and grants unchanged."}else{"Detachment rejected; exact plan, source or goal changed. Review again."}.into());
        self.refresh_fitness_goal();
    }
    pub fn review_fitness_delete(&mut self, g: &Record) {
        self.fitness_goal.clear();
        let Some((bot, chat)) = self.fitness_scope() else {
            return;
        };
        if !self.personal.contains(g) {
            return;
        }
        let Some(db) = &self.store else {
            return;
        };
        match delete_preview(db.connection(), bot, chat, g).and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?,
                Instant::now() + Duration::from_secs(300),
            ))
        }) {
            Ok(v) => {
                self.fitness_goal.delete = Some(Box::new(v));
                self.fitness_goal.notice = None;
            }
            Err(e) => self.fitness_goal.notice = Some(e),
        }
    }
    pub fn confirm_fitness_delete(&mut self, token: &str) {
        if self
            .fitness_goal
            .delete
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, until) = *self.fitness_goal.delete.take().unwrap();
        if Instant::now() >= until
            || self.fitness_scope() != Some((r.bot, r.chat))
            || !self.personal.contains(&r.goal)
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
            .intelligence_write(|tx| delete_plan(tx, &r));
        self.fitness_goal.notice = Some(
            if result.is_ok() {
                "Fitness plan deleted as reviewed. Goal record, completion and grants unchanged."
            } else {
                "Deletion rejected; exact plan or goal changed. Review again."
            }
            .into(),
        );
        self.refresh_fitness_goal();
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

fn detach_review_el(
    s: &State,
    k: &rune_kit::Kit,
    g: &Record,
    bot: i64,
    chat: i64,
) -> Option<rune::El> {
    use rune_kit::{Button, ButtonVariant};
    let (r, t, _) = s.fitness_goal.detach.as_deref()?;
    if r.goal != *g || (r.bot, r.chat) != (bot, chat) {
        return None;
    }
    let token = t.clone();
    let listing = r
        .detached
        .iter()
        .map(|(id, src)| {
            format!(
                "{id}: document {} block {} revision {} digest {}",
                src.document_id, src.block_id, src.revision, src.digest
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    Some(
        rune::col()
            .gap(6.)
            .child(rune::text(format!("Detach changed/missing source bindings only: {listing}. Supplied sessions and actual values stay verbatim; verified sources stay bound. No completion, grant or Space change.")).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
            .child(Button::new("Confirm reviewed source detachment").variant(ButtonVariant::Submit).on_press(move |s: &mut State| s.confirm_fitness_detach(&token)).build(k).key("fitness-detach-confirm"))
            .child(Button::new("Discard detachment").on_press(|s: &mut State| s.fitness_goal.clear()).build(k)),
    )
}
fn delete_review_el(
    s: &State,
    k: &rune_kit::Kit,
    g: &Record,
    bot: i64,
    chat: i64,
) -> Option<rune::El> {
    use rune_kit::{Button, ButtonVariant};
    let (r, t, _) = s.fitness_goal.delete.as_deref()?;
    if r.goal != *g || (r.bot, r.chat) != (bot, chat) {
        return None;
    }
    let token = t.clone();
    Some(
        rune::col()
            .gap(6.)
            .child(rune::text(format!("Delete fitness plan r{} ({} sessions, {} observations) only. Goal record, completion and grants unchanged.", r.revision, r.old.sessions.len(), r.old.observations.len())).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
            .child(Button::new("Confirm reviewed plan deletion").variant(ButtonVariant::Submit).on_press(move |s: &mut State| s.confirm_fitness_delete(&token)).build(k).key("fitness-delete-confirm"))
            .child(Button::new("Discard deletion").on_press(|s: &mut State| s.fitness_goal.clear()).build(k)),
    )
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
        let snap = g.clone();
        c=c.child(rune::text(format!("Fitness plan unavailable: {e}. Recovery is allowed only for the same goal and identical verified observation bytes.")).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
            .child(Button::new("Review exact fitness binding recovery").variant(ButtonVariant::Outline).on_press(move|s:&mut State|s.review_fitness_recovery(&snap)).build(k).key(format!("fitness-recover-{}",g.id)));
        if let Some((r, t, _)) = s.fitness_goal.recovery.as_deref() {
            if r.goal == *g && (r.bot, r.chat) == (bot, chat) {
                let token = t.clone();
                let source_revisions = r
                    .old
                    .observations
                    .iter()
                    .zip(&r.candidate.observations)
                    .filter_map(|(a, b)| {
                        Some((
                            a.id.clone(),
                            a.source.as_ref()?.revision,
                            b.source.as_ref()?.revision,
                        ))
                    })
                    .collect::<Vec<_>>();
                c=c.child(rune::text(format!("Exact plan r{} → next revision. Goal r{} → r{}; unchanged source block revisions {:?}. Sessions and actual observations unchanged. No completion or grant change.",r.revision,r.old.scope.goal_revision,r.candidate.scope.goal_revision,source_revisions)).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
                    .child(Button::new("Confirm exact binding recovery").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_fitness_recovery(&token)).build(k).key("fitness-recover-confirm"))
                    .child(Button::new("Discard recovery").on_press(|s:&mut State|s.fitness_goal.clear()).build(k));
            }
        }
        let snap = g.clone();
        c = c.child(
            Button::new("Review changed-source detachment")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.review_fitness_detach(&snap))
                .build(k)
                .key(format!("fitness-detach-{}", g.id)),
        );
        let snap = g.clone();
        c = c.child(
            Button::new("Review fitness plan deletion")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.review_fitness_delete(&snap))
                .build(k)
                .key(format!("fitness-delete-{}", g.id)),
        );
        if let Some(el) = detach_review_el(s, k, g, bot, chat) {
            c = c.child(el);
        }
        if let Some(el) = delete_review_el(s, k, g, bot, chat) {
            c = c.child(el);
        }
        return c;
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
    if s.fitness_goal
        .rows
        .iter()
        .any(|r| r.goal == *g && r.bot == bot && r.chat == chat)
    {
        let snap = g.clone();
        c = c.child(
            Button::new("Review fitness plan deletion")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.review_fitness_delete(&snap))
                .build(k)
                .key(format!("fitness-delete-{}", g.id)),
        );
    }
    if let Some(el) = delete_review_el(s, k, g, bot, chat) {
        c = c.child(el);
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

#[cfg(test)]
mod tests {
    use super::*;
    fn source(document_id: i64) -> fitness::Source {
        fitness::Source {
            document_id,
            revision: 3,
            block_id: 9,
            digest: "a".repeat(64),
        }
    }
    fn plan() -> Plan {
        let scope = Scope {
            goal_id: 7,
            goal_revision: 1,
            space_id: None,
        };
        Plan {
            scope: scope.clone(),
            metric: "run".into(),
            target: fitness::Amount {
                value: 120,
                unit: fitness::Unit::Seconds,
            },
            start: "2026-12-01".into(),
            end: "2026-12-31".into(),
            sessions: vec![
                fitness::Session {
                    id: "s1".into(),
                    date: "2026-12-02".into(),
                    activity: "run".into(),
                    planned: None,
                },
                fitness::Session {
                    id: "s2".into(),
                    date: "2026-12-03".into(),
                    activity: "run".into(),
                    planned: None,
                },
            ],
            observations: vec![
                Observation {
                    scope: scope.clone(),
                    id: "o1".into(),
                    session_id: "s1".into(),
                    date: "2026-12-02".into(),
                    actual: Some(fitness::Amount {
                        value: 0,
                        unit: fitness::Unit::Seconds,
                    }),
                    source: Some(source(11)),
                },
                Observation {
                    scope,
                    id: "o2".into(),
                    session_id: "s2".into(),
                    date: "2026-12-03".into(),
                    actual: None,
                    source: Some(source(12)),
                },
            ],
        }
    }
    fn current_scope() -> Scope {
        Scope {
            goal_id: 7,
            goal_revision: 2,
            space_id: None,
        }
    }
    #[test]
    fn detach_only_unverified_preserving_values_and_provenance() {
        let old = plan();
        let (candidate, detached) =
            detach_candidate(&old, current_scope(), |o| o.id == "o2").unwrap();
        assert_eq!(detached, vec![("o1".to_string(), source(11))]);
        assert_eq!(candidate.scope, current_scope());
        assert_eq!(candidate.sessions, old.sessions);
        assert_eq!(candidate.observations[0].actual, old.observations[0].actual);
        assert_eq!(candidate.observations[0].source, None);
        assert_eq!(candidate.observations[1].source, Some(source(12)));
        assert!(
            candidate
                .observations
                .iter()
                .all(|o| o.scope == current_scope())
        );
    }
    #[test]
    fn detach_rejects_when_every_source_verifies() {
        assert!(detach_candidate(&plan(), current_scope(), |_| true).is_err());
    }
    #[test]
    fn scope_guard_rejects_foreign_space_future_and_foreign_observation() {
        let goal = |revision: i64| Record {
            id: 7,
            kind: Kind::Goal,
            category: String::new(),
            body: String::new(),
            done: false,
            archived: false,
            revision,
            shared: Vec::new(),
        };
        assert!(plan_scope_ok(&plan(), &goal(2)).is_ok());
        let mut foreign = plan();
        foreign.scope.goal_id = 8;
        assert!(plan_scope_ok(&foreign, &goal(2)).is_err());
        let mut spaced = plan();
        spaced.scope.space_id = Some(3);
        assert!(plan_scope_ok(&spaced, &goal(2)).is_err());
        assert!(plan_scope_ok(&plan(), &goal(0)).is_err());
        let mut foreign_obs = plan();
        foreign_obs.observations[0].scope.goal_id = 8;
        assert!(plan_scope_ok(&foreign_obs, &goal(2)).is_err());
    }
}
