//! Inert, owner/chat-scoped household plans with user-supplied aliases and status.
//! No account identity, sharing, device access, notifications or inferred completion.
use crate::{app::State, domain_revision_store as store, workspace::Section};
use rune::TextEdit;
use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;
const KIND: &str = "household";
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Open,
    InProgress,
    Done,
    Cancelled,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    id: String,
    description: String,
    assignee: Option<String>,
    due: Option<String>,
    status: Status,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    title: String,
    as_of: String,
    members: Vec<String>,
    tasks: Vec<Task>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    open: usize,
    in_progress: usize,
    done: usize,
    cancelled: usize,
    unknown: usize,
    unassigned: usize,
    past_due_open: usize,
    unknown_due: usize,
}
fn label(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.len() <= max
        && !s.chars().any(char::is_control)
        && crate::intelligence::safe_text(s)
}
fn date(s: &str) -> bool {
    s.parse::<jiff::civil::Date>()
        .is_ok_and(|d| (1970..=2100).contains(&d.year()) && d.to_string() == s)
}
fn summarize(p: &Plan) -> Result<Summary> {
    if !label(&p.title, 120)
        || !date(&p.as_of)
        || p.members.len() > 24
        || p.tasks.is_empty()
        || p.tasks.len() > 100
    {
        return Err("Invalid title, as-of date or plan bounds.".into());
    }
    let mut members = BTreeSet::new();
    for m in &p.members {
        if !label(m, 80) || !members.insert(m.as_str()) {
            return Err("Invalid or duplicate alias.".into());
        }
    }
    let mut ids = BTreeSet::new();
    let mut s = Summary {
        open: 0,
        in_progress: 0,
        done: 0,
        cancelled: 0,
        unknown: 0,
        unassigned: 0,
        past_due_open: 0,
        unknown_due: 0,
    };
    for t in &p.tasks {
        if !label(&t.id, 48)
            || !ids.insert(&t.id)
            || !label(&t.description, 500)
            || t.assignee
                .as_ref()
                .is_some_and(|a| !members.contains(a.as_str()))
            || t.due.as_ref().is_some_and(|d| !date(d))
        {
            return Err("Invalid, duplicate or unknown responsibility data.".into());
        }
        match t.status {
            Status::Open => s.open += 1,
            Status::InProgress => s.in_progress += 1,
            Status::Done => s.done += 1,
            Status::Cancelled => s.cancelled += 1,
            Status::Unknown => s.unknown += 1,
        }
        if t.assignee.is_none() {
            s.unassigned += 1;
        }
        if let Some(d) = &t.due {
            if d < &p.as_of && matches!(t.status, Status::Open | Status::InProgress) {
                s.past_due_open += 1;
            }
        } else {
            s.unknown_due += 1;
        }
    }
    Ok(s)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    bot: i64,
    chat: i64,
    key: String,
    revision: i64,
    plan: Plan,
    summary: Summary,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub record: store::Record,
    pub title: String,
    pub export: String,
}
fn key_valid(k: &str) -> bool {
    k.parse::<i64>().is_ok_and(|n| n > 0 && n.to_string() == k)
}
fn decode(r: &store::Record) -> Result<Body> {
    let b: Body = serde_json::from_str(&r.body).map_err(|_| "Malformed household plan.")?;
    if r.kind != KIND
        || !key_valid(&r.key)
        || b.bot != r.bot
        || b.chat != r.chat
        || b.key != r.key
        || b.revision != r.revision
        || summarize(&b.plan)? != b.summary
        || serde_json::to_string(&b).map_err(|e| e.to_string())? != r.body
    {
        return Err("Household plan identity or summary changed.".into());
    }
    Ok(b)
}
pub fn list(c: &Connection, bot: i64, chat: i64) -> Result<Vec<Saved>> {
    let rows =
        store::history(c, KIND, bot, chat).map_err(|_| "Household inventory unavailable.")?;
    let mut out = vec![];
    for r in rows {
        let b = decode(&r)?;
        if out.last().is_some_and(|x: &Saved| x.record.key == r.key) {
            out.pop();
        }
        out.push(Saved {
            title: b.plan.title,
            export: r.body.clone(),
            record: r,
        });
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
    key: String,
    old: Option<Saved>,
    raw: String,
    body: String,
}
fn prepare(
    c: &Connection,
    bot: i64,
    chat: i64,
    key: &str,
    old: Option<&Saved>,
    raw: &str,
) -> Result<Review> {
    if !key_valid(key) || raw.len() > 128 * 1024 {
        return Err("Invalid positive plan ID or input bounds.".into());
    }
    let rows = list(c, bot, chat)?;
    if rows.iter().find(|r| r.record.key == key) != old {
        return Err("Plan changed; reopen exact revision.".into());
    }
    let plan: Plan = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let summary = summarize(&plan)?;
    let revision = old.map_or(1, |r| r.record.revision + 1);
    let body = serde_json::to_string(&Body {
        bot,
        chat,
        key: key.into(),
        revision,
        plan,
        summary,
    })
    .map_err(|e| e.to_string())?;
    Ok(Review {
        bot,
        chat,
        key: key.into(),
        old: old.cloned(),
        raw: raw.into(),
        body,
    })
}
fn save(tx: &Transaction<'_>, r: &Review) -> rusqlite::Result<()> {
    if prepare(tx, r.bot, r.chat, &r.key, r.old.as_ref(), &r.raw).map_err(|_| invalid())? != *r {
        return Err(invalid());
    }
    store::append(
        tx,
        KIND,
        r.bot,
        r.chat,
        &r.key,
        r.old.as_ref().map(|v| &v.record),
        &r.body,
    )?;
    Ok(())
}
#[derive(Default)]
pub struct Panel {
    pub rows: Vec<Saved>,
    pub key: TextEdit,
    pub input: TextEdit,
    pub notice: Option<String>,
    scope: Option<(i64, i64)>,
    old: Option<Saved>,
    review: Option<(Review, String, Instant)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.old = None;
        self.review = None;
        self.key.replace_text("");
        self.input.replace_text("");
    }
}
impl State {
    fn household_scope(&self) -> Option<(i64, i64)> {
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
    pub fn refresh_household(&mut self) {
        self.household.clear();
        self.household.rows.clear();
        if let Some(db) = &self.store {
            match list(db.connection(), self.active_bot_id(), self.current().id) {
                Ok(rows) => self.household.rows = rows,
                Err(e) => self.household.notice = Some(e),
            }
        }
    }
    pub fn begin_household(&mut self) {
        let Some(scope) = self.household_scope() else {
            return;
        };
        self.household.clear();
        self.household.scope = Some(scope);
        self.household.key.replace_text("1");
        self.household.input.replace_text(r#"{"title":"Household plan","as_of":"","members":[],"tasks":[{"id":"task-1","description":"","assignee":null,"due":null,"status":"unknown"}]}"#);
    }
    pub fn open_household(&mut self, row: &Saved) {
        let Some(scope) = self.household_scope() else {
            return;
        };
        if (row.record.bot, row.record.chat) != scope
            || !self.household.rows.contains(row)
            || !self
                .store
                .as_ref()
                .is_some_and(|db| exact_saved(db.connection(), row))
        {
            return;
        }
        let Ok(b) = decode(&row.record) else {
            return;
        };
        let Ok(raw) = serde_json::to_string_pretty(&b.plan) else {
            return;
        };
        self.household.clear();
        self.household.scope = Some(scope);
        self.household.key.replace_text(&row.record.key);
        self.household.input.replace_text(&raw);
        self.household.old = Some(row.clone());
    }
    pub fn review_household(&mut self) {
        self.household.review = None;
        let Some((bot, chat)) = self.household_scope() else {
            return;
        };
        if self.household.scope != Some((bot, chat)) {
            return;
        }
        let Some(db) = &self.store else {
            return;
        };
        match prepare(
            db.connection(),
            bot,
            chat,
            &self.household.key.text,
            self.household.old.as_ref(),
            &self.household.input.text,
        )
        .and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?,
                Instant::now() + Duration::from_secs(300),
            ))
        }) {
            Ok(r) => {
                self.household.review = Some(r);
                self.household.notice = None;
            }
            Err(e) => self.household.notice = Some(e),
        }
    }
    pub fn confirm_household(&mut self, token: &str) {
        if self.household.review.as_ref().is_none_or(|r| r.1 != token) {
            return;
        }
        let (r, _, until) = self.household.review.take().unwrap();
        if Instant::now() >= until
            || self.household_scope() != Some((r.bot, r.chat))
            || self.household.scope != Some((r.bot, r.chat))
            || self.household.key.text != r.key
            || self.household.input.text != r.raw
            || self.household.old != r.old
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
        self.household.notice = Some(
            if result.is_ok() {
                "Reviewed household plan revision saved. No sharing or scheduling."
            } else {
                "Plan or scope changed; review again."
            }
            .into(),
        );
        self.refresh_household();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c=rune::col().w_full().gap(8.).key("household-plan-panel").child(rune::text("Household responsibilities").font(k.ty.ui_medium).color(k.c.text_base)).child(rune::text("User-supplied aliases, explicit responsibility IDs, due dates and statuses. Unknown remains unknown. Aliases do not grant access; no external sharing, notifications or inferred completion.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
    if let Some(n) = &s.household.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    let Some(scope) = s.household_scope() else {
        return c;
    };
    c = c.child(
        Button::new("New household plan")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_household)
            .build(k)
            .key("household-new"),
    );
    for row in s
        .household
        .rows
        .iter()
        .filter(|r| (r.record.bot, r.record.chat) == scope)
    {
        let snap = row.clone();
        let export = row.clone();
        c = c
            .child(
                rune::text(format!(
                    "{} · revision {}\n{}",
                    row.title, row.record.revision, row.export
                ))
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
            )
            .child(
                Button::new("Open saved household plan")
                    .on_press(move |s: &mut State| s.open_household(&snap))
                    .build(k)
                    .key(format!("household-open-{}", row.record.key)),
            )
            .child(
                Button::new("Export reviewed household JSON")
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.pick_generated_export(
                            crate::reviewed_file_export::GeneratedSource::Household(export.clone()),
                            "json",
                            tx,
                        )
                    })
                    .build(k)
                    .key(format!("household-export-{}", row.record.key)),
            );
    }
    if s.household.scope == Some(scope) {
        c = c
            .child(
                TextInput::new(&s.household.key)
                    .label("Positive plan ID")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.household.key)
                    .build(k)
                    .key("household-id"),
            )
            .child(
                TextInput::new(&s.household.input)
                    .label("Household plan JSON")
                    .width(None)
                    .height(180.)
                    .on_edit(|s: &mut State| &mut s.household.input)
                    .build(k)
                    .key("household-input"),
            )
            .child(
                Button::new("Review exact household plan")
                    .on_press(State::review_household)
                    .build(k)
                    .key("household-review"),
            )
            .child(
                Button::new("Discard draft")
                    .on_press(|s: &mut State| s.household.clear())
                    .build(k),
            );
        if let Some((r, t, _)) = &s.household.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(&r.body)
                        .font(k.ty.small)
                        .wrap_anywhere()
                        .color(k.c.text_base),
                )
                .child(
                    Button::new("Save exact reviewed household revision")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_household(&token))
                        .build(k)
                        .key("household-confirm"),
                );
        }
    }
    c
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{reviewed_file_export::GeneratedSource, storage::Store};
    use rune::{Env, Runtime, accesskit::Action};
    #[test]
    fn sr206_native_household_edit_reopen_export_and_scope_fences() {
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(||{
            let activate=|r:&mut Runtime<State>,key:&str|{assert!(r.accessibility_action(key,Action::Click,None),"native {key}");r.frame(0.);};
            let dir=std::env::temp_dir().canonicalize().unwrap().join(format!("tara-sr206-{}",crate::native_session_auth::nonce().unwrap()));#[cfg(unix)] { use std::os::unix::fs::DirBuilderExt; std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap(); } #[cfg(not(unix))] std::fs::create_dir(&dir).unwrap();
            let db=dir.join("fixture.sqlite");let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();let(bot,chat)=(state.active_bot_id(),state.current().id);state.open_section(Section::Spaces);state.space_filter=0;
            let mut draft=serde_json::json!({"title":"Synthetic household","as_of":"2026-12-13","members":["A","B"],"tasks":[{"id":"1","description":"Prepare supplies","assignee":"A","due":"2026-12-12","status":"open"},{"id":"2","description":"Check pantry","assignee":null,"due":null,"status":"unknown"}]});
            let mut r=Runtime::new(state,crate::view::view,(1440.,9000.),Env::new(false,1.));r.frame(0.);
            activate(&mut r,"household-new");r.state.household.input.replace_text(&draft.to_string());r.invalidate();r.frame(0.);activate(&mut r,"household-review");activate(&mut r,"household-confirm");
            let first=r.state.household.rows[0].clone();let b=decode(&first.record).unwrap();assert_eq!(b.summary.past_due_open,1);assert_eq!(b.summary.unknown,1);assert_eq!(b.summary.unassigned,1);
            activate(&mut r,"household-open-1");let mut bad=draft.clone();bad["tasks"][0]["assignee"]=serde_json::json!("not registered");r.state.household.input.replace_text(&bad.to_string());r.invalidate();r.frame(0.);activate(&mut r,"household-review");assert!(r.find("household-confirm").is_none());
            draft["tasks"][0]["status"]=serde_json::json!("done");draft["tasks"][1]["assignee"]=serde_json::json!("B");r.state.household.input.replace_text(&draft.to_string());r.invalidate();r.frame(0.);activate(&mut r,"household-review");activate(&mut r,"household-confirm");
            let second=r.state.household.rows[0].clone();assert_eq!(second.record.revision,2);let b=decode(&second.record).unwrap();assert_eq!(b.summary.done,1);assert_eq!(b.summary.past_due_open,0);assert_eq!(b.summary.unknown,1);assert_eq!(b.summary.unassigned,0);
            assert!(r.state.begin_generated_export(GeneratedSource::Household(first),"json").is_none());
            let mut foreign=second.clone();foreign.record.chat+=100;assert!(r.state.begin_generated_export(GeneratedSource::Household(foreign),"json").is_none());
            drop(r);let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();state.open_section(Section::Spaces);state.space_filter=0;assert_eq!(state.household.rows[0],second);
            assert_eq!(store::history(state.store.as_ref().unwrap().connection(),KIND,bot,chat).unwrap().len(),2);
            let mut r=Runtime::new(state,crate::view::view,(1440.,9000.),Env::new(false,1.));r.frame(0.);
            let token=r.state.begin_generated_export(GeneratedSource::Household(second.clone()),"json").unwrap();let path=dir.join("sr206-household.json");r.state.review_generated_destination(&token,&path);assert!(r.state.table_notice.is_none(),"export destination review: {:?}",r.state.table_notice);r.invalidate();r.frame(0.);activate(&mut r,"spaces-export-confirm");assert_eq!(std::fs::read_to_string(&path).unwrap(),second.export);
            assert!(r.state.runs.is_empty());if let Some(e)=std::env::var_os("TARA_EXPORT_FIXTURE_DIR"){std::fs::copy(&path,std::path::PathBuf::from(e).join("sr206-household.json")).unwrap();}
            drop(r);std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
}
