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
struct ReadOutcome {
    receipt: String,
    inbox: Option<g::InboxPreview>,
}
enum Event {
    Authorized(Result<g::Session, ()>),
    Profile {
        review: c::Review,
        id: i64,
        claim: String,
        result: Result<ReadOutcome, ()>,
        renewed: bool,
        chat: i64,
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
    credential_review: Option<(i64, g::CredentialReview)>,
    revoke_review: Option<(c::RevokeReview, bool, Option<g::CredentialReview>)>,
    pub notice: String,
    inbox: Option<InboxSnapshot>,
    read_chat: Option<i64>,
    triage: Option<Triage>,
    adoption: Option<Adoption>,
    pending: Option<Pending>,
}
struct InboxSnapshot {
    chat: i64,
    id: i64,
    review: c::Review,
    inbox: g::InboxPreview,
}
fn inbox_receipt(inbox: &g::InboxPreview) -> Result<String, ()> {
    let mut ids = std::collections::BTreeSet::new();
    if inbox.items.len() > g::INBOX_LIMIT
        || inbox.items.iter().any(|item| {
            item.id.is_empty()
                || item.id.len() > 128
                || !item
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                || !ids.insert(&item.id)
        })
    {
        return Err(());
    }
    for item in &inbox.items {
        crate::gmail_message_preview::message_preview(
            crate::gmail_message_preview::MessagePreview {
                sender: item.sender.as_deref(),
                subject: item.subject.as_deref(),
                received_at: item.received_at,
                snippet: None,
                unread: item.unread,
            },
        )
        .map_err(|_| ())?;
    }
    let encoded = zeroize::Zeroizing::new(serde_json::to_vec(inbox).map_err(|_| ())?);
    Ok(serde_json::json!({"count":inbox.items.len(),"more":inbox.more,"sha256":crate::library::digest(&encoded)}).to_string())
}
impl InboxSnapshot {
    fn valid(&self, store: &crate::storage::Store, bot: i64, chat: i64) -> bool {
        let grant = &self.review.grant;
        self.chat==chat&&grant.owner==bot&&grant.active&&self.review.capability=="gmail.inbox-metadata.read"
        &&store.connection().query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",rusqlite::params![chat,bot],|r|r.get::<_,bool>(0)).unwrap_or(false)
        &&store.connector_grants(bot).is_ok_and(|v|v.contains(grant))
        &&c::read_blocked(store.connection(),grant).is_ok_and(|v|!v)
        &&c::refresh_state(store.connection(),grant).is_ok_and(|v|!v.blocked())
        &&serde_json::to_string(&self.review).is_ok_and(|raw|store.connection().query_row("SELECT EXISTS(SELECT 1 FROM connector_read_reviews WHERE id=? AND bot_id=? AND grant_id=? AND preview=? AND status='completed')",rusqlite::params![self.id,bot,grant.id,raw],|r|r.get::<_,bool>(0)).unwrap_or(false))
        &&inbox_receipt(&self.inbox).is_ok_and(|raw|store.connector_read_result(bot,self.id).is_ok_and(|v|v.status=="completed"&&v.public_projection.as_ref()==Some(&raw)))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Unreviewed,
    ReviewLater,
    DraftNeeded,
}
impl Mark {
    fn label(self) -> &'static str {
        match self {
            Self::Unreviewed => "No local mark",
            Self::ReviewLater => "Review later",
            Self::DraftNeeded => "Draft needed (not created)",
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
struct Triage {
    read: i64,
    receipt: String,
    marks: Vec<Mark>,
}
impl Triage {
    fn new(v: &InboxSnapshot) -> Result<Self, ()> {
        Ok(Self {
            read: v.id,
            receipt: inbox_receipt(&v.inbox)?,
            marks: vec![Mark::Unreviewed; v.inbox.items.len()],
        })
    }
    fn matches(&self, v: &InboxSnapshot) -> bool {
        self.read == v.id
            && self.marks.len() == v.inbox.items.len()
            && inbox_receipt(&v.inbox).as_ref() == Ok(&self.receipt)
    }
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
#[cfg(test)]
thread_local! {
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn root() -> Result<PathBuf, ()> {
    #[cfg(test)]
    if let Some(root) = TEST_ROOT.with(|r| r.borrow().clone()) {
        return Ok(root);
    }

    Ok(directories::BaseDirs::new()
        .ok_or(())?
        .config_dir()
        .join("tara"))
}
pub(crate) fn vault() -> Result<PathBuf, ()> {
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
struct Adoption {
    owner: i64,
    revision: String,
}
fn adoption_preview(source: &std::path::Path, owner: i64) -> Result<Adoption, ()> {
    if owner < 0 {
        return Err(());
    }
    let _lock = g::grant_lock(source)?;
    let revision = g::standalone_revision(source)?;
    let session = g::Session::load(source)?;
    if !session.authorized() {
        return Err(());
    }
    Ok(Adoption { owner, revision })
}
fn adopt_standalone(
    store: &mut crate::storage::Store,
    source: &std::path::Path,
    review: &Adoption,
    owner: i64,
) -> Result<c::Grant, ()> {
    if review.owner != owner {
        return Err(());
    }
    let _lock = g::grant_lock(source)?;
    if g::standalone_revision(source)? != review.revision {
        return Err(());
    }
    let session = g::Session::load(source)?;
    store
        .intelligence_write(|tx| {
            if crate::dispatch_pause::get(tx)?.paused {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let grant = c::register_gmail(tx, owner, &session)?;
            let destination = source
                .parent()
                .ok_or(rusqlite::Error::InvalidQuery)?
                .join(format!("gmail-{}-{}.json", grant.owner, grant.binding));
            let _dest_lock =
                g::grant_lock(&destination).map_err(|_| rusqlite::Error::InvalidQuery)?;
            g::move_standalone(&session, source, &destination, &review.revision)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok(grant)
        })
        .map_err(|_| ())
}
impl State {
    pub fn refresh_gmail(&mut self) {
        let owner = self.active_bot_id();
        if let Some(store) = self.store.as_mut() {
            let _ = store.recover_connector_reads(owner);
        }
        self.refresh_calendar_connector();
        if self
            .gmail
            .adoption
            .as_ref()
            .is_some_and(|a| a.owner != owner)
        {
            self.gmail.adoption = None;
        }
        if self
            .gmail
            .review
            .as_ref()
            .is_some_and(|(_, r)| r.grant.owner != owner)
        {
            self.gmail.review = None;
        }
        self.gmail.grants=self.store.as_ref().and_then(|s|s.connector_grants(self.active_bot_id()).ok().map(|v|v.into_iter().filter(|g|s.connector_preview(g.owner,g).is_ok_and(|r|r.capability=="gmail.metadata-profile.read")||(!g.active&&s.connection().query_row("SELECT provider='gmail' FROM connector_authorizations WHERE grant_id=?",[g.id],|r|r.get::<_,bool>(0)).unwrap_or(false))).collect())).unwrap_or_default();
        if self.gmail.inbox.as_ref().is_some_and(|v| {
            self.store
                .as_ref()
                .is_none_or(|store| !v.valid(store, owner, self.current().id))
        }) {
            self.clear_gmail_inbox();
        }
    }
    fn gmail_ready(&mut self) -> bool {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.gmail.busy()
            || self.current().archived
            || self.dispatch_is_paused()
        {
            return false;
        }
        self.checkpoint();
        self.backend_snapshot_ready()
    }
    pub fn review_gmail_adoption(&mut self) {
        if !self.gmail_ready() {
            return;
        }
        self.gmail.review = None;
        self.gmail.inbox = None;
        self.gmail.triage = None;
        self.gmail.adoption = vault()
            .and_then(|v| adoption_preview(&v.join("gmail-profile.json"), self.active_bot_id()))
            .ok();
        self.gmail.notice=if self.gmail.adoption.is_some(){"Existing standalone metadata grant found. Review the one-time move to this agent. No Google request made."}else{"No available standalone grant, or it is busy. Use normal Google consent instead."}.into();
    }
    pub fn approve_gmail_adoption(&mut self) {
        if !self.gmail_ready() {
            return;
        }
        let Some(review) = self.gmail.adoption.take() else {
            return;
        };
        let owner = self.active_bot_id();
        let result = vault().and_then(|v| {
            adopt_standalone(
                self.store.as_mut().ok_or(())?,
                &v.join("gmail-profile.json"),
                &review,
                owner,
            )
        });
        self.gmail.notice=if result.is_ok(){"Standalone grant moved to the selected agent. Separate live profile or inbox review required. Standalone CLI grant no longer available."}else{"Move rejected or outcome uncertain. No automatic retry. Inspect local grant state or use normal Google consent."}.into();
        self.refresh_gmail();
    }
    pub fn authorize_gmail(&mut self) {
        if !self.gmail_ready() {
            return;
        }
        let owner = self.active_bot_id();
        self.gmail.review = None;
        self.gmail.adoption = None;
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
        self.review_gmail_read(grant, false);
    }
    pub fn review_gmail_inbox(&mut self, grant: &c::Grant) {
        self.review_gmail_read(grant, true);
    }
    fn review_gmail_read(&mut self, grant: &c::Grant, inbox: bool) {
        if !self.gmail_ready()
            || grant.owner != self.active_bot_id()
            || !self.gmail.grants.contains(grant)
        {
            return;
        }
        self.gmail.review = None;
        self.gmail.read_chat = None;
        self.gmail.inbox = None;
        self.gmail.triage = None;
        self.gmail.credential_review = None;
        let result = (|| {
            let file = path(grant)?;
            let _lock = g::grant_lock(&file)?;
            let credential =
                g::CredentialReview::inspect(&file, g::GoogleScope::GmailMetadata, &grant.binding)?;
            let store = self.store.as_mut().ok_or(())?;
            let review = if inbox {
                c::preview_gmail_inbox(store.connection(), grant.owner, grant)
            } else {
                store.connector_preview(grant.owner, grant)
            }
            .map_err(|_| ())?;
            if !matches!(
                review.capability.as_str(),
                "gmail.metadata-profile.read" | "gmail.inbox-metadata.read"
            ) {
                return Err(());
            }

            let id = store
                .propose_connector_read(grant.owner, &review)
                .map_err(|_| ())?;
            Ok((id, review, credential))
        })();
        match result {
            Ok((id, r, credential)) => {
                self.gmail.review = Some((id, r));
                self.gmail.read_chat = Some(self.current().id);
                self.gmail.credential_review = Some((id, credential));
            }
            Err(_) => self.gmail.notice = "Read review unavailable or grant revoked.".into(),
        }
    }
    pub fn approve_gmail_profile(&mut self) {
        if !self.gmail_ready() {
            return;
        }
        let Some((id, review)) = self.gmail.review.clone() else {
            return;
        };
        let chat = self.current().id;
        if review.grant.owner != self.active_bot_id()
            || self.gmail.read_chat != Some(chat)
            || self.current().archived
        {
            return;
        }
        let result = (|| -> Result<Pending, ()> {
            let file = path(&review.grant)?;
            let lock = g::grant_lock(&file)?;
            let credential = self
                .gmail
                .credential_review
                .take()
                .filter(|(n, _)| *n == id)
                .ok_or(())?
                .1;
            let session = credential.load_exact(&file)?;
            let renew = credential.renew;
            let claim = self
                .store
                .as_mut()
                .ok_or(())?
                .intelligence_write(|tx| {
                    c::approve(tx, review.grant.owner, id, &review)?;
                    let claim = c::claim_gmail(tx, review.grant.owner, id, &review, &session)?;
                    if renew {
                        c::begin_refresh(tx, review.grant.owner, id, &review, &claim)?;
                    }
                    Ok(claim)
                })
                .map_err(|_| ())?;
            let owner = review.grant.owner;
            let fallback_review = review.clone();
            let fallback_claim = claim.clone();
            match launch("read", owner, self.wake.clone(), move |stop| {
                let _lock = lock;
                let result = (|| {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| ())?;
                    rt.block_on(async{
                        tokio::select!{
                            result=tokio::time::timeout(std::time::Duration::from_secs(25),async{
                                let mut session=session;
                                if renew{
                                    let config=g::Config::load(&root()?.join("google-oauth-client.json"))?;
                                    session.refresh(&config,true).await?;
                                    if stop.load(Ordering::Acquire){return Err(());}
                                    session.save(&file)?;
                                }
                                if stop.load(Ordering::Acquire){return Err(());}
                                if review.capability=="gmail.inbox-metadata.read"{
                                    let inbox=session.read_inbox(true).await?;
                                    let receipt=inbox_receipt(&inbox)?;
                                    Ok(ReadOutcome{receipt,inbox:Some(inbox)})
                                }else{
                                    session.verify_profile(true).await?;
                                    Ok(ReadOutcome{receipt:"{\"profile_verified\":true,\"messages_accessed\":false}".into(),inbox:None})
                                }
                            })=>result.map_err(|_|())?,
                            _=async{while !stop.load(Ordering::Acquire){tokio::time::sleep(std::time::Duration::from_millis(100)).await;}}=>Err(())
                        }
                    })
                })();
                Event::Profile {
                    renewed: renew && result.is_ok(),
                    chat,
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
        self.gmail.inbox = None;
        self.gmail.triage = None;
        self.gmail.read_chat = None;
        match result {
            Ok(p) => {
                self.gmail.pending = Some(p);
                self.gmail.notice="One exact approved Gmail read in progress. No bodies or modification. Stop holds unknown outcome.".into();
            }
            Err(_) => {
                self.gmail.notice =
                    "Read dispatch rejected or unavailable; no automatic retry.".into()
            }
        }
    }
    pub fn review_gmail_revoke(&mut self, grant: &c::Grant, provider: bool) {
        self.gmail.revoke_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.gmail.busy()
            || grant.owner != self.active_bot_id()
        {
            return;
        }
        let result = (|| {
            let file = path(grant)?;
            let _lock = g::grant_lock(&file)?;
            let credential =
                g::CredentialReview::inspect(&file, g::GoogleScope::GmailMetadata, &grant.binding)
                    .ok();
            if provider && credential.is_none() {
                return Err(());
            }
            let r = c::preview_revoke(
                self.store.as_ref().ok_or(())?.connection(),
                grant.owner,
                self.current().id,
                grant,
                crate::runs::unix_now(),
            )
            .map_err(|_| ())?;
            if r.provider != "gmail" {
                return Err(());
            }
            Ok((r, provider, credential))
        })();
        match result {
            Ok(r) => self.gmail.revoke_review = Some(r),
            Err(()) => self.gmail.notice = "Revocation review unavailable.".into(),
        }
    }
    pub fn confirm_gmail_revoke(&mut self) {
        let Some((r, provider, credential)) = self.gmail.revoke_review.take() else {
            return;
        };
        self.revoke_gmail(&r, provider, credential.as_ref());
    }
    fn revoke_gmail(
        &mut self,
        review: &c::RevokeReview,
        provider: bool,
        credential: Option<&g::CredentialReview>,
    ) {
        let grant = &review.grant;
        if review.chat != self.current().id || review.provider != "gmail" {
            return;
        }
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || grant.owner != self.active_bot_id()
            || !self.gmail.grants.contains(grant)
            || !grant.active
            || self.gmail.busy()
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
        let lock = match g::grant_lock(&file) {
            Ok(lock) => lock,
            Err(_) => {
                self.gmail.notice =
                    "Grant is in use or private vault unavailable. No change made.".into();
                return;
            }
        };
        let current =
            g::CredentialReview::inspect(&file, g::GoogleScope::GmailMetadata, &grant.binding).ok();
        if current.as_ref() != credential {
            self.gmail.notice = "Credential changed; review revocation again.".into();
            return;
        }
        let session = if provider {
            match credential.ok_or(()).and_then(|v| v.load_exact(&file)) {
                Ok(v) if v.binding() == grant.binding => Some(v),
                _ => {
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
            .intelligence_write(|tx| {
                c::revoke_reviewed(
                    tx,
                    grant.owner,
                    review.chat,
                    review,
                    crate::runs::unix_now(),
                )
            })
            .is_err()
        {
            self.gmail.notice = "Local revocation rejected: grant changed.".into();
            return;
        }
        self.gmail.review = None;
        self.gmail.inbox = None;
        self.gmail.triage = None;
        if let Some(mut session) = session {
            if self.gmail.busy() {
                let _ = g::Session::delete_local(&file, &grant.binding);
                self.gmail.notice="Local grant revoked. Another operation is pending; provider revocation was not dispatched. Manage Google access normally.".into();
            } else {
                let g = grant.clone();
                match launch("revoke",grant.owner,self.wake.clone(),move|_stop|{let _lock=lock;let result=(||{let rt=tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_|())?;let revoked=rt.block_on(session.revoke(true));let removed=g::Session::delete_local(&file,&g.binding);revoked.and(removed)})();Event::Revoked{grant:g,result}}){Ok(p)=>{self.gmail.pending=Some(p);self.gmail.notice="Locally revoked. Waiting for explicit provider revocation verification.".into();},Err(_)=>self.gmail.notice="Locally revoked; provider revocation unverified. Manage access in your Google Account.".into()}
            }
        } else {
            let removed =
                credential.is_some() && g::Session::delete_local(&file, &grant.binding).is_ok();
            self.gmail.notice=if removed{"Local grant revoked and private token file deleted. Google authorization is unchanged."}else{"Local grant revoked. Token file deletion unverified; inspect the owner-only vault. Google authorization is unchanged."}.into();
        }
        self.refresh_gmail();
    }
    pub(crate) fn stop_gmail_local(&mut self) {
        self.gmail.revoke_review = None;
        self.gmail.credential_review = None;
        if let Some(p) = &self.gmail.pending {
            p.stop.store(true, Ordering::Release);
        }
        self.gmail.review = None;
        self.gmail.read_chat = None;
        self.gmail.inbox = None;
        self.gmail.triage = None;
        self.gmail.adoption = None;
    }
    pub fn clear_gmail_inbox(&mut self) {
        self.gmail.inbox = None;
        self.gmail.triage = None;
        self.gmail.adoption = None;
    }
    fn visible_inbox(&self) -> Option<&InboxSnapshot> {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
        {
            return None;
        }
        self.gmail.inbox.as_ref().filter(|v| {
            self.store
                .as_ref()
                .is_some_and(|store| v.valid(store, self.active_bot_id(), self.current().id))
        })
    }
    fn begin_inbox_triage(&mut self, id: i64) {
        self.gmail.triage = self
            .visible_inbox()
            .filter(|v| v.id == id)
            .and_then(|v| Triage::new(v).ok());
    }
    fn mark_inbox_header(&mut self, id: i64, row: usize, mark: Mark) {
        let valid = self.visible_inbox().is_some_and(|v| {
            v.id == id
                && self
                    .gmail
                    .triage
                    .as_ref()
                    .is_some_and(|t| t.matches(v) && row < t.marks.len())
        });
        if !valid {
            self.gmail.triage = None;
            return;
        }
        self.gmail.triage.as_mut().unwrap().marks[row] = mark;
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
          Some(Event::Profile{review,id,claim,result,renewed,chat})=>{
            let result=if p.stop.load(Ordering::Acquire){Err(())}else{result};
            let durable=result.as_ref().map(|r|r.receipt.clone()).map_err(|_|());
            let finished=self.store.as_mut().is_some_and(|s|s.intelligence_write(|tx|c::finish_with_refresh(tx,review.grant.owner,id,&review,&claim,&durable,renewed)).is_ok()&&s.connector_read_result(review.grant.owner,id).is_ok_and(|r|r.status=="completed"));
            if finished{
                if review.capability=="gmail.inbox-metadata.read"{
                    if self.active_bot_id()==review.grant.owner&&self.section==Some(Section::Connectors)&&self.current().id==chat&&!self.current().archived{
                        self.gmail.triage=None;
                        self.gmail.inbox=result.ok().and_then(|r|r.inbox).map(|inbox|InboxSnapshot{chat,id,review:review.clone(),inbox});
                    }
                    self.gmail.notice="Reviewed inbox metadata received. Only count and digest retained; headers are temporary.".into();
                }else{self.gmail.notice="Gmail profile verified. Address discarded; no messages accessed.".into();}
            }else{self.gmail.inbox=None;self.gmail.triage=None;self.gmail.notice="Read outcome unverified or authority changed. No automatic retry.".into();}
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
      .child(text("Gmail · reviewed metadata access").color(k.c.text_base).font(k.ty.ui_medium))
      .child(text("Official Google consent · gmail.metadata only. Profile or up to five inbox headers require separate review. No message bodies, attachments, search or sending.").color(k.c.text_base).font(k.ty.small).wrap());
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
    if !s.gmail.busy() {
        card = card.child(
            Button::new("Review existing standalone Gmail grant")
                .variant(ButtonVariant::Outline)
                .on_press(State::review_gmail_adoption)
                .build(k)
                .key("gmail-adopt-review"),
        );
        if let Some(a) = s
            .gmail
            .adoption
            .as_ref()
            .filter(|a| a.owner == s.active_bot_id())
        {
            card=card.child(text(format!("Move existing metadata-only grant to agent #{}? This removes standalone CLI use. No new scope or mailbox request. Verify separately after moving.",a.owner)).font(k.ty.small).wrap_anywhere())
                .child(Button::new("Approve one-time local grant move").on_press(State::approve_gmail_adoption).build(k).key("gmail-adopt-approve"))
                .child(Button::new("Cancel grant move").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.gmail.adoption=None).build(k));
        }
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
                    "registered local grant; verify before use"
                } else {
                    "locally revoked"
                }
            ))
            .color(k.c.text_base)
            .wrap(),
        );
        if grant.active {
            let state = s
                .store
                .as_ref()
                .and_then(|store| c::refresh_state(store.connection(), grant).ok());
            let blocked = state.is_none_or(c::RefreshState::blocked)
                || s.store
                    .as_ref()
                    .is_none_or(|store| c::read_blocked(store.connection(), grant).unwrap_or(true));
            card = card.child(
                text(
                    state
                        .map(c::RefreshState::label)
                        .unwrap_or("Credential recovery status unavailable; reads blocked."),
                )
                .font(k.ty.small)
                .wrap_anywhere(),
            );
            let g = grant.clone();
            card = card.child(
                Button::new("Review read-only profile verification")
                    .disabled(s.gmail.busy() || blocked)
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_gmail_profile(&g))
                    .build(k)
                    .key(format!("gmail-review-{}", grant.id)),
            );
            let g = grant.clone();
            card = card.child(
                Button::new("Review first five inbox headers")
                    .disabled(s.gmail.busy() || blocked)
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_gmail_inbox(&g))
                    .build(k)
                    .key(format!("gmail-inbox-review-{}", grant.id)),
            );
            for provider in [false, true] {
                let g = grant.clone();
                card = card.child(
                    Button::new(if provider {
                        "Review Google grant revocation"
                    } else {
                        "Review local grant revocation"
                    })
                    .disabled(s.gmail.busy())
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| s.review_gmail_revoke(&g, provider))
                    .build(k)
                    .key(format!("gmail-revoke-{}-{provider}", grant.id)),
                );
            }
        }
    }
    if let Some((r, provider, credential)) = s
        .gmail
        .revoke_review
        .as_ref()
        .filter(|(r, _, _)| r.grant.owner == s.active_bot_id() && r.chat == s.current().id)
    {
        card=card.child(text(format!("Review grant #{} r{} · {}. {}. {}. Queued reads cancelled; completed history retained.",r.grant.id,r.grant.revision,r.scope,if *provider{"Explicit Google provider revocation requested"}else{"Local revocation only; Google access unchanged"},if credential.is_some(){"Matching private credential will be removed"}else{"Private credential unavailable; no file deletion claim"})).font(k.ty.small).wrap_anywhere())
            .child(Button::new("Confirm reviewed Gmail revocation").on_press(State::confirm_gmail_revoke).build(k).key("gmail-revoke-confirm"))
            .child(Button::new("Keep grant").on_press(|s:&mut State|s.gmail.revoke_review=None).build(k));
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
                text(
                    s.gmail
                        .credential_review
                        .as_ref()
                        .map(|(_, v)| v.label())
                        .unwrap_or("Credential review unavailable; review again."),
                )
                .font(k.ty.small)
                .wrap_anywhere(),
            )
            .child(
                text(format!("{} {}", r.method, r.destination))
                    .color(k.c.text_base)
                    .font(k.ty.small)
                    .wrap(),
            )
            .child(
                Button::new(if r.capability == "gmail.inbox-metadata.read" {
                    "Approve this bounded inbox read"
                } else {
                    "Approve this profile verification"
                })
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
    if let Some(v) = s.visible_inbox() {
        let grant = &v.review.grant;
        let inbox = &v.inbox;
        let id = v.id;
        let triage = s.gmail.triage.as_ref().filter(|t| t.matches(v));
        card=card.child(text(format!("Completed metadata read #{id}. Review only this temporary batch; no bodies, mailbox changes or reply transmission.")).font(k.ty.small).wrap_anywhere());
        card = card.child(
            Button::new("Review local header triage")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.begin_inbox_triage(id))
                .build(k)
                .key("gmail-triage-review"),
        );
        if let Some(t) = triage {
            let unread = inbox
                .items
                .iter()
                .filter(|r| r.unread == Some(true))
                .count();
            let unknown = inbox.items.iter().filter(|r| r.unread.is_none()).count();
            card=card.child(text(format!("{unread} unread · {unknown} read state unknown · {} marked for review · {} marked draft needed. Header metadata is not message meaning or priority. {}",t.marks.iter().filter(|m|**m==Mark::ReviewLater).count(),t.marks.iter().filter(|m|**m==Mark::DraftNeeded).count(),if inbox.more{"More not fetched."}else{"Only returned headers assessed."})).font(k.ty.small).wrap_anywhere());
        }
        let rows = inbox
            .items
            .iter()
            .map(|v| crate::gmail_message_preview::MessagePreview {
                sender: v.sender.as_deref(),
                subject: v.subject.as_deref(),
                received_at: v.received_at,
                snippet: None,
                unread: v.unread,
            })
            .collect::<Vec<_>>();
        if crate::gmail_inbox_batch_preview::inbox_batch(
            s.active_bot_id(),
            grant.owner,
            &rows,
            if inbox.more {
                crate::gmail_inbox_batch_preview::Remainder::MoreNotFetched
            } else {
                crate::gmail_inbox_batch_preview::Remainder::NoneReported
            },
        )
        .is_err()
        {
            return card.child(text("Inbox projection rejected."));
        }
        card = card.child(
            text(format!(
                "{} inbox header(s) · grant #{}{}",
                inbox.items.len(),
                grant.id,
                if inbox.more {
                    " · more not fetched"
                } else {
                    ""
                }
            ))
            .font(k.ty.ui_medium)
            .wrap_anywhere(),
        );
        for (row, item) in inbox.items.iter().enumerate() {
            card = card
                .child(
                    text(format!(
                        "{} · {}",
                        match item.unread {
                            Some(true) => "Unread",
                            Some(false) => "Read",
                            None => "Read state unknown",
                        },
                        item.received_at
                            .map_or("Time unavailable".into(), |t| format!("UTC epoch {t}"))
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                )
                .child(
                    text(item.sender.as_deref().unwrap_or("Sender not supplied"))
                        .font(k.ty.small)
                        .wrap_anywhere(),
                )
                .child(
                    text(item.subject.as_deref().unwrap_or("Subject not supplied"))
                        .font(k.ty.ui)
                        .wrap_anywhere(),
                );
            if let Some(t) = triage {
                card = card.child(text(t.marks[row].label()).font(k.ty.small));
                for mark in [Mark::ReviewLater, Mark::DraftNeeded, Mark::Unreviewed] {
                    card = card.child(
                        Button::new(mark.label())
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.mark_inbox_header(id, row, mark))
                            .build(k)
                            .key(format!("gmail-triage-{row}-{mark:?}")),
                    );
                }
            }
        }
        card = card.child(
            Button::new("Clear temporary inbox headers")
                .variant(ButtonVariant::Ghost)
                .on_press(State::clear_gmail_inbox)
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
    fn standalone_grant_moves_once_only_after_exact_owner_revision_review() {
        use std::os::unix::fs::DirBuilderExt;
        let root = std::env::temp_dir().join(format!(
            "tara-grant-move-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let source = root.join("gmail-profile.json");
        let db = root.join("workspace.sqlite3");
        let state = State::from_store(crate::storage::Store::open(&db).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let a = g::Session::synthetic();
        a.save(&source).unwrap();
        let old = adoption_preview(&source, 0).unwrap();
        assert!(adopt_standalone(&mut store, &source, &old, 1).is_err());
        g::Session::synthetic().save(&source).unwrap();
        assert!(adopt_standalone(&mut store, &source, &old, 0).is_err());
        let current = adoption_preview(&source, 0).unwrap();
        let grant = adopt_standalone(&mut store, &source, &current, 0).unwrap();
        assert!(!source.exists());
        assert_eq!(
            g::Session::load(&root.join(format!("gmail-0-{}.json", grant.binding)))
                .unwrap()
                .binding(),
            grant.binding
        );
        assert!(adopt_standalone(&mut store, &source, &current, 0).is_err());
        assert_eq!(store.connector_grants(0).unwrap().len(), 1);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn header_triage_exact_completed_batch_and_scope() {
        let path = std::env::temp_dir().join(format!(
            "tara-header-triage-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let session = g::Session::synthetic();
        let store = s.store.as_mut().unwrap();
        let grant = store
            .intelligence_write(|tx| c::register_gmail(tx, bot, &session))
            .unwrap();
        let review = c::preview_gmail_inbox(store.connection(), bot, &grant).unwrap();
        let id = store.propose_connector_read(bot, &review).unwrap();
        let inbox = g::InboxPreview {
            items: vec![
                g::InboxItem {
                    id: "synthetic-a".into(),
                    sender: Some("Example <sender@example.test>".into()),
                    subject: Some("Synthetic header".into()),
                    received_at: Some(1),
                    unread: Some(true),
                },
                g::InboxItem {
                    id: "synthetic-b".into(),
                    sender: None,
                    subject: None,
                    received_at: None,
                    unread: None,
                },
            ],
            more: true,
        };
        let v = InboxSnapshot {
            chat,
            id,
            review: review.clone(),
            inbox,
        };
        assert!(!v.valid(store, bot, chat));
        let claim = store
            .intelligence_write(|tx| {
                c::approve(tx, bot, id, &review)?;
                c::claim_gmail(tx, bot, id, &review, &session)
            })
            .unwrap();
        let receipt = inbox_receipt(&v.inbox).unwrap();
        store
            .intelligence_write(|tx| c::finish(tx, bot, id, &review, &claim, &Ok(receipt.clone())))
            .unwrap();
        assert!(v.valid(store, bot, chat));
        assert!(!v.valid(store, bot + 1, chat));
        assert!(!v.valid(store, bot, chat + 1));
        assert!(!receipt.contains("Synthetic header") && !receipt.contains("example.test"));
        s.open_connectors();
        s.gmail.inbox = Some(v);
        s.begin_inbox_triage(id + 1);
        assert!(s.gmail.triage.is_none());
        s.begin_inbox_triage(id);
        assert_eq!(
            s.gmail.triage.as_ref().unwrap().marks,
            vec![Mark::Unreviewed; 2]
        );
        s.mark_inbox_header(id, 0, Mark::DraftNeeded);
        s.mark_inbox_header(id, 1, Mark::ReviewLater);
        assert_eq!(
            s.gmail.triage.as_ref().unwrap().marks,
            vec![Mark::DraftNeeded, Mark::ReviewLater]
        );
        s.gmail.inbox.as_mut().unwrap().inbox.items[0].subject = Some("Changed".into());
        s.mark_inbox_header(id, 0, Mark::Unreviewed);
        assert!(s.gmail.triage.is_none());
        assert!(s.visible_inbox().is_none());
        s.gmail.inbox.as_mut().unwrap().inbox.items[0].subject = Some("Synthetic header".into());
        s.begin_inbox_triage(id);
        assert!(s.gmail.triage.is_some());
        let store = s.store.as_mut().unwrap();
        let inv = c::inventory(store.connection(), bot, &grant).unwrap();
        store
            .intelligence_write(|tx| c::toggle_read_restriction(tx, bot, chat, &inv))
            .unwrap();
        s.mark_inbox_header(id, 0, Mark::ReviewLater);
        assert!(s.gmail.triage.is_none());
        assert!(s.visible_inbox().is_none());
        s.show_chat();
        assert!(s.gmail.inbox.is_none());
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .schedules()
                .unwrap()
                .valid
                .is_empty()
        );
        drop(s);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        s.open_connectors();
        assert!(s.gmail.inbox.is_none() && s.gmail.triage.is_none());
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .connector_read_result(bot, id)
                .unwrap()
                .public_projection,
            Some(receipt)
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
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
        // The production review now requires a matching local credential.
        // Supply an isolated synthetic vault; never touch the real config.
        use std::os::unix::fs::DirBuilderExt;
        let root = file.with_extension("private");
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.clone()));
        session.save(&path(&grant).unwrap()).unwrap();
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
        // The separate inbox button proposes a distinct bounded read; it never
        // launches a request until the owner explicitly approves that preview.
        let key = format!("gmail-inbox-review-{}", grant.id);
        let (x, y) = r.find(&key).unwrap();
        r.pointer_move(x, y);
        r.pointer_down(x, y);
        r.pointer_up(x, y);
        r.frame(0.);
        let (id, review) = r.state.gmail.review.as_ref().unwrap();
        assert_eq!(review.capability, "gmail.inbox-metadata.read");
        assert!(!r.state.gmail.busy());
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
        TEST_ROOT.with(|r| *r.borrow_mut() = None);
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_file(file).unwrap();
    }
}
