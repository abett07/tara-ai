//! Native foreground OAuth and reviewed profile access through shared connector records.
use crate::{app::State, connector_backend as c, gmail_oauth as g, workspace::Section};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
};
enum Event {
    Authorized(Result<g::Session, ()>),
    Profile {
        review: c::Review,
        id: i64,
        claim: String,
        result: Result<String, ()>,
    },
    Revoked {
        grant: c::Grant,
        result: Result<(), ()>,
    },
}
struct Pending {
    owner: i64,
    kind: &'static str,
    result: Receiver<Event>,
    stop: Arc<AtomicBool>,
}
#[derive(Default)]
pub struct Panel {
    pub grants: Vec<c::Grant>,
    pub review: Option<(i64, c::Review)>,
    pub notice: String,
    pending: Option<Pending>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(p) = &self.pending {
            p.stop.store(true, Ordering::Release);
        }
    }
}
impl Panel {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
}
fn root() -> Result<PathBuf, ()> {
    Ok(directories::BaseDirs::new()
        .ok_or(())?
        .config_dir()
        .join("tara"))
}
fn vault() -> Result<PathBuf, ()> {
    use std::os::unix::fs::DirBuilderExt;
    let path = root()?.join("connector-secrets");
    match std::fs::DirBuilder::new().mode(0o700).create(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(()),
    }
    Ok(path)
}
fn path(grant: &c::Grant) -> Result<PathBuf, ()> {
    if grant.owner < 0
        || grant.binding.len() != 32
        || !grant
            .binding
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(());
    }
    Ok(vault()?.join(format!("gmail-{}-{}.json", grant.owner, grant.binding)))
}
fn launch(
    kind: &'static str,
    owner: i64,
    wake: Option<rune::Waker>,
    task: impl FnOnce(Arc<AtomicBool>) -> Event + Send + 'static,
) -> Result<Pending, ()> {
    let (tx, rx) = mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::Builder::new()
        .name("tara-gmail-foreground".into())
        .spawn(move || {
            let event = task(stopped);
            let _ = tx.send(event);
            if let Some(w) = wake {
                w();
            }
        })
        .map_err(|_| ())?;
    Ok(Pending {
        owner,
        kind,
        result: rx,
        stop,
    })
}
impl State {
    pub fn refresh_gmail(&mut self) {
        self.gmail.grants=self.store.as_ref().and_then(|s|s.connector_grants(self.active_bot_id()).ok().map(|v|v.into_iter().filter(|g|s.connector_preview(g.owner,g).is_ok_and(|r|r.capability=="gmail.metadata-profile.read")||(!g.active&&s.connection().query_row("SELECT provider='gmail' FROM connector_authorizations WHERE grant_id=?",[g.id],|r|r.get::<_,bool>(0)).unwrap_or(false))).collect())).unwrap_or_default();
    }
    fn gmail_ready(&mut self) -> bool {
        if !self.live_allowed() || self.section != Some(Section::Connectors) || self.gmail.busy() {
            return false;
        }
        self.checkpoint();
        self.backend_snapshot_ready()
    }
    pub fn authorize_gmail(&mut self) {
        if !self.gmail_ready() {
            return;
        }
        let owner = self.active_bot_id();
        self.gmail.review = None;
        let result = launch("authorize", owner, self.wake.clone(), move |stop| {
            let result = (|| {
                let config = g::Config::load(&root()?.join("google-oauth-client.json"))?;
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| ())?;
                rt.block_on(async {tokio::select!{
              result=g::authorize_profile(&config,true)=>result,
              _=async {while !stop.load(Ordering::Acquire){tokio::time::sleep(std::time::Duration::from_millis(100)).await;}}=>Err(())
            }})
            })();
            Event::Authorized(result)
        });
        match result{Ok(p)=>{self.gmail.pending=Some(p);self.gmail.notice="Complete Google consent in your normal browser. No profile or messages have been read; authorization remains unverified.".into();},Err(_)=>self.gmail.notice="Could not start normal Google consent. Check private desktop client configuration.".into()}
    }
    pub fn cancel_gmail_authorization(&mut self) {
        if let Some(p) = &self.gmail.pending {
            if p.owner == self.active_bot_id() && p.kind == "authorize" {
                p.stop.store(true, Ordering::Release);
                self.gmail.notice =
                    "Cancellation requested locally. No connected status is assumed.".into();
            }
        }
    }
    pub fn review_gmail_profile(&mut self, grant: &c::Grant) {
        if !self.gmail_ready()
            || grant.owner != self.active_bot_id()
            || !self.gmail.grants.contains(grant)
        {
            return;
        }
        let result = (|| {
            let store = self.store.as_mut().ok_or(())?;
            let review = store
                .connector_preview(grant.owner, grant)
                .map_err(|_| ())?;
            if review.capability != "gmail.metadata-profile.read" {
                return Err(());
            }
            let id = store
                .propose_connector_read(grant.owner, &review)
                .map_err(|_| ())?;
            Ok((id, review))
        })();
        match result {
            Ok(v) => self.gmail.review = Some(v),
            Err(_) => self.gmail.notice = "Profile review unavailable or grant revoked.".into(),
        }
    }
    pub fn approve_gmail_profile(&mut self) {
        if !self.gmail_ready() {
            return;
        }
        let Some((id, review)) = self.gmail.review.clone() else {
            return;
        };
        if review.grant.owner != self.active_bot_id() {
            return;
        }
        let result = (|| -> Result<Pending, ()> {
            let file = path(&review.grant)?;
            let session = g::Session::load(&file)?;
            let claim = self
                .store
                .as_mut()
                .ok_or(())?
                .intelligence_write(|tx| {
                    c::approve(tx, review.grant.owner, id, &review)?;
                    c::claim_gmail(tx, review.grant.owner, id, &review, &session)
                })
                .map_err(|_| ())?;
            let owner = review.grant.owner;
            let fallback_review = review.clone();
            let fallback_claim = claim.clone();
            match launch("profile", owner, self.wake.clone(), move |_stop| {
                let result = (|| {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| ())?;
                    rt.block_on(async {
                        let mut session = session;
                        if session.needs_refresh() {
                            let config =
                                g::Config::load(&root()?.join("google-oauth-client.json"))?;
                            session.refresh(&config, true).await?;
                            session.save(&file)?;
                        }
                        session.verify_profile(true).await?;
                        Ok("{\"profile_verified\":true,\"messages_accessed\":false}".to_owned())
                    })
                })();
                Event::Profile {
                    review,
                    id,
                    claim,
                    result,
                }
            }) {
                Ok(p) => Ok(p),
                Err(_) => {
                    let _ = self.store.as_mut().unwrap().intelligence_write(|tx| {
                        c::finish(tx, owner, id, &fallback_review, &fallback_claim, &Err(()))
                    });
                    Err(())
                }
            }
        })();
        self.gmail.review = None;
        match result {
            Ok(p) => {
                self.gmail.pending = Some(p);
                self.gmail.notice="One approved profile verification in progress. No message endpoints are accessed.".into();
            }
            Err(_) => {
                self.gmail.notice =
                    "Profile dispatch rejected or unavailable; no automatic retry.".into()
            }
        }
    }
    pub fn revoke_gmail(&mut self, grant: &c::Grant, provider: bool) {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || grant.owner != self.active_bot_id()
            || !self.gmail.grants.contains(grant)
            || !grant.active
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let file = match path(grant) {
            Ok(v) => v,
            Err(_) => return,
        };
        let session = if provider {
            match g::Session::load(&file) {
                Ok(v) => Some(v),
                Err(_) => {
                    self.gmail.notice="Private grant unavailable. Revoke locally or manage access in your Google Account.".into();
                    return;
                }
            }
        } else {
            None
        };
        if self
            .store
            .as_mut()
            .unwrap()
            .revoke_connector(grant.owner, grant)
            .is_err()
        {
            self.gmail.notice = "Local revocation rejected: grant changed.".into();
            return;
        }
        self.gmail.review = None;
        if let Some(mut session) = session {
            if self.gmail.busy() {
                let _ = g::Session::delete_local(&file, &grant.binding);
                self.gmail.notice="Local grant revoked. Another operation is pending; provider revocation was not dispatched. Manage Google access normally.".into();
            } else {
                let g = grant.clone();
                match launch("revoke",grant.owner,self.wake.clone(),move|_stop|{let result=(||{let rt=tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_|())?;let revoked=rt.block_on(session.revoke(true));let removed=g::Session::delete_local(&file,&g.binding);revoked.and(removed)})();Event::Revoked{grant:g,result}}){Ok(p)=>{self.gmail.pending=Some(p);self.gmail.notice="Locally revoked. Waiting for explicit provider revocation verification.".into();},Err(_)=>self.gmail.notice="Locally revoked; provider revocation unverified. Manage access in your Google Account.".into()}
            }
        } else {
            let removed = g::Session::delete_local(&file, &grant.binding).is_ok();
            self.gmail.notice=if removed{"Local grant revoked and private token file deleted. Google authorization is unchanged."}else{"Local grant revoked. Token file deletion unverified; inspect the owner-only vault. Google authorization is unchanged."}.into();
        }
        self.refresh_gmail();
    }
    pub(crate) fn poll_gmail(&mut self) -> bool {
        let Some(p) = &self.gmail.pending else {
            return false;
        };
        let event = match p.result.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Empty) => return false,
            Err(_) => None,
        };
        let p = self.gmail.pending.take().unwrap();
        match event{
          Some(Event::Authorized(Ok(session))) if !p.stop.load(Ordering::Acquire)=>{
            let registered=self.store.as_mut().ok_or(()).and_then(|s|s.intelligence_write(|tx|c::register_gmail(tx,p.owner,&session)).map_err(|_|()));
            match registered{Ok(grant)=>{if path(&grant).and_then(|f|session.save(&f)).is_ok(){self.gmail.notice="Google grant saved privately for its selected agent. Profile access still requires an exact read review.".into();}else{let _=self.store.as_mut().unwrap().revoke_connector(grant.owner,&grant);self.gmail.notice="Private token storage failed. Local grant revoked; no profile read occurred.".into();}},Err(_)=>self.gmail.notice="Authorization could not bind to its owner. No profile read or connected status claimed.".into()}
          },
          Some(Event::Profile{review,id,claim,result})=>{
            let finished=self.store.as_mut().is_some_and(|s|s.intelligence_write(|tx|c::finish(tx,review.grant.owner,id,&review,&claim,&result)).is_ok()&&s.connector_read_result(review.grant.owner,id).is_ok_and(|r|r.status=="completed"));
            self.gmail.notice=if finished{"Gmail profile verified. Address discarded; no messages accessed. This is the recorded read result, not a perpetual connection guarantee."}else{"Profile outcome unverified or authority changed. Read claim held; no automatic retry."}.into();
          },
          Some(Event::Revoked{grant,result})=>{self.gmail.notice=format!("Grant #{} locally revoked. {}",grant.id,if result.is_ok(){"Google revocation and local token deletion verified."}else{"Google revocation or token deletion unverified; manage access normally in your Google Account."});},
          _=>self.gmail.notice="Google authorization incomplete or cancelled. No account connection claimed. Correct setup and use normal consent again.".into()
        }
        self.gmail.notice = format!("Agent #{}: {}", p.owner, self.gmail.notice);
        self.refresh_gmail();
        true
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let mut card=col().w_full().gap(8.).padding(12.).radius(14.).fill(k.c.layer_01)
      .child(text("Gmail · read-only profile").color(k.c.text_base).font(k.ty.ui_medium))
      .child(text("Official Google consent · gmail.metadata only. Tokens stay private. Profile reads require separate review; message access and sending are unavailable.").color(k.c.text_base).font(k.ty.small).wrap());
    if !s.live_allowed() {
        return card
            .child(text("Open a saved workspace to authorize a connector.").color(k.c.text_base));
    }
    card = card.child(text(&s.gmail.notice).color(k.c.text_base).wrap());
    if s.gmail
        .pending
        .as_ref()
        .is_some_and(|p| p.kind == "authorize")
    {
        card = card.child(
            Button::new("Cancel pending authorization")
                .variant(ButtonVariant::Ghost)
                .on_press(State::cancel_gmail_authorization)
                .build(k)
                .key("gmail-cancel"),
        );
    } else if !s.gmail.busy() {
        card = card.child(
            Button::new("Authorize Gmail in your browser")
                .on_press(State::authorize_gmail)
                .build(k)
                .key("gmail-authorize"),
        );
    }
    for grant in s
        .gmail
        .grants
        .iter()
        .filter(|g| g.owner == s.active_bot_id())
    {
        card = card.child(
            text(format!(
                "Grant #{} · {}",
                grant.id,
                if grant.active {
                    "authorized locally; review a profile read"
                } else {
                    "locally revoked"
                }
            ))
            .color(k.c.text_base)
            .wrap(),
        );
        if grant.active {
            let g = grant.clone();
            card = card.child(
                Button::new("Review read-only profile verification")
                    .disabled(s.gmail.busy())
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_gmail_profile(&g))
                    .build(k)
                    .key(format!("gmail-review-{}", grant.id)),
            );
            for provider in [false, true] {
                let g = grant.clone();
                card = card.child(
                    Button::new(if provider {
                        "Revoke Google grant and delete local tokens"
                    } else {
                        "Revoke locally and delete private tokens"
                    })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| s.revoke_gmail(&g, provider))
                    .build(k)
                    .key(format!("gmail-revoke-{}-{provider}", grant.id)),
                );
            }
        }
    }
    if let Some((_, r)) = s
        .gmail
        .review
        .as_ref()
        .filter(|(_, r)| r.grant.owner == s.active_bot_id())
    {
        card = card
            .child(text(&r.disclosure).color(k.c.text_base).wrap())
            .child(
                text(format!("{} {}", r.method, r.destination))
                    .color(k.c.text_base)
                    .font(k.ty.small)
                    .wrap(),
            )
            .child(
                Button::new("Approve this profile verification")
                    .on_press(State::approve_gmail_profile)
                    .build(k)
                    .key("gmail-profile-approve"),
            )
            .child(
                Button::new("Discard read review")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.gmail.review = None)
                    .build(k),
            );
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    #[test]
    fn native_profile_review_creates_exact_pending_read_without_network_or_auto_approval() {
        let file = std::env::temp_dir().join(format!(
            "tara-gmail-native-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut state = State::from_store(crate::storage::Store::open(&file).unwrap()).unwrap();
        let session = g::Session::synthetic();
        let grant = state
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| c::register_gmail(tx, 0, &session))
            .unwrap();
        state.open_connectors();
        let mut r = Runtime::new(
            state,
            |s: &State, _: &mut rune::Cx<State>| card(s, &s.appearance.kit(false)),
            (900., 1200.),
            Env::new(false, 1.),
        );
        r.frame(0.);
        let key = format!("gmail-review-{}", grant.id);
        let (x, y) = r.find(&key).unwrap();
        r.pointer_move(x, y);
        r.pointer_down(x, y);
        r.pointer_up(x, y);
        r.frame(0.);
        assert!(r.find("gmail-profile-approve").is_some());
        assert!(!r.state.gmail.busy());
        let (id, review) = r.state.gmail.review.as_ref().unwrap();
        assert_eq!(review.method, "GET");
        assert!(review.destination.ends_with("profile?fields=emailAddress"));
        assert_eq!(
            r.state
                .store
                .as_ref()
                .unwrap()
                .connector_read_result(0, *id)
                .unwrap()
                .status,
            "proposed"
        );
        let mut wrong = grant.clone();
        wrong.owner = 1;
        r.state.review_gmail_profile(&wrong);
        assert_eq!(r.state.gmail.review.as_ref().unwrap().1.grant.owner, 0);
        drop(r);
        std::fs::remove_file(file).unwrap();
    }
}
