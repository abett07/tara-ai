//! Foreground, separate Google Calendar scope and exact connector review.
//! No automatic sync, write, background access or reuse of a Gmail token.
use crate::{
    app::State,
    calendar_read_plan::{Page, Plan},
    connector_backend as c, gmail_oauth as g,
    workspace::Section,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};
type Grant = c::Grant;
type Review = c::Review;
enum Event {
    Authorized(Result<g::Session, ()>),
    Read {
        id: i64,
        review: Review,
        claim: String,
        result: Result<Page, ()>,
        renewed: bool,
    },
}
struct Pending {
    owner: i64,
    pause: i64,
    stop: Arc<AtomicBool>,
    rx: Receiver<Event>,
}
#[derive(Default)]
pub struct Connector {
    pub grants: Vec<Grant>,
    pub review: Option<(i64, Review, Plan)>,
    credential_review: Option<(i64, g::CredentialReview)>,
    revoke_review: Option<(c::RevokeReview, Option<g::CredentialReview>)>,
    pub page: Option<(Grant, Page)>,
    pending: Option<Pending>,
    pub notice: String,
}
impl Drop for Connector {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Connector {
    pub fn stop(&mut self) {
        if let Some(p) = &self.pending {
            p.stop.store(true, Ordering::Release);
        }
        self.review = None;
        self.credential_review = None;
        self.revoke_review = None;
        self.page = None;
    }
    fn busy(&self) -> bool {
        self.pending.is_some()
    }
}
fn path(grant: &Grant) -> Result<PathBuf, ()> {
    if grant.owner < 0
        || grant.binding.len() != 32
        || !grant
            .binding
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(());
    }
    Ok(crate::gmail_native::vault()?
        .join(format!("calendar-{}-{}.json", grant.owner, grant.binding)))
}
fn config() -> Result<g::Config, ()> {
    g::Config::load(&crate::gmail_native::root()?.join("google-oauth-client.json"))
}
fn launch(
    owner: i64,
    pause: i64,
    wake: Option<rune::Waker>,
    task: impl FnOnce(Arc<AtomicBool>) -> Event + Send + 'static,
) -> Result<Pending, ()> {
    let (tx, rx) = mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::Builder::new()
        .name("tara-calendar-foreground".into())
        .spawn(move || {
            let _ = tx.send(task(flag));
            if let Some(w) = wake {
                w();
            }
        })
        .map_err(|_| ())?;
    Ok(Pending {
        owner,
        pause,
        stop,
        rx,
    })
}
async fn stopped(flag: &AtomicBool) {
    while !flag.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
fn receipt(page: &Page) -> Result<String, ()> {
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(page).map_err(|_| ())?);
    Ok(serde_json::json!({"count":page.items.len(),"more":page.next_page_token.is_some(),"sha256":crate::library::digest(&bytes)}).to_string())
}
impl State {
    pub fn refresh_calendar_connector(&mut self) {
        let owner = self.active_bot_id();
        let panel = &mut self.calendar_read.connector;
        if panel.pending.as_ref().is_some_and(|p| p.owner != owner) {
            panel.stop();
        }
        panel.grants=self.store.as_ref().and_then(|s|s.connector_grants(owner).ok().map(|v|v.into_iter().filter(|g|s.connection().query_row("SELECT provider='calendar' AND scope=? FROM connector_authorizations WHERE grant_id=?",rusqlite::params![crate::calendar_read_plan::SCOPE,g.id],|r|r.get::<_,bool>(0)).unwrap_or(false)).collect())).unwrap_or_default();
        if panel
            .page
            .as_ref()
            .is_some_and(|(g, _)| !panel.grants.contains(g) || g.owner != owner)
        {
            panel.page = None;
        }
        if panel
            .review
            .as_ref()
            .is_some_and(|(_, r, _)| !panel.grants.contains(&r.grant) || r.grant.owner != owner)
        {
            panel.review = None;
        }
    }
    fn calendar_connector_ready(&mut self) -> bool {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.dispatch_is_paused()
            || self.calendar_read.connector.busy()
        {
            return false;
        }
        self.checkpoint();
        self.backend_snapshot_ready()
    }
    pub fn authorize_calendar(&mut self) {
        if !self.calendar_connector_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let Some(p) = self
            .store
            .as_ref()
            .and_then(|s| crate::dispatch_pause::get(s.connection()).ok())
            .filter(|p| !p.paused)
        else {
            return;
        };
        self.calendar_read.connector.stop();
        let result = launch(owner, p.revision, self.wake.clone(), move |flag| {
            let result = (|| {
                let config = config()?;
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| ())?;
                rt.block_on(async{tokio::select!{r=g::authorize_scope(&config,true,None,g::GoogleScope::CalendarRead)=>r,_=stopped(&flag)=>Err(())}})
            })();
            Event::Authorized(result)
        });
        match result {
            Ok(p) => {
                self.calendar_read.connector.pending = Some(p);
                self.calendar_read.connector.notice =
                    "Complete separate Calendar consent in your browser. No events requested yet."
                        .into();
            }
            Err(_) => {
                self.calendar_read.connector.notice = "Calendar consent could not start.".into()
            }
        }
    }
    pub fn propose_calendar_connector_read(&mut self, grant: &Grant) {
        if !self.calendar_connector_ready()
            || grant.owner != self.active_bot_id()
            || !self.calendar_read.connector.grants.contains(grant)
        {
            return;
        }
        self.calendar_read.connector.review = None;
        self.calendar_read.connector.credential_review = None;
        self.calendar_read.connector.page = None;
        let Some(plan) = self.calendar_read.preview.clone() else {
            return;
        };
        let result = (|| {
            let file = path(grant)?;
            let _lock = g::grant_lock(&file)?;
            let credential =
                g::CredentialReview::inspect(&file, g::GoogleScope::CalendarRead, &grant.binding)?;
            let store = self.store.as_mut().ok_or(())?;
            let pause = crate::dispatch_pause::get(store.connection()).map_err(|_| ())?;
            if !plan.valid_now(
                grant.owner,
                pause.revision,
                pause.paused,
                crate::runs::unix_now(),
            ) {
                return Err(());
            }
            let review = c::preview_calendar(
                store.connection(),
                grant.owner,
                grant,
                &plan.from,
                &plan.until,
            )
            .map_err(|_| ())?;
            let id = store
                .propose_connector_read(grant.owner, &review)
                .map_err(|_| ())?;
            Ok((id, review, plan, credential))
        })();
        match result {
            Ok((id, r, p, credential)) => {
                self.calendar_read.connector.review = Some((id, r, p));
                self.calendar_read.connector.credential_review = Some((id, credential));
                self.calendar_read.connector.notice =
                    "Review the exact request; separate approval required.".into();
            }
            Err(()) => {
                self.calendar_read.connector.notice =
                    "Calendar review changed or grant unavailable.".into()
            }
        }
    }
    pub fn approve_calendar_connector_read(&mut self) {
        if !self.calendar_connector_ready() {
            return;
        }
        let Some((id, review, plan)) = self.calendar_read.connector.review.take() else {
            return;
        };
        let owner = self.active_bot_id();
        let result = (|| {
            if owner != review.grant.owner || self.calendar_read.preview.as_ref() != Some(&plan) {
                return Err(());
            }
            let file = path(&review.grant)?;
            let lock = g::grant_lock(&file)?;
            let credential = self
                .calendar_read
                .connector
                .credential_review
                .take()
                .filter(|(n, _)| *n == id)
                .ok_or(())?
                .1;
            let session = credential.load_exact(&file)?;
            let renew = credential.renew;
            let store = self.store.as_mut().ok_or(())?;
            let claim = store
                .intelligence_write(|tx| {
                    let p = crate::dispatch_pause::get(tx)?;
                    if !plan.valid_now(owner, p.revision, p.paused, crate::runs::unix_now()) {
                        return Err(rusqlite::Error::InvalidQuery);
                    }
                    c::approve(tx, owner, id, &review)?;
                    let claim = c::claim_calendar(tx, owner, id, &review, &session)?;
                    if renew {
                        c::begin_refresh(tx, owner, id, &review, &claim)?;
                    }
                    Ok(claim)
                })
                .map_err(|_| ())?;
            let fallback = (review.clone(), claim.clone());
            match launch(owner, plan.pause_revision, self.wake.clone(), move |flag| {
                let _lock = lock;
                let result = (|| {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| ())?;
                    rt.block_on(async{tokio::select!{
                        r=tokio::time::timeout(Duration::from_secs(25),async{
                            let mut session=session;
                            if renew{session.refresh(&config()?,true).await?;if flag.load(Ordering::Acquire){return Err(());}session.save(&file)?;}
                            if flag.load(Ordering::Acquire){return Err(());}
                            session.read_calendar(&plan,true).await
                        })=>r.map_err(|_|())?,
                        _=stopped(&flag)=>Err(())
                    }})
                })();
                Event::Read {
                    renewed: renew && result.is_ok(),
                    id,
                    review,
                    claim,
                    result,
                }
            }) {
                Ok(p) => Ok(p),
                Err(()) => {
                    let _ = store.intelligence_write(|tx| {
                        c::finish(tx, owner, id, &fallback.0, &fallback.1, &Err(()))
                    });
                    Err(())
                }
            }
        })();
        match result {
            Ok(p) => {
                self.calendar_read.connector.pending = Some(p);
                self.calendar_read.connector.notice = "One reviewed Calendar read pending.".into();
            }
            Err(()) => {
                self.calendar_read.connector.notice =
                    "Read rejected or unavailable; no automatic retry.".into()
            }
        }
    }
    pub fn review_calendar_revoke(&mut self, grant: &Grant) {
        self.calendar_read.connector.revoke_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.calendar_read.connector.busy()
            || grant.owner != self.active_bot_id()
        {
            return;
        }
        let result = (|| {
            let file = path(grant)?;
            let _lock = g::grant_lock(&file)?;
            let credential =
                g::CredentialReview::inspect(&file, g::GoogleScope::CalendarRead, &grant.binding)
                    .ok();
            let r = c::preview_revoke(
                self.store.as_ref().ok_or(())?.connection(),
                grant.owner,
                self.current().id,
                grant,
                crate::runs::unix_now(),
            )
            .map_err(|_| ())?;
            if r.provider != "calendar" {
                return Err(());
            }
            Ok((r, credential))
        })();
        match result {
            Ok(r) => self.calendar_read.connector.revoke_review = Some(r),
            Err(()) => {
                self.calendar_read.connector.notice =
                    "Calendar revocation review unavailable.".into()
            }
        }
    }
    pub fn confirm_calendar_revoke(&mut self) {
        let Some((r, credential)) = self.calendar_read.connector.revoke_review.take() else {
            return;
        };
        self.revoke_calendar_local(&r, credential.as_ref());
    }
    fn revoke_calendar_local(
        &mut self,
        review: &c::RevokeReview,
        credential: Option<&g::CredentialReview>,
    ) {
        let grant = &review.grant;
        if review.chat != self.current().id || review.provider != "calendar" {
            return;
        }
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.calendar_read.connector.busy()
            || grant.owner != self.active_bot_id()
            || !self.calendar_read.connector.grants.contains(grant)
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = (|| {
            let file = path(grant)?;
            let _lock = g::grant_lock(&file)?;
            let current =
                g::CredentialReview::inspect(&file, g::GoogleScope::CalendarRead, &grant.binding)
                    .ok();
            if current.as_ref() != credential {
                return Err(());
            }
            let store = self.store.as_mut().ok_or(())?;
            store
                .intelligence_write(|tx| {
                    c::revoke_reviewed(
                        tx,
                        grant.owner,
                        review.chat,
                        review,
                        crate::runs::unix_now(),
                    )
                })
                .map_err(|_| ())?;
            if credential.is_some()
                && g::Session::load_scope(&file, g::GoogleScope::CalendarRead)
                    .is_ok_and(|s| s.binding() == grant.binding)
            {
                std::fs::remove_file(file).map_err(|_| ())?;
            } else {
                return Err(());
            }
            Ok(())
        })();
        self.calendar_read.connector.stop();
        self.refresh_calendar_connector();
        self.calendar_read.connector.notice=if result.is_ok(){"Local Calendar grant revoked and token removed. Manage provider authorization separately in Google Account."}else{"Revocation or token deletion not fully verified. Inspect local state; manage provider access separately."}.into();
    }
    pub(crate) fn poll_calendar_connector(&mut self) -> bool {
        let Some(p) = self.calendar_read.connector.pending.as_ref() else {
            return false;
        };
        let valid = self.active_bot_id() == p.owner
            && self.section == Some(Section::Connectors)
            && self
                .store
                .as_ref()
                .and_then(|s| crate::dispatch_pause::get(s.connection()).ok())
                .is_some_and(|s| !s.paused && s.revision == p.pause);
        if !valid {
            p.stop.store(true, Ordering::Release);
        }
        let event = match p.rx.try_recv() {
            Ok(e) => Some(e),
            Err(TryRecvError::Empty) => return false,
            Err(_) => None,
        };
        let p = self.calendar_read.connector.pending.take().unwrap();
        let allowed = valid && !p.stop.load(Ordering::Acquire);
        match event {
            Some(Event::Authorized(Ok(session))) if allowed => {
                let result = (|| {
                    let store = self.store.as_mut().ok_or(())?;
                    store
                        .intelligence_write(|tx| {
                            let current = crate::dispatch_pause::get(tx)?;
                            if current.paused || current.revision != p.pause {
                                return Err(rusqlite::Error::InvalidQuery);
                            }
                            let grant = c::register_calendar(tx, p.owner, &session)?;
                            let file = path(&grant).map_err(|_| rusqlite::Error::InvalidQuery)?;
                            let _lock =
                                g::grant_lock(&file).map_err(|_| rusqlite::Error::InvalidQuery)?;
                            if file.exists() {
                                return Err(rusqlite::Error::InvalidQuery);
                            }
                            session
                                .save(&file)
                                .map_err(|_| rusqlite::Error::InvalidQuery)?;
                            Ok(())
                        })
                        .map_err(|_| ())
                })();
                self.calendar_read.connector.notice = if result.is_ok() {
                    "Calendar grant stored separately. Review a read window before fetching events."
                } else {
                    "Calendar grant not verified; inspect setup. No event request made."
                }
                .into();
            }
            Some(Event::Read {
                id,
                review,
                claim,
                result,
                renewed,
            }) => {
                let result = if allowed { result } else { Err(()) };
                let durable = result.as_ref().map_err(|_| ()).and_then(receipt);
                let finished = self.store.as_mut().is_some_and(|s| {
                    s.intelligence_write(|tx| {
                        c::finish_with_refresh(tx, p.owner, id, &review, &claim, &durable, renewed)
                    })
                    .is_ok()
                        && s.connector_read_result(p.owner, id)
                            .is_ok_and(|r| r.status == "completed")
                });
                self.calendar_read.connector.page = if finished && allowed {
                    result.ok().map(|v| (review.grant, v))
                } else {
                    None
                };
                self.calendar_read.connector.notice = if finished && allowed {
                    "Reviewed Calendar metadata received; only count/digest persisted."
                } else {
                    "Calendar read unknown or authority changed; no automatic retry."
                }
                .into();
            }
            _ => {
                self.calendar_read.connector.notice =
                    "Consent incomplete or cancelled. No connected status claimed.".into()
            }
        }
        self.refresh_calendar_connector();
        true
    }
}
pub fn controls(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let panel = &s.calendar_read.connector;
    let mut out = col()
        .gap(6.)
        .child(text(&panel.notice).font(k.ty.small).wrap_anywhere());
    if panel.busy() {
        return out.child(
            Button::new("Cancel pending Calendar operation")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| s.calendar_read.connector.stop())
                .build(k),
        );
    }
    out = out.child(
        Button::new("Authorize separate read-only Calendar grant")
            .on_press(State::authorize_calendar)
            .build(k)
            .key("calendar-authorize"),
    );
    for g in panel
        .grants
        .iter()
        .filter(|g| g.owner == s.active_bot_id() && g.active)
        .take(10)
    {
        let state = s
            .store
            .as_ref()
            .and_then(|store| c::refresh_state(store.connection(), g).ok());
        let blocked = state.is_none_or(c::RefreshState::blocked);
        out = out.child(
            text(
                state
                    .map(c::RefreshState::label)
                    .unwrap_or("Credential recovery status unavailable; reads blocked."),
            )
            .font(k.ty.small)
            .wrap_anywhere(),
        );
        let grant = g.clone();
        let revoke = g.clone();
        out = out
            .child(
                text(format!(
                    "Local Calendar grant #{} · separate reviewed access",
                    g.id
                ))
                .font(k.ty.small),
            )
            .child(
                Button::new("Review prepared window for this grant")
                    .disabled(blocked)
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.propose_calendar_connector_read(&grant))
                    .build(k)
                    .key(format!("calendar-review-{}", g.id)),
            )
            .child(
                Button::new("Review local Calendar revocation")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_calendar_revoke(&revoke))
                    .build(k)
                    .key(format!("calendar-revoke-{}", g.id)),
            );
    }
    if let Some((r, credential)) = panel
        .revoke_review
        .as_ref()
        .filter(|(r, _)| r.grant.owner == s.active_bot_id() && r.chat == s.current().id)
    {
        out=out.child(text(format!("Revoke local Calendar grant #{} r{} · {}. Google access unchanged. {}. Queued reads cancelled; completed history retained.",r.grant.id,r.grant.revision,r.scope,if credential.is_some(){"Matching private credential will be removed"}else{"Credential unavailable; no file deletion claim"})).font(k.ty.small).wrap_anywhere())
            .child(Button::new("Confirm reviewed Calendar revocation").on_press(State::confirm_calendar_revoke).build(k).key("calendar-revoke-confirm"))
            .child(Button::new("Keep grant").on_press(|s:&mut State|s.calendar_read.connector.revoke_review=None).build(k));
    }
    if let Some((_, r, p)) = panel.review.as_ref().filter(|(_, r, p)| {
        r.grant.owner == s.active_bot_id() && s.calendar_read.preview.as_ref() == Some(p)
    }) {
        out = out
            .child(
                text(
                    panel
                        .credential_review
                        .as_ref()
                        .map(|(_, v)| v.label())
                        .unwrap_or("Credential review unavailable; review again."),
                )
                .font(k.ty.small)
                .wrap_anywhere(),
            )
            .child(
                text(format!(
                    "{} · {} to {} · grant #{}",
                    r.disclosure, p.from, p.until, r.grant.id
                ))
                .font(k.ty.small)
                .wrap_anywhere(),
            )
            .child(
                Button::new("Approve one Calendar metadata read")
                    .on_press(State::approve_calendar_connector_read)
                    .build(k)
                    .key("calendar-approve"),
            );
    }
    if let Some((g, page)) = panel
        .page
        .as_ref()
        .filter(|(g, _)| g.owner == s.active_bot_id() && panel.grants.contains(g))
    {
        out = out.child(
            text(format!(
                "{} events · grant #{}{}",
                page.items.len(),
                g.id,
                if page.next_page_token.is_some() {
                    " · more not fetched"
                } else {
                    ""
                }
            ))
            .font(k.ty.small),
        );
        for e in &page.items {
            out = out
                .child(
                    text(e.summary.as_deref().unwrap_or("Title unavailable"))
                        .font(k.ty.ui)
                        .wrap_anywhere(),
                )
                .child(
                    text(format!(
                        "{} — {}",
                        e.start
                            .date_time
                            .as_deref()
                            .or(e.start.date.as_deref())
                            .unwrap_or("Unknown"),
                        e.end
                            .date_time
                            .as_deref()
                            .or(e.end.date.as_deref())
                            .unwrap_or("Unknown")
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                );
        }
        out = out.child(
            Button::new("Clear temporary Calendar metadata")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.calendar_read.connector.page = None)
                .build(k),
        );
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_calendar_grant_window_and_digest_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-cal-read-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        let gmail = g::Session::synthetic();
        let calendar = g::Session::synthetic_calendar();
        assert!(
            store
                .intelligence_write(|tx| c::register_calendar(tx, 0, &gmail))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| c::register_gmail(tx, 0, &calendar))
                .is_err()
        );
        let grant = store
            .intelligence_write(|tx| c::register_calendar(tx, 0, &calendar))
            .unwrap();
        assert!(
            c::preview_calendar(store.connection(), 1, &grant, "2027-01-01", "2027-01-02").is_err()
        );
        assert!(c::preview_gmail_inbox(store.connection(), 0, &grant).is_err());
        let review =
            c::preview_calendar(store.connection(), 0, &grant, "2027-01-01", "2027-01-02").unwrap();
        let mut changed = review.clone();
        changed.destination.push_str("&q=extra");
        assert!(store.propose_connector_read(0, &changed).is_err());
        let id = store.propose_connector_read(0, &review).unwrap();
        let claim = store
            .intelligence_write(|tx| {
                c::approve(tx, 0, id, &review)?;
                c::claim_calendar(tx, 0, id, &review, &calendar)
            })
            .unwrap();
        let page = Page {
            time_zone: Some("UTC".into()),
            next_page_token: None,
            items: Vec::new(),
        };
        let digest = receipt(&page).unwrap();
        store
            .intelligence_write(|tx| c::finish(tx, 0, id, &review, &claim, &Ok(digest.clone())))
            .unwrap();
        assert_eq!(
            store
                .connector_read_result(0, id)
                .unwrap()
                .public_projection
                .as_deref(),
            Some(digest.as_str())
        );
        assert!(
            store
                .intelligence_write(|tx| c::claim_calendar(tx, 0, id, &review, &calendar))
                .is_err()
        );
        store.revoke_connector(0, &grant).unwrap();
        assert!(
            c::preview_calendar(store.connection(), 0, &grant, "2027-01-01", "2027-01-02").is_err()
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
