//! Native local event planning; no provider write or availability authority.
use crate::{app::State, calendar_plan::event_review as m};
use rune::TextEdit;
#[derive(Default)]
pub struct Panel {
    pub rows: Vec<m::Record>,
    pub input: TextEdit,
    pub notice: Option<String>,
    scope: Option<(i64, i64)>,
    old: Option<m::Record>,
    review: Option<(m::Review, String, String)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.old = None;
        self.review = None;
        self.input.replace_text("");
    }
}
fn now() -> i64 {
    crate::runs::unix_now() as i64
}
pub fn purge_orphans(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    let where_orphan = "NOT EXISTS(SELECT 1 FROM chats JOIN bots ON chats.bot_id=bots.id WHERE chats.id=local_calendar_event_plans.chat AND bots.id=local_calendar_event_plans.owner)";
    tx.execute(&format!("DELETE FROM local_calendar_event_receipts WHERE plan_id IN (SELECT id FROM local_calendar_event_plans WHERE {where_orphan})"),[])?;
    tx.execute(
        &format!("DELETE FROM local_calendar_event_plans WHERE {where_orphan}"),
        [],
    )?;
    Ok(())
}
impl State {
    fn event_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed()
            && self.activity_tab == 1
            && self.show_activity
            && !self.current().archived)
            .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn refresh_calendar_events(&mut self) {
        let (bot, chat) = (self.active_bot_id(), self.current().id);
        if self.calendar_events.scope.is_some_and(|s| s != (bot, chat)) {
            self.calendar_events.clear();
        }
        self.calendar_events.rows.clear();
        if let Some(db) = &self.store {
            match m::list(db.connection(), bot) {
                Ok(v) => {
                    self.calendar_events.rows = v.into_iter().filter(|r| r.chat == chat).collect()
                }
                Err(_) => {
                    self.calendar_events.notice = Some("Local event inventory unavailable.".into())
                }
            }
        }
    }
    pub fn begin_calendar_event(&mut self) {
        let Some(s) = self.event_scope() else {
            return;
        };
        self.calendar_events.clear();
        self.calendar_events.scope = Some(s);
        self.calendar_events.input.replace_text(r#"{"title":"Local event","location":"Not specified","notes":"Supplied plan","calendar":"LocalOnly","zone":{"FixedOffsetMinutes":0},"start":"","end":"","recurrence":"Once"}"#);
    }
    pub fn open_calendar_event(&mut self, r: &m::Record) {
        let Some(s) = self.event_scope() else {
            return;
        };
        if (r.owner, r.chat) != s
            || r.status != m::Status::Planned
            || !self.calendar_events.rows.contains(r)
            || !self
                .store
                .as_ref()
                .is_some_and(|db| m::list(db.connection(), s.0).is_ok_and(|v| v.contains(r)))
        {
            return;
        }
        let Ok(raw) = serde_json::to_string_pretty(&r.draft) else {
            return;
        };
        self.calendar_events.clear();
        self.calendar_events.scope = Some(s);
        self.calendar_events.old = Some(r.clone());
        self.calendar_events.input.replace_text(&raw);
    }
    pub fn review_calendar_event(&mut self, cancel: bool) {
        self.calendar_events.review = None;
        let Some((bot, chat)) = self.event_scope() else {
            return;
        };
        if self.calendar_events.scope != Some((bot, chat)) {
            return;
        }
        let raw = self.calendar_events.input.text.clone();
        let result = (|| {
            if raw.len() > 20000 {
                return Err("Event input too large.".to_owned());
            }
            let d: m::Draft = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let db = self
                .store
                .as_ref()
                .ok_or("Workspace unavailable.")?
                .connection();
            let review = if cancel {
                let old = self
                    .calendar_events
                    .old
                    .as_ref()
                    .ok_or("Select exact local event.")?;
                if old.draft != d {
                    return Err("Discard edits before cancellation.".into());
                }
                m::review_cancel(db, bot, chat, old, now())
            } else {
                m::review_save(db, bot, chat, self.calendar_events.old.as_ref(), &d, now())
            }
            .map_err(|_| "Invalid event, time, scope or revision.")?;
            let token =
                crate::native_session_auth::nonce().map_err(|_| "Review nonce unavailable.")?;
            Ok((review, token, raw))
        })();
        match result {
            Ok(v) => {
                self.calendar_events.review = Some(v);
                self.calendar_events.notice = None;
            }
            Err(e) => self.calendar_events.notice = Some(e),
        }
    }
    pub fn confirm_calendar_event(&mut self, token: &str) {
        if self
            .calendar_events
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, raw) = self.calendar_events.review.take().unwrap();
        let Some((bot, chat)) = self.event_scope() else {
            return;
        };
        if self.calendar_events.scope != Some((bot, chat))
            || self.calendar_events.input.text != raw
            || self.calendar_events.old.as_ref() != r.expected()
        {
            return;
        }
        let Ok(d) = serde_json::from_str::<m::Draft>(&self.calendar_events.input.text) else {
            return;
        };
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| m::apply(tx, bot, chat, &r, &d, now()));
        self.calendar_events.notice = Some(
            if result.is_ok() {
                "Exact local event plan saved; no external calendar change."
            } else {
                "Event, scope or local conflict inventory changed; review again."
            }
            .into(),
        );
        self.calendar_events.clear();
        self.refresh_calendar_events();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .gap(6.)
        .w_full()
        .key("local-calendar-events")
        .child(
            rune::text("Appointments and events — local planning")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            rune::text(m::LOCAL_ONLY_LABEL)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        )
        .child(
            rune::text(m::UNKNOWN_LABEL)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    let Some(scope) = s.event_scope() else {
        return c;
    };
    if let Some(n) = &s.calendar_events.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    c = c.child(
        Button::new("New local appointment/event")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_calendar_event)
            .build(k)
            .key("event-new"),
    );
    for r in &s.calendar_events.rows {
        if (r.owner, r.chat) != scope {
            continue;
        }
        let snap = r.clone();
        c = c.child(
            rune::text(format!(
                "#{} r{} {:?}\n{:?}\nResolved intervals: {:?}",
                r.id, r.revision, r.status, r.draft, r.intervals
            ))
            .font(k.ty.small)
            .wrap_anywhere()
            .color(k.c.text_base),
        );
        if r.status == m::Status::Planned {
            c = c.child(
                Button::new("Open saved local event")
                    .on_press(move |s: &mut State| s.open_calendar_event(&snap))
                    .build(k)
                    .key(format!("event-open-{}", r.id)),
            );
        }
    }
    if s.calendar_events.scope == Some(scope) {
        c = c
            .child(
                TextInput::new(&s.calendar_events.input)
                    .label("Exact local event JSON, wall time and zone/fold")
                    .width(None)
                    .height(180.)
                    .on_edit(|s: &mut State| &mut s.calendar_events.input)
                    .build(k)
                    .key("event-input"),
            )
            .child(
                Button::new("Review local event plan")
                    .on_press(|s: &mut State| s.review_calendar_event(false))
                    .build(k)
                    .key("event-review"),
            )
            .child(
                Button::new("Discard local draft")
                    .on_press(|s: &mut State| s.calendar_events.clear())
                    .build(k),
            );
        if s.calendar_events.old.is_some() {
            c = c.child(
                Button::new("Review local cancellation")
                    .on_press(|s: &mut State| s.review_calendar_event(true))
                    .build(k)
                    .key("event-cancel-review"),
            );
        }
        if let Some((r, token, _)) = &s.calendar_events.review {
            let nonce = token.clone();
            c=c.child(rune::text(format!("{}\nExpected {:?}\n{:?}\nUTC intervals and offsets: {:?}\nLocal conflicts: {:?}; omitted {}\n{}",r.local_label(),r.expected().map(|r|(r.id,r.revision)),r.draft(),r.intervals(),r.conflicts().matches,r.conflicts().omitted,r.conflicts().unknown_label)).font(k.ty.small).wrap_anywhere().color(k.c.text_base))
 .child(Button::new(if r.cancelling(){"Confirm local cancellation"}else{"Save exact local event plan"}).variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_calendar_event(&nonce)).build(k).key("event-confirm"));
        }
    }
    c
}
