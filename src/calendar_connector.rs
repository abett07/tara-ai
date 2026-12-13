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
        chat: i64,
        plan: Plan,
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
    page: Option<Snapshot>,
    analysis: Option<crate::calendar_read_plan::Analysis>,
    agenda_selection: std::collections::BTreeSet<usize>,
    agenda_review: Option<AgendaReview>,
    agenda_receipt: Option<(i64, i64, usize)>,
    pending: Option<Pending>,
    pub notice: String,
}
struct Snapshot {
    chat: i64,
    id: i64,
    review: Review,
    plan: Plan,
    page: Page,
}
impl Snapshot {
    fn valid(&self, store: &crate::storage::Store, bot: i64, chat: i64) -> bool {
        self.valid_connection(store.connection(), bot, chat)
    }
    fn valid_connection(&self, db: &rusqlite::Connection, bot: i64, chat: i64) -> bool {
        self.chat == chat && self.plan.owner == bot
        && self.review.grant.owner == bot && self.review.grant.active
        && crate::runs::owner_exists(db, bot, chat).unwrap_or(false)
        && db.query_row("SELECT NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)", [chat], |r| r.get::<_,bool>(0)).unwrap_or(false)
        && crate::calendar_read_plan::analyze(&self.plan, &self.page).is_ok()
        && c::preview_calendar(db, bot, &self.review.grant, &self.plan.from, &self.plan.until).is_ok_and(|r| r == self.review)
        && c::read_blocked(db, &self.review.grant).is_ok_and(|blocked| !blocked)
        && c::refresh_state(db, &self.review.grant).is_ok_and(|v| !v.blocked())
        && serde_json::to_string(&self.review).is_ok_and(|raw| receipt(&self.page).is_ok_and(|result|
            db.query_row("SELECT EXISTS(SELECT 1 FROM connector_read_reviews WHERE id=? AND bot_id=? AND grant_id=? AND preview=? AND status='completed' AND result=? AND pause_revision=?)",
                rusqlite::params![self.id,bot,self.review.grant.id,raw,result,self.plan.pause_revision], |r|r.get::<_,bool>(0)).unwrap_or(false)))
    }
}
/// Lead integration hook: register this migration and table readiness with Store.
/// No runtime migration or provider access occurs in the agenda commands.
pub fn migrate(db: &rusqlite::Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS local_calendar_agenda_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,read_id INTEGER NOT NULL,grant_id INTEGER NOT NULL,grant_revision INTEGER NOT NULL,source_digest TEXT NOT NULL CHECK(length(source_digest)=64),content_digest TEXT NOT NULL CHECK(length(content_digest)=64),selected_indexes TEXT NOT NULL,all_projected INTEGER NOT NULL CHECK(all_projected IN(0,1)),row_count INTEGER NOT NULL CHECK(row_count BETWEEN 0 AND 20),nonce TEXT NOT NULL UNIQUE,created INTEGER NOT NULL);")
}
#[derive(Clone)]
struct AgendaReview {
    bot: i64,
    chat: i64,
    read: i64,
    grant: Grant,
    plan: Plan,
    source: String,
    indexes: Vec<usize>,
    all: bool,
    nonce: String,
    created: u64,
    pause: i64,
    content: crate::structured_store::Content,
}
fn agenda_preview(
    db: &rusqlite::Connection,
    v: &Snapshot,
    bot: i64,
    chat: i64,
    indexes: Vec<usize>,
    all: bool,
    now: u64,
) -> rusqlite::Result<AgendaReview> {
    let invalid = || rusqlite::Error::InvalidQuery;
    let pause = crate::dispatch_pause::get(db)?;
    if pause.paused || !v.valid_connection(db, bot, chat) {
        return Err(invalid());
    }
    // Fail closed until the lead registers the additive migration.
    db.prepare("SELECT artifact_id,bot_id,chat_id,read_id,grant_id,grant_revision,source_digest,content_digest,selected_indexes,all_projected,row_count,nonce,created FROM local_calendar_agenda_receipts LIMIT 0")?;
    Ok(AgendaReview {
        bot,
        chat,
        read: v.id,
        grant: v.review.grant.clone(),
        plan: v.plan.clone(),
        source: receipt(&v.page).map_err(|_| invalid())?,
        content: crate::calendar_read_plan::agenda_document(&v.plan, &v.page, &indexes, all)
            .map_err(|_| invalid())?,
        indexes,
        all,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        created: now,
        pause: pause.revision,
    })
}
fn save_agenda(
    tx: &rusqlite::Transaction<'_>,
    v: &Snapshot,
    r: &AgendaReview,
    bot: i64,
    chat: i64,
    now: u64,
) -> rusqlite::Result<i64> {
    let invalid = || rusqlite::Error::InvalidQuery;
    if r.bot != bot
        || r.chat != chat
        || now < r.created
        || now - r.created >= 300
        || r.nonce.len() != 32
        || !r
            .nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || r.read != v.id
        || r.grant != v.review.grant
        || r.plan != v.plan
    {
        return Err(invalid());
    }
    let current = agenda_preview(tx, v, bot, chat, r.indexes.clone(), r.all, now)?;
    if current.source != r.source || current.content != r.content || current.pause != r.pause {
        return Err(invalid());
    }
    crate::structured_store::save(tx, bot, chat, None, &r.content)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO local_calendar_agenda_receipts VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
        rusqlite::params![
            id,
            bot,
            chat,
            r.read,
            r.grant.id,
            r.grant.revision,
            page_digest(&v.page).map_err(|_| invalid())?,
            crate::library::digest(r.content.encode().as_bytes()),
            serde_json::to_string(&r.indexes).map_err(|_| invalid())?,
            r.all,
            if r.all {
                v.page.items.len()
            } else {
                r.indexes.len()
            },
            r.nonce,
            now
        ],
    )?;
    Ok(id)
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
        self.clear_page();
    }
    pub fn clear_page(&mut self) {
        self.page = None;
        self.analysis = None;
        self.agenda_selection.clear();
        self.agenda_review = None;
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
fn page_digest(page: &Page) -> Result<String, ()> {
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(page).map_err(|_| ())?);
    Ok(crate::library::digest(&bytes))
}
fn receipt(page: &Page) -> Result<String, ()> {
    Ok(serde_json::json!({"count":page.items.len(),"more":page.next_page_token.is_some(),"sha256":page_digest(page)?}).to_string())
}
impl State {
    pub fn preview_calendar_agenda(&mut self, all: bool) {
        self.calendar_read.connector.agenda_review = None;
        if self.section != Some(Section::Connectors)
            || self.current().archived
            || !self.live_allowed()
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let panel = &self.calendar_read.connector;
        let result = self
            .store
            .as_ref()
            .zip(panel.page.as_ref())
            .ok_or(rusqlite::Error::InvalidQuery)
            .and_then(|(store, page)| {
                agenda_preview(
                    store.connection(),
                    page,
                    self.active_bot_id(),
                    self.current().id,
                    if all {
                        vec![]
                    } else {
                        panel.agenda_selection.iter().copied().collect()
                    },
                    all,
                    crate::runs::unix_now(),
                )
            });
        match result {
            Ok(review) => { self.calendar_read.connector.agenda_review = Some(review); self.calendar_read.connector.notice = "Local agenda preview ready. Review exact content, then confirm a separate editable document.".into(); }
            Err(_) => self.calendar_read.connector.notice = "Agenda preview unavailable: select rows explicitly; source, scope, eligibility or migration may have changed.".into(),
        }
    }
    pub fn confirm_calendar_agenda(&mut self, nonce: &str) {
        if self
            .calendar_read
            .connector
            .agenda_review
            .as_ref()
            .map(|r| r.nonce.as_str())
            != Some(nonce)
        {
            return;
        }
        let Some(review) = self.calendar_read.connector.agenda_review.take() else {
            return;
        };
        if self.section != Some(Section::Connectors)
            || self.current().archived
            || !self.live_allowed()
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        if !review.all
            && self
                .calendar_read
                .connector
                .agenda_selection
                .iter()
                .copied()
                .collect::<Vec<_>>()
                != review.indexes
        {
            return;
        }
        let result = self
            .store
            .as_mut()
            .zip(self.calendar_read.connector.page.as_ref())
            .ok_or(rusqlite::Error::InvalidQuery)
            .and_then(|(store, page)| {
                store.intelligence_write(|tx| {
                    save_agenda(tx, page, &review, bot, chat, crate::runs::unix_now())
                })
            });
        match result {
            Ok(id) => {
                let count = if review.all { self.calendar_read.connector.page.as_ref().map_or(0, |v| v.page.items.len()) } else { review.indexes.len() };
                self.calendar_read.connector.agenda_receipt = Some((bot, id, count));
                self.calendar_read.connector.agenda_selection.clear();
                self.refresh_tables();
                self.calendar_read.connector.notice = "Historical local agenda saved as an editable structured document in Spaces. No provider synchronization.".into();
            }
            Err(_) => self.calendar_read.connector.notice = "Agenda save rejected: changed source, scope, restriction, quarantine, expired review or capacity. Preview again.".into(),
        }
    }
    pub fn analyze_calendar_page(&mut self, id: i64) {
        self.calendar_read.connector.analysis = None;
        if self.section != Some(Section::Connectors)
            || self.current().archived
            || !self.live_allowed()
        {
            return;
        }
        let Some(v) = self.calendar_read.connector.page.as_ref() else {
            return;
        };
        if v.id != id
            || self
                .store
                .as_ref()
                .is_none_or(|s| !v.valid(s, self.active_bot_id(), self.current().id))
        {
            self.calendar_read.connector.notice =
                "Calendar snapshot changed; no conflict analysis performed.".into();
            return;
        }
        self.calendar_read.connector.analysis =
            crate::calendar_read_plan::analyze(&v.plan, &v.page).ok();
    }
    pub fn refresh_calendar_connector(&mut self) {
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let panel = &mut self.calendar_read.connector;
        if panel.pending.as_ref().is_some_and(|p| p.owner != owner) {
            panel.stop();
        }
        panel.grants=self.store.as_ref().and_then(|s|s.connector_grants(owner).ok().map(|v|v.into_iter().filter(|g|s.connection().query_row("SELECT provider='calendar' AND scope=? FROM connector_authorizations WHERE grant_id=?",rusqlite::params![crate::calendar_read_plan::SCOPE,g.id],|r|r.get::<_,bool>(0)).unwrap_or(false)).collect())).unwrap_or_default();
        if panel
            .page
            .as_ref()
            .is_some_and(|v| self.store.as_ref().is_none_or(|s| !v.valid(s, owner, chat)))
        {
            panel.clear_page();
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
        self.calendar_read.connector.clear_page();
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
        let chat = self.current().id;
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
                    chat,
                    plan,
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
        self.calendar_read.connector.agenda_review = None;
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
                chat,
                plan,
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
                self.calendar_read.connector.clear_page();
                self.calendar_read.connector.page = if finished
                    && allowed
                    && chat == self.current().id
                    && self.calendar_read.preview.as_ref() == Some(&plan)
                {
                    result.ok().map(|page| Snapshot {
                        review,
                        id,
                        chat,
                        plan,
                        page,
                    })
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
        let blocked = state.is_none_or(c::RefreshState::blocked)
            || s.store
                .as_ref()
                .is_none_or(|store| c::read_blocked(store.connection(), g).unwrap_or(true));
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
    if let Some(snapshot) = panel.page.as_ref().filter(|v| {
        s.store
            .as_ref()
            .is_some_and(|store| v.valid(store, s.active_bot_id(), s.current().id))
    }) {
        let g = &snapshot.review.grant;
        let page = &snapshot.page;
        let id = snapshot.id;
        out = out.child(
            text(format!(
                "Completed read #{} · reviewed UTC window {} to {} (exclusive)",
                id, snapshot.plan.from, snapshot.plan.until
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );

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
        for (i, e) in page.items.iter().enumerate() {
            let chosen = panel.agenda_selection.contains(&i);
            out = out.child(
                Button::new(format!(
                    "{} row #{} for local agenda",
                    if chosen { "Deselect" } else { "Select" },
                    i + 1
                ))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| {
                    let p = &mut s.calendar_read.connector;
                    p.agenda_review = None;
                    if p.page.as_ref().is_some_and(|v| v.id == id) {
                        if !p.agenda_selection.remove(&i) {
                            p.agenda_selection.insert(i);
                        }
                    }
                })
                .build(k)
                .key(format!("calendar-agenda-select-{i}")),
            );
            out = out
                .child(
                    text(format!(
                        "#{} · {} · {}",
                        i + 1,
                        e.summary.as_deref().unwrap_or("Title unavailable"),
                        e.status.as_deref().unwrap_or("status unavailable")
                    ))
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
            Button::new("Review possible overlaps in this returned window")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.analyze_calendar_page(id))
                .build(k)
                .key("calendar-conflict-review"),
        );
        if let Some(a) = &panel.analysis {
            out=out.child(text(format!("Local advisory: {} overlapping pairs · {} mixed timed/all-day pairs unassessed. {}. Not a free/busy result; event transparency not retrieved.",a.pairs.len(),a.mixed_unassessed,if a.more{"Partial page, more events not fetched"}else{"Only this returned page analyzed"})).font(k.ty.small).wrap_anywhere());
            for pair in a.pairs.iter().take(20) {
                out = out.child(
                    text(format!(
                        "#{} and #{} · {}{}",
                        pair.first + 1,
                        pair.second + 1,
                        match pair.kind {
                            crate::calendar_read_plan::OverlapKind::Timed =>
                                "timed overlap inside UTC window",
                            crate::calendar_read_plan::OverlapKind::CivilDates =>
                                "civil-date overlap (all-day timezone not inferred)",
                        },
                        if pair.tentative {
                            " · tentative or unconfirmed"
                        } else {
                            ""
                        }
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                );
            }
            if a.pairs.len() > 20 {
                out = out.child(
                    text(format!("{} further pairs not shown.", a.pairs.len() - 20))
                        .font(k.ty.small),
                );
            }
            out=out.child(text("Temporary local conflict notes. A separate agenda confirmation can save selected rows and their advisory notes as a historical document.").font(k.ty.small).wrap_anywhere());
        }
        out = out.child(text("Local agenda: nothing selected by default. Preview selected rows or explicitly all projected rows; confirmation makes a historical editable copy only.").font(k.ty.small).wrap_anywhere())
            .child(Button::new("Preview local agenda from selected rows").variant(ButtonVariant::Outline).on_press(|s: &mut State| s.preview_calendar_agenda(false)).build(k).key("calendar-agenda-preview-selected"))
            .child(Button::new("Preview local agenda from ALL projected rows").variant(ButtonVariant::Outline).on_press(|s: &mut State| s.preview_calendar_agenda(true)).build(k).key("calendar-agenda-preview-all"));
        if let Some(r) = &panel.agenda_review {
            let nonce = r.nonce.clone();
            out = out.child(
                text(format!(
                    "Exact local document preview · expires five minutes after review\n{}",
                    r.content.title()
                ))
                .font(k.ty.ui)
                .wrap_anywhere(),
            );
            if let crate::structured_store::Content::Document(d) = &r.content {
                for block in &d.blocks {
                    out = out.child(text(&block.text).font(k.ty.small).wrap_anywhere());
                }
            }
            out = out
                .child(
                    Button::new("Confirm reviewed local agenda copy")
                        .on_press(move |s: &mut State| s.confirm_calendar_agenda(&nonce))
                        .build(k)
                        .key("calendar-agenda-confirm"),
                )
                .child(
                    Button::new("Cancel local agenda preview")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.calendar_read.connector.agenda_review = None)
                        .build(k),
                );
        }
        out = out.child(
            Button::new("Clear temporary Calendar metadata")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.calendar_read.connector.clear_page())
                .build(k),
        );
    }
    if let Some((_, id, count)) = panel
        .agenda_receipt
        .filter(|(bot, _, _)| *bot == s.active_bot_id())
    {
        out = out.child(text(format!("Local historical agenda receipt · document #{id} · {count} rows. Editable in Spaces; no provider synchronization.")).font(k.ty.small).wrap_anywhere());
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    // Entirely synthetic completed receipt and page: no credential file, config,
    // real account, network or provider read is used by these fixtures.
    fn agenda_fixture(register_migration: bool) -> (State, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "tara-agenda-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let session = g::Session::synthetic_calendar();
        let store = s.store.as_mut().unwrap();
        if register_migration {
            store.intelligence_write(|tx| migrate(tx)).unwrap();
        } else {
            // Brand-new synthetic workspace only; model the missing integration hook.
            store
                .intelligence_write(|tx| {
                    tx.execute_batch("DROP TABLE IF EXISTS local_calendar_agenda_receipts")
                })
                .unwrap();
        }
        let grant = store
            .intelligence_write(|tx| c::register_calendar(tx, bot, &session))
            .unwrap();
        let review =
            c::preview_calendar(store.connection(), bot, &grant, "2027-01-01", "2027-01-03")
                .unwrap();
        let plan = crate::calendar_read_plan::prepare(
            bot,
            "2027-01-01",
            "2027-01-03",
            store.dispatch_pause().unwrap().revision,
            crate::runs::unix_now(),
        )
        .unwrap();
        let page = crate::calendar_read_plan::project_response(&plan, br#"{"nextPageToken":"PRIVATE_TOKEN","items":[{"id":"PRIVATE_ID_A","summary":"First synthetic event","status":"confirmed","start":{"dateTime":"2027-01-01T10:00:00Z"},"end":{"dateTime":"2027-01-01T11:00:00Z"}},{"id":"PRIVATE_ID_B","summary":"Second synthetic event","start":{"date":"2027-01-02"},"end":{"date":"2027-01-03"}}]}"#).unwrap();
        let id = store.propose_connector_read(bot, &review).unwrap();
        let claim = store
            .intelligence_write(|tx| {
                c::approve(tx, bot, id, &review)?;
                c::claim_calendar(tx, bot, id, &review, &session)
            })
            .unwrap();
        let result = receipt(&page).unwrap();
        store
            .intelligence_write(|tx| c::finish(tx, bot, id, &review, &claim, &Ok(result)))
            .unwrap();
        s.open_connectors();
        s.calendar_read.connector.page = Some(Snapshot {
            chat,
            id,
            review,
            plan,
            page,
        });
        (s, path)
    }
    fn reject_agenda_save(s: &mut State, r: &AgendaReview, now: u64) {
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        let page = s.calendar_read.connector.page.as_ref().unwrap();
        assert!(
            store
                .intelligence_write(|tx| save_agenda(tx, page, r, bot, chat, now))
                .is_err()
        );
        assert!(store.structured_artifacts(bot).unwrap().is_empty());
        assert_eq!(
            store
                .connection()
                .query_row(
                    "SELECT count(*) FROM local_calendar_agenda_receipts",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
    }
    #[test]
    fn agenda_selected_exact_atomic_save_one_use_reopen_and_edit() {
        let (mut s, path) = agenda_fixture(true);
        let bot = s.active_bot_id();
        let chat = s.current().id;
        assert!(s.calendar_read.connector.agenda_selection.is_empty());
        s.preview_calendar_agenda(false);
        assert!(s.calendar_read.connector.agenda_review.is_none());
        s.calendar_read.connector.agenda_selection.insert(1);
        s.preview_calendar_agenda(false);
        let r = s.calendar_read.connector.agenda_review.clone().unwrap();
        let encoded = r.content.encode();
        assert!(encoded.contains("Second synthetic event"));
        assert!(!encoded.contains("First synthetic event"));
        assert!(!encoded.contains("PRIVATE_"));
        let nonce = s
            .calendar_read
            .connector
            .agenda_review
            .as_ref()
            .map(|r| r.nonce.clone())
            .unwrap_or_default();
        s.confirm_calendar_agenda(&nonce);
        assert!(s.calendar_read.connector.agenda_review.is_none());
        let nonce = s
            .calendar_read
            .connector
            .agenda_review
            .as_ref()
            .map(|r| r.nonce.clone())
            .unwrap_or_default();
        s.confirm_calendar_agenda(&nonce);
        let records = s.store.as_ref().unwrap().structured_artifacts(bot).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].content, r.content);
        // Replay with the original nonce fails and rolls back the tentative new document.
        let store = s.store.as_mut().unwrap();
        let page = s.calendar_read.connector.page.as_ref().unwrap();
        assert!(
            store
                .intelligence_write(|tx| save_agenda(tx, page, &r, bot, chat, r.created))
                .is_err()
        );
        assert_eq!(store.structured_artifacts(bot).unwrap(), records);
        let expected = (
            records[0].id,
            r.read,
            r.grant.revision,
            page_digest(&s.calendar_read.connector.page.as_ref().unwrap().page).unwrap(),
            crate::library::digest(encoded.as_bytes()),
            "[1]".to_string(),
            0i64,
            1i64,
            r.nonce.clone(),
        );
        drop(s);
        let mut reopened = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = reopened.store.as_mut().unwrap();
        assert_eq!(store.structured_artifacts(bot).unwrap(), records);
        let actual: (i64, i64, i64, String, String, String, i64, i64, String) = store.connection().query_row("SELECT artifact_id,read_id,grant_revision,source_digest,content_digest,selected_indexes,all_projected,row_count,nonce FROM local_calendar_agenda_receipts WHERE bot_id=? AND chat_id=?", rusqlite::params![bot,chat], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?,row.get(6)?,row.get(7)?,row.get(8)?))).unwrap();
        assert_eq!(expected, actual);
        let mut edited = records[0].content.clone();
        if let crate::structured_store::Content::Document(d) = &mut edited {
            d.title = "Locally edited agenda".into();
        }
        store
            .save_structured(bot, chat, Some(&records[0]), &edited)
            .unwrap();
        assert_eq!(store.structured_artifacts(bot).unwrap()[0].content, edited);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn agenda_scope_tamper_expiry_restriction_quarantine_and_invalidation() {
        let (mut s, path) = agenda_fixture(true);
        let bot = s.active_bot_id();
        let chat = s.current().id;
        s.preview_calendar_agenda(true);
        let r = s.calendar_read.connector.agenda_review.clone().unwrap();
        reject_agenda_save(&mut s, &r, r.created + 300);
        reject_agenda_save(&mut s, &r, r.created - 1);
        for field in 0..6 {
            let mut tampered = r.clone();
            match field {
                0 => tampered.source.push('x'),
                1 => tampered.indexes.push(20),
                2 => tampered.chat += 1,
                3 => tampered.bot += 1,
                4 => tampered.plan.start += 1,
                _ => tampered.content = crate::structured_store::Content::starter(false),
            }
            reject_agenda_save(&mut s, &tampered, r.created);
        }
        s.calendar_read.connector.page.as_mut().unwrap().page.items[0].summary =
            Some("Tampered".into());
        reject_agenda_save(&mut s, &r, r.created);
        s.calendar_read.connector.page.as_mut().unwrap().page.items[0].summary =
            Some("First synthetic event".into());
        for (column, changed, restored) in [
            ("status", "unknown".to_string(), "completed".to_string()),
            ("result", "tampered receipt".to_string(), r.source.clone()),
            (
                "preview",
                "{}".to_string(),
                serde_json::to_string(&s.calendar_read.connector.page.as_ref().unwrap().review)
                    .unwrap(),
            ),
        ] {
            let sql = format!("UPDATE connector_read_reviews SET {column}=? WHERE id=?");
            s.store
                .as_ref()
                .unwrap()
                .connection()
                .execute(&sql, rusqlite::params![changed, r.read])
                .unwrap();
            reject_agenda_save(&mut s, &r, r.created);
            s.store
                .as_ref()
                .unwrap()
                .connection()
                .execute(&sql, rusqlite::params![restored, r.read])
                .unwrap();
        }
        s.store.as_ref().unwrap().connection().execute("UPDATE connector_authorizations SET scope='synthetic-invalid-scope' WHERE grant_id=?", [r.grant.id]).unwrap();
        reject_agenda_save(&mut s, &r, r.created);
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute(
                "UPDATE connector_authorizations SET scope=? WHERE grant_id=?",
                rusqlite::params![crate::calendar_read_plan::SCOPE, r.grant.id],
            )
            .unwrap();
        let db = s.store.as_ref().unwrap().connection();
        db.execute(
            "INSERT INTO connector_read_restrictions VALUES(?,1)",
            [r.grant.id],
        )
        .unwrap();
        s.preview_calendar_agenda(true);
        assert!(s.calendar_read.connector.agenda_review.is_none());
        reject_agenda_save(&mut s, &r, r.created);
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute(
                "DELETE FROM connector_read_restrictions WHERE grant_id=?",
                [r.grant.id],
            )
            .unwrap();
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute(
                "INSERT INTO connector_refresh_attempts VALUES(?,?,?,?,?,?,'unknown',NULL)",
                rusqlite::params![
                    r.read,
                    r.grant.id,
                    bot,
                    r.grant.revision,
                    r.created,
                    r.created + 300
                ],
            )
            .unwrap();
        s.preview_calendar_agenda(true);
        assert!(s.calendar_read.connector.agenda_review.is_none());
        reject_agenda_save(&mut s, &r, r.created);
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute(
                "DELETE FROM connector_refresh_attempts WHERE read_id=?",
                [r.read],
            )
            .unwrap();
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute("INSERT INTO archived_conversations VALUES(?)", [chat])
            .unwrap();
        reject_agenda_save(&mut s, &r, r.created);
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute("DELETE FROM archived_conversations WHERE chat_id=?", [chat])
            .unwrap();
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute(
                "UPDATE connector_sessions SET revision=revision+1 WHERE id=?",
                [r.grant.id],
            )
            .unwrap();
        reject_agenda_save(&mut s, &r, r.created);
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute(
                "UPDATE connector_sessions SET revision=revision-1 WHERE id=?",
                [r.grant.id],
            )
            .unwrap();
        s.section = None;
        s.preview_calendar_agenda(true);
        assert!(s.calendar_read.connector.agenda_review.is_none());
        s.section = Some(Section::Connectors);
        s.preview_calendar_agenda(true);
        assert!(s.calendar_read.connector.agenda_review.is_some());
        s.calendar_read.connector.clear_page();
        assert!(s.calendar_read.connector.agenda_review.is_none());
        assert!(s.calendar_read.connector.agenda_selection.is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn agenda_empty_partial_page_requires_explicit_all_and_saves_exactly() {
        let (mut s, path) = agenda_fixture(true);
        let bot = s.active_bot_id();
        let v = s.calendar_read.connector.page.as_mut().unwrap();
        v.page.items.clear();
        // Replace only the synthetic completed receipt to model an empty returned
        // partial page. This does not issue another provider request.
        let result = receipt(&v.page).unwrap();
        s.store
            .as_ref()
            .unwrap()
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET result=? WHERE id=?",
                rusqlite::params![result, v.id],
            )
            .unwrap();
        s.preview_calendar_agenda(false);
        assert!(s.calendar_read.connector.agenda_review.is_none());
        s.preview_calendar_agenda(true);
        let expected = s
            .calendar_read
            .connector
            .agenda_review
            .as_ref()
            .unwrap()
            .content
            .clone();
        assert!(
            expected
                .encode()
                .contains("No events in this returned page")
        );
        assert!(expected.encode().contains("Partial page"));
        let nonce = s
            .calendar_read
            .connector
            .agenda_review
            .as_ref()
            .map(|r| r.nonce.clone())
            .unwrap_or_default();
        s.confirm_calendar_agenda(&nonce);
        let store = s.store.as_ref().unwrap();
        assert_eq!(
            store.structured_artifacts(bot).unwrap()[0].content,
            expected
        );
        assert_eq!(
            store
                .connection()
                .query_row(
                    "SELECT row_count,all_projected FROM local_calendar_agenda_receipts",
                    [],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                )
                .unwrap(),
            (0, 1)
        );
        drop(s);
        let reopened = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        assert_eq!(
            reopened
                .store
                .as_ref()
                .unwrap()
                .structured_artifacts(bot)
                .unwrap()[0]
                .content,
            expected
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn agenda_requires_migration_and_never_saves_on_preview_or_stop() {
        let (mut s, path) = agenda_fixture(false);
        s.preview_calendar_agenda(true);
        assert!(s.calendar_read.connector.agenda_review.is_none());
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| migrate(tx))
            .unwrap();
        s.preview_calendar_agenda(true);
        assert!(s.calendar_read.connector.agenda_review.is_some());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(s.active_bot_id())
                .unwrap()
                .is_empty()
        );
        s.calendar_read.connector.stop();
        assert!(s.calendar_read.connector.agenda_review.is_none());
        let nonce = s
            .calendar_read
            .connector
            .agenda_review
            .as_ref()
            .map(|r| r.nonce.clone())
            .unwrap_or_default();
        s.confirm_calendar_agenda(&nonce);
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(s.active_bot_id())
                .unwrap()
                .is_empty()
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn conflict_review_uses_exact_completed_page_and_scope() {
        let path = std::env::temp_dir().join(format!(
            "tara-calendar-analysis-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let calendar = g::Session::synthetic_calendar();
        let store = s.store.as_mut().unwrap();
        let grant = store
            .intelligence_write(|tx| c::register_calendar(tx, bot, &calendar))
            .unwrap();
        let review =
            c::preview_calendar(store.connection(), bot, &grant, "2027-01-01", "2027-01-03")
                .unwrap();
        let plan = crate::calendar_read_plan::prepare(
            bot,
            "2027-01-01",
            "2027-01-03",
            store.dispatch_pause().unwrap().revision,
            crate::runs::unix_now(),
        )
        .unwrap();
        let raw=br#"{"items":[{"id":"a","status":"confirmed","start":{"dateTime":"2027-01-01T10:00:00-06:00"},"end":{"dateTime":"2027-01-01T11:00:00-06:00"}},{"id":"b","status":"tentative","start":{"dateTime":"2027-01-01T16:30:00Z"},"end":{"dateTime":"2027-01-01T17:30:00Z"}}]}"#;
        let page = crate::calendar_read_plan::project_response(&plan, raw).unwrap();
        let id = store.propose_connector_read(bot, &review).unwrap();
        let snapshot = Snapshot {
            chat,
            id,
            review: review.clone(),
            plan,
            page,
        };
        assert!(!snapshot.valid(store, bot, chat));
        let claim = store
            .intelligence_write(|tx| {
                c::approve(tx, bot, id, &review)?;
                c::claim_calendar(tx, bot, id, &review, &calendar)
            })
            .unwrap();
        let digest = receipt(&snapshot.page).unwrap();
        store
            .intelligence_write(|tx| c::finish(tx, bot, id, &review, &claim, &Ok(digest)))
            .unwrap();
        assert!(snapshot.valid(store, bot, chat));
        assert!(!snapshot.valid(store, bot + 1, chat));
        assert!(!snapshot.valid(store, bot, chat + 1));
        s.open_connectors();
        s.calendar_read.connector.page = Some(snapshot);
        s.analyze_calendar_page(id + 1);
        assert!(s.calendar_read.connector.analysis.is_none());
        s.analyze_calendar_page(id);
        assert_eq!(
            s.calendar_read
                .connector
                .analysis
                .as_ref()
                .unwrap()
                .pairs
                .len(),
            1
        );
        s.calendar_read.connector.page.as_mut().unwrap().page.items[0].summary =
            Some("Changed synthetic title".into());
        s.analyze_calendar_page(id);
        assert!(s.calendar_read.connector.analysis.is_none());
        s.calendar_read.connector.page.as_mut().unwrap().page.items[0].summary = None;
        s.analyze_calendar_page(id);
        assert!(s.calendar_read.connector.analysis.is_some());
        s.store
            .as_mut()
            .unwrap()
            .revoke_connector(bot, &grant)
            .unwrap();
        s.analyze_calendar_page(id);
        assert!(s.calendar_read.connector.analysis.is_none());
        s.show_chat();
        assert!(s.calendar_read.connector.page.is_none());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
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
