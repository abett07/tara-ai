//! Explicit one-shot local Activity reminder from an exact reviewed gift report.
//! A clock creates only an awaiting-approval note proposal. No automatic note,
//! purchase, external notification, sending, booking or background authority.
use super::{Kind, receipts};
use crate::{
    app::State,
    calendar_plan,
    structured_store::{self, Record},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use std::time::{Duration, Instant};

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Review {
    bot: i64,
    chat: i64,
    source: Record,
    date: String,
    offset: String,
    note: String,
    calendar: calendar_plan::Preview,
    pause: i64,
}
fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    source: &Record,
    date: &str,
    offset: &str,
    note: &str,
    now: i64,
) -> rusqlite::Result<Review> {
    let pause = crate::dispatch_pause::get(c)?;
    if pause.paused
        || !crate::domain_revision_store::owned(c, bot, chat)?
        || source.bot != bot
        || source.revision != 1
        || date.len() != 16
        || date.contains('\n')
        || offset.parse::<i16>().is_err()
        || note.trim() != note
        || note.is_empty()
        || note.len() > 500
        || note.chars().any(char::is_control)
        || !crate::intelligence::safe_identity(note)
    {
        return Err(invalid());
    }
    let docs = structured_store::list(c, bot)?;
    if !docs.contains(source)
        || !receipts(c, bot, &docs)?.iter().any(|r| {
            r.artifact == source.id
                && r.kind == Kind::GiftPlan.key()
                && r.original
                && r.links > 0
                && r.current == r.links
        })
    {
        return Err(invalid());
    }
    let originating_chat:i64=c.query_row("SELECT chat_id FROM local_reviewed_report_receipts WHERE artifact_id=? AND bot_id=? AND kind='gift_plan'",params![source.id,bot],|r|r.get(0))?;
    if originating_chat != chat {
        return Err(invalid());
    }
    let digest = crate::library::digest(source.content.encode().as_bytes());
    let task = format!(
        "note: Occasion reminder (reviewed gift-plan snapshot #{} r{} SHA-256 {}): {}",
        source.id, source.revision, digest, note
    );
    let calendar = calendar_plan::Preview::prepare(bot, chat, now, date, offset, false, &task)
        .map_err(|_| invalid())?;
    if calendar.due.len() != 1 || calendar.rule.is_some() || !calendar.skipped.is_empty() {
        return Err(invalid());
    }
    let payload = task.strip_prefix("note: ").ok_or_else(invalid)?;
    if crate::schedule::list(c)?.valid.iter().any(|s| {
        s.bot == bot
            && s.chat == chat
            && s.due == calendar.due[0] as u64
            && s.operation == crate::runs::Operation::DraftNote
            && s.payload == payload
    }) {
        return Err(invalid());
    }
    Ok(Review {
        bot,
        chat,
        source: source.clone(),
        date: date.into(),
        offset: offset.into(),
        note: note.into(),
        calendar,
        pause: pause.revision,
    })
}
fn save(tx: &Transaction<'_>, r: &Review, now: i64) -> rusqlite::Result<i64> {
    if preview(
        tx, r.bot, r.chat, &r.source, &r.date, &r.offset, &r.note, now,
    )? != *r
    {
        return Err(invalid());
    }
    // Existing reviewed calendar and schedule transaction, including absolute fixed offset,
    // bounded one-year horizon, quota, exact due and durable occurrence history.
    tx.execute_batch("SAVEPOINT gift_reminder_save")?;
    let result = (|| {
        calendar_plan::save(tx, &r.calendar, now)?;
        let id = tx.last_insert_rowid();
        let saved = crate::schedule::list(tx)?
            .valid
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(invalid)?;
        if saved.bot != r.bot
            || saved.chat != r.chat
            || saved.due != r.calendar.due[0] as u64
            || saved.interval.is_some()
            || saved.status != "pending"
            || saved.operation != crate::runs::Operation::DraftNote
            || r.calendar.task.strip_prefix("note: ") != Some(saved.payload.as_str())
        {
            return Err(invalid());
        }
        Ok(id)
    })();
    match result {
        Ok(id) => {
            tx.execute_batch("RELEASE gift_reminder_save")?;
            Ok(id)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO gift_reminder_save; RELEASE gift_reminder_save")?;
            Err(e)
        }
    }
}
#[derive(Default)]
pub struct Panel {
    pub date: TextEdit,
    pub offset: TextEdit,
    pub note: TextEdit,
    source: Option<Record>,
    scope: Option<(i64, i64)>,
    review: Option<(Review, String, Instant)>,
    pub notice: Option<String>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.source = None;
        self.scope = None;
        self.review = None;
        self.date.replace_text("");
        self.offset.replace_text("");
        self.note.replace_text("");
        self.notice = None;
    }
}
impl State {
    fn gift_reminder_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed() && self.section == Some(Section::Spaces) && !self.current().archived)
            .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn begin_gift_reminder(&mut self, source: &Record) {
        self.local_report.reminder.clear();
        let Some(scope) = self.gift_reminder_scope() else {
            return;
        };
        if !self.structured_artifacts.contains(source) {
            return;
        }
        self.local_report.reminder.scope = Some(scope);
        self.local_report.reminder.source = Some(source.clone());
    }
    pub fn review_gift_reminder(&mut self) {
        self.local_report.reminder.review = None;
        let Some((bot, chat)) = self.gift_reminder_scope() else {
            return;
        };
        let p = &self.local_report.reminder;
        if p.scope != Some((bot, chat)) {
            return;
        }
        let (Some(source), Some(db)) = (&p.source, &self.store) else {
            return;
        };
        let result = preview(
            db.connection(),
            bot,
            chat,
            source,
            &p.date.text,
            &p.offset.text,
            &p.note.text,
            crate::runs::unix_now() as i64,
        )
        .and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| invalid())?,
                Instant::now() + Duration::from_secs(300),
            ))
        });
        match result{
            Ok(r)=>{self.local_report.reminder.review=Some(r);self.local_report.reminder.notice=None;}
            Err(_)=>self.local_report.reminder.notice=Some("Reminder rejected: check current original gift report, source, date, offset, text, duplicate or paused workspace.".into()),
        }
    }
    pub fn confirm_gift_reminder(&mut self, token: &str) {
        let p = &mut self.local_report.reminder;
        if p.review.as_ref().is_none_or(|v| v.1 != token) {
            return;
        }
        let (r, _, until) = p.review.take().unwrap();
        if Instant::now() >= until
            || p.scope != Some((r.bot, r.chat))
            || p.source.as_ref() != Some(&r.source)
            || p.date.text != r.date
            || p.offset.text != r.offset
            || p.note.text != r.note
            || self.gift_reminder_scope() != Some((r.bot, r.chat))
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
            .intelligence_write(|tx| save(tx, &r, crate::runs::unix_now() as i64));
        self.local_report.reminder.clear();
        self.local_report.reminder.notice = Some(match result {
            Ok(id) => format!(
                "Reviewed one-shot Activity reminder #{} saved. At due time, an awaiting-approval local note proposal is generated. Source is a historical snapshot, not live monitoring. Manage in Activity.",
                id
            ),
            Err(_) => "Reminder changed or unavailable; nothing scheduled.".into(),
        });
        self.refresh_runs();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c=rune::col().gap(6.).w_full().key("gift-reminder-panel")
        .child(rune::text("Occasion reminders — local Activity").font(k.ty.ui_medium).color(k.c.text_base))
        .child(rune::text("Choose an original reviewed gift plan with current sources. Set a separate future date/time, fixed UTC offset and exact reminder text. The worker creates a note proposal awaiting approval, not a purchase, notification delivery or automatic external action. Source stays a historical snapshot; cancel or review changes in Activity.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
    let Some(scope) = s.gift_reminder_scope() else {
        return c;
    };
    for receipt in s.local_report.receipts.iter().filter(|r| {
        r.kind == Kind::GiftPlan.key() && r.original && r.links > 0 && r.current == r.links
    }) {
        if let Some(source) = s
            .structured_artifacts
            .iter()
            .find(|a| a.id == receipt.artifact)
        {
            let snap = source.clone();
            c = c.child(
                Button::new(format!(
                    "Review occasion reminder for {} (#{} r{})",
                    source.content.title(),
                    source.id,
                    source.revision
                ))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.begin_gift_reminder(&snap))
                .build(k)
                .key(format!("gift-reminder-open-{}", source.id)),
            );
        }
    }
    let p = &s.local_report.reminder;
    if let Some(n) = &p.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    if p.scope == Some(scope) && p.source.is_some() {
        c = c
            .child(
                TextInput::new(&p.date)
                    .label("Reminder date and time (YYYY-MM-DD HH:MM)")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.local_report.reminder.date)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key("gift-reminder-date"),
            )
            .child(
                TextInput::new(&p.offset)
                    .label("UTC offset in minutes, e.g. -360")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.local_report.reminder.offset)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key("gift-reminder-offset"),
            )
            .child(
                TextInput::new(&p.note)
                    .label("Exact local reminder text")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.local_report.reminder.note)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key("gift-reminder-note"),
            )
            .child(
                Button::new("Review exact one-shot reminder")
                    .on_press(State::review_gift_reminder)
                    .build(k)
                    .key("gift-reminder-review"),
            )
            .child(
                Button::new("Discard reminder")
                    .on_press(|s: &mut State| s.local_report.reminder.clear())
                    .build(k),
            );
        if let Some((r, t, _)) = &p.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(format!(
                        "Exact due: {}\n{}",
                        calendar_plan::label(r.calendar.due[0], r.calendar.offsets[0]),
                        r.calendar.task
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere()
                    .color(k.c.text_base),
                )
                .child(
                    Button::new("Schedule exact reviewed local reminder")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_gift_reminder(&token))
                        .build(k)
                        .key("gift-reminder-confirm"),
                );
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document_block_model::{BlockKind, Document, DocumentBlock},
        runs::{Operation, Status},
        storage::Store,
        structured_store::Content,
    };
    use rune::{Env, Runtime, accesskit::Action};
    #[test]
    fn sr215_native_gift_reminder_exact_review_reopen_due_once() {
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(||{
            let activate=|r:&mut Runtime<State>,key:&str|{assert!(r.accessibility_action(key,Action::Click,None),"native {key}");r.frame(0.);};
            let dir=std::env::temp_dir().join(format!("tara-sr215-{}",crate::native_session_auth::nonce().unwrap()));std::fs::create_dir(&dir).unwrap();
            let db=dir.join("fixture.sqlite");let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();let(bot,chat)=(state.active_bot_id(),state.current().id);
            let text=serde_json::json!({"option_alias":"A","description":"Synthetic gift","currency":"USD","cost_minor":3000,"lead_days":7,"note":null}).to_string();
            let source=Content::Document(Document{title:"Synthetic gifts".into(),blocks:vec![DocumentBlock{id:1,kind:BlockKind::Paragraph,text:text.clone()}]});
            let st=state.store.as_mut().unwrap();st.save_structured(bot,chat,None,&source).unwrap();let source=st.structured_artifacts(bot).unwrap()[0].clone();
            state.open_section(Section::Spaces);
            let raw=serde_json::json!({"as_of":"2026-12-13","occasion_alias":"Synthetic occasion","occasion_date":"2027-01-01","budget_currency":"USD","budget_minor":5000,"sources":[{"source_id":source.id,"block_id":1,"excerpt":text}]}).to_string();
            let mut r=Runtime::new(state,crate::view::view,(1440.,9000.),Env::new(false,1.));r.frame(0.);
            activate(&mut r,"local-report-gift_plan");r.state.local_report.input.replace_text(&raw);r.invalidate();r.frame(0.);activate(&mut r,"local-report-review");activate(&mut r,"local-report-save");
            let receipt=&r.state.local_report.receipts[0];let plan=r.state.structured_artifacts.iter().find(|a|a.id==receipt.artifact).unwrap().clone();
            activate(&mut r,&format!("gift-reminder-open-{}",plan.id));
            let now=crate::runs::unix_now() as i64;let due=((now+86400)/60)*60;
            let t=crate::local_time_offset::from_epoch_seconds(due,-360).unwrap();
            let date=format!("{:04}-{:02}-{:02} {:02}:{:02}",t.year,t.month,t.day,t.hour,t.minute);
            r.state.local_report.reminder.date.replace_text(&date);r.state.local_report.reminder.offset.replace_text("-360");r.state.local_report.reminder.note.replace_text("Check the synthetic gift plan");r.invalidate();r.frame(0.);
            activate(&mut r,"gift-reminder-review");assert!(r.find("gift-reminder-confirm").is_some());
            assert!(r.state.store.as_ref().unwrap().schedules().unwrap().valid.is_empty());assert!(r.state.runs.is_empty());
            activate(&mut r,"gift-reminder-confirm");
            let rows=r.state.store.as_ref().unwrap().schedules().unwrap().valid;assert_eq!(rows.len(),1,"{:?}",r.state.local_report.reminder.notice);let schedule=rows[0].clone();
            assert_eq!(schedule.due,due as u64);assert_eq!(schedule.operation,Operation::DraftNote);assert!(schedule.payload.contains("Check the synthetic gift plan"));assert!(schedule.payload.contains(&crate::library::digest(plan.content.encode().as_bytes())));assert!(r.state.runs.is_empty());
            let c=r.state.store.as_ref().unwrap().connection();assert!(preview(c,bot,chat,&plan,&date,"-360","Check the synthetic gift plan",now).is_err());
            assert!(preview(c,bot+1,chat,&plan,&date,"-360","Other",now).is_err());
            assert!(preview(c,bot,chat,&plan,&date,"not offset","Other",now).is_err());
            // A source edit between native review and confirmation invalidates a new reminder.
            activate(&mut r,&format!("gift-reminder-open-{}",plan.id));
            r.state.local_report.reminder.date.replace_text(&date);
            r.state.local_report.reminder.offset.replace_text("-360");
            r.state.local_report.reminder.note.replace_text("Second synthetic reminder");
            r.invalidate();r.frame(0.);activate(&mut r,"gift-reminder-review");
            assert!(r.find("gift-reminder-confirm").is_some());
            let Content::Document(mut changed)=source.content.clone() else{panic!()};
            changed.title="Changed gift option source".into();
            r.state.store.as_mut().unwrap().save_structured(bot,chat,Some(&source),&Content::Document(changed)).unwrap();
            activate(&mut r,"gift-reminder-confirm");
            assert_eq!(r.state.store.as_ref().unwrap().schedules().unwrap().valid.len(),1);
            drop(r);let state=State::from_store(Store::open(&db).unwrap()).unwrap();assert_eq!(state.store.as_ref().unwrap().schedules().unwrap().valid[0],schedule);assert!(state.runs.is_empty());drop(state);
            let mut c=Connection::open(&db).unwrap();assert!(!crate::schedule::tick(&mut c,due as u64-1).unwrap());
            assert!(crate::schedule::tick(&mut c,due as u64).unwrap());assert!(!crate::schedule::tick(&mut c,due as u64+1).unwrap());drop(c);
            let state=State::from_store(Store::open(&db).unwrap()).unwrap();let rows=state.store.as_ref().unwrap().schedules().unwrap().valid;assert_eq!(rows[0].status,"proposed");
            let runs=state.store.as_ref().unwrap().runs().unwrap();assert_eq!(runs.len(),1);assert_eq!(runs[0].status,Status::AwaitingApproval);assert_eq!(runs[0].payload,schedule.payload);
            if let Some(e)=std::env::var_os("TARA_EXPORT_FIXTURE_DIR"){
                let out=serde_json::json!({"schedule_id":schedule.id,"source_id":plan.id,"source_revision":plan.revision,"source_digest":crate::library::digest(plan.content.encode().as_bytes()),"due":due,"offset_minutes":-360,"status":rows[0].status,"run_id":runs[0].id,"run_status":"AwaitingApproval","payload":runs[0].payload});
                std::fs::write(std::path::PathBuf::from(e).join("sr215-local-reminder.json"),serde_json::to_vec(&out).unwrap()).unwrap();
            }
            drop(state);std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
}
