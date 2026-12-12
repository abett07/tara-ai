//! Native backend review state. Secrets are transient and never serialized.
use crate::{
    app::State,
    ats_backend as ats,
    backend_worker::Quarantine,
    benchmark_store::{Activation, PairRun},
    connector_backend as connector, connector_oauth as oauth, skill_benchmark as b,
    timezone_schedule as tz,
};
use rune::TextEdit;
use std::sync::mpsc::{self, Receiver};
pub struct BackendState {
    pub owner: Option<i64>,
    pub notice: Option<String>,
    pub quarantines: Vec<Quarantine>,
    pub reconcile: Option<Quarantine>,
    pub stop_confirmed: bool,
    pub stop_evidence: TextEdit,
    pub timezone_input: TextEdit,
    pub timezone_preview: Option<tz::Preview>,
    pub timezones: Vec<tz::Saved>,
    pub skill: Option<crate::team_registry::Procedure>,
    pub cases: TextEdit,
    pub rubric: TextEdit,
    pub cases_preview: Option<Vec<b::Case>>,
    pub benchmarks: Vec<i64>,
    pub benchmark: Option<i64>,
    pub pairs: Vec<PairRun>,
    pub summary: Option<b::Summary>,
    pub score_target: Option<PairRun>,
    pub score: TextEdit,
    pub reviewer: TextEdit,
    pub score_evidence: TextEdit,
    pub score_preview: Option<b::Review>,
    pub activation: Option<Activation>,
    pub github_client: TextEdit,
    pub oauth_consent: bool,
    oauth_client_review: Option<String>,
    rubric_review: Option<String>,
    refreshed: std::time::Instant,
    pub grants: Vec<connector::Grant>,
    pub grant: Option<connector::Grant>,
    pub device: Option<oauth::Device>,
    pub session: Option<oauth::Session>,
    pub read_review: Option<(i64, connector::Review, bool)>,
    pub identity: Option<String>,
    pub revoke_review: Option<connector::Grant>,
    pub ats_draft: Option<crate::job_store::Draft>,
    pub ats_confirm: bool,
    pub ats_manifest: Option<ats::Manifest>,
    pub ats_id: Option<i64>,
    pub ats_approved: bool,
    pub ats_receipt: Option<ats::Receipt>,
    event: Option<Receiver<Event>>,
}
enum Event {
    Device(Result<oauth::Device, ()>),
    Poll(Result<(oauth::Device, oauth::Poll), ()>),
    Read {
        oauth: oauth::Session,
        id: i64,
        review: connector::Review,
        claim: String,
        result: Result<String, ()>,
    },
}
impl Default for BackendState {
    fn default() -> Self {
        Self {
            owner: None,
            notice: None,
            quarantines: vec![],
            reconcile: None,
            stop_confirmed: false,
            stop_evidence: TextEdit::default(),
            timezone_input: TextEdit::default(),
            timezone_preview: None,
            timezones: vec![],
            skill: None,
            cases: TextEdit::default(),
            rubric: TextEdit::default(),
            cases_preview: None,
            benchmarks: vec![],
            benchmark: None,
            pairs: vec![],
            summary: None,
            score_target: None,
            score: TextEdit::default(),
            reviewer: TextEdit::default(),
            score_evidence: TextEdit::default(),
            score_preview: None,
            activation: None,
            github_client: TextEdit::default(),
            oauth_consent: false,
            oauth_client_review: None,
            rubric_review: None,
            refreshed: std::time::Instant::now(),
            grants: vec![],
            grant: None,
            device: None,
            session: None,
            read_review: None,
            identity: None,
            revoke_review: None,
            ats_draft: None,
            ats_confirm: false,
            ats_manifest: None,
            ats_id: None,
            ats_approved: false,
            ats_receipt: None,
            event: None,
        }
    }
}
impl State {
    pub fn backend_busy(&self) -> bool {
        self.backend.event.is_some()
    }

    fn backend_note(&mut self, result: bool, ok: &str) {
        self.backend.notice = Some(
            if result {
                ok
            } else {
                "Review failed or state changed. Refresh and review current evidence."
            }
            .into(),
        );
    }
    pub fn refresh_backend(&mut self) {
        let owner = self.active_bot_id();
        if self.backend.owner != Some(owner) {
            self.backend = BackendState::default();
            self.backend.owner = Some(owner);
        }
        if let Some(store) = &self.store {
            self.backend.quarantines = store.worker_quarantines(owner).unwrap_or_default();
            self.backend.timezones = store.timezone_schedules(owner).unwrap_or_default();
            self.backend.benchmarks = store.benchmark_ids(owner).unwrap_or_default();
            self.backend.grants = store.connector_grants(owner).unwrap_or_default();
        }
    }
    pub fn begin_worker_reconcile(&mut self, q: Quarantine) {
        self.refresh_backend();
        self.backend.reconcile = Some(q);
        self.backend.stop_confirmed = false;
        self.backend.stop_evidence.replace_text("");
    }
    pub fn reconcile_backend_worker(&mut self) {
        let owner = self.active_bot_id();
        let Some(q) = self.backend.reconcile.clone() else {
            return;
        };
        let ok = self.store.as_mut().is_some_and(|s| {
            s.reconcile_worker(
                owner,
                &q,
                self.backend.stop_confirmed,
                &self.backend.stop_evidence.text,
            )
            .is_ok()
        });
        self.backend_note(
            ok,
            "Capacity reconciled. Unknown history retained; no replay authorized.",
        );
        if ok {
            self.backend.reconcile = None;
        }
        self.refresh_backend();
    }
    pub fn preview_timezone(&mut self) {
        let result = serde_json::from_str::<tz::Spec>(&self.backend.timezone_input.text)
            .map_err(|_| "Enter the bounded recurrence JSON.".into())
            .and_then(|s| {
                tz::Preview::prepare(
                    self.active_bot_id(),
                    self.current().id,
                    crate::runs::unix_now() as i64,
                    s,
                )
            });
        match result {
            Ok(p) => {
                self.backend.timezone_preview = Some(p);
                self.backend.notice = None
            }
            Err(e) => {
                self.backend.timezone_preview = None;
                self.backend.notice = Some(e)
            }
        }
    }
    pub fn save_backend_timezone(&mut self) {
        let Some(p) = self.backend.timezone_preview.clone() else {
            return;
        };
        let unchanged = serde_json::from_str::<tz::Spec>(&self.backend.timezone_input.text)
            .ok()
            .as_ref()
            == Some(&p.spec);
        let ok = unchanged
            && p.bot == self.active_bot_id()
            && self
                .store
                .as_mut()
                .is_some_and(|s| s.save_timezone(&p).is_ok());
        self.backend_note(
            ok,
            "Reviewed recurrence saved. Every occurrence still requires individual approval.",
        );
        if ok {
            self.backend.timezone_preview = None;
        }
        self.refresh_backend();
    }
    pub fn change_backend_timezone(&mut self, p: &tz::Saved, status: &str) {
        let owner = self.active_bot_id();
        let ok = self
            .store
            .as_mut()
            .is_some_and(|s| s.change_timezone(owner, p, status).is_ok());
        self.backend_note(
            ok,
            "Recurrence changed; previous proposals and history retained.",
        );
        self.refresh_backend();
    }
    pub fn begin_benchmark(&mut self, p: crate::team_registry::Procedure) {
        self.refresh_backend();
        self.backend.skill = Some(p);
        self.backend.cases.replace_text("");
        self.backend.rubric.replace_text("");
        self.backend.cases_preview = None;
        self.backend.benchmark = None;
    }
    pub fn preview_backend_cases(&mut self) {
        let cases = serde_json::from_str::<Vec<b::Case>>(&self.backend.cases.text)
            .ok()
            .filter(|v| {
                !v.is_empty() && v.len() <= 50 && self.backend.cases.text.len() <= 1024 * 1024
            });
        let ok = cases.is_some()
            && !self.backend.rubric.text.trim().is_empty()
            && self.backend.rubric.text.len() <= 8192;
        self.backend.cases_preview = if ok { cases } else { None };
        self.backend.rubric_review = if ok {
            Some(self.backend.rubric.text.clone())
        } else {
            None
        };
        self.backend_note(
            ok,
            "Review exact cases, sources and rubric; creating pairs grants no execution approval.",
        );
    }
    pub fn create_backend_benchmark(&mut self) {
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let Some(p) = self.backend.skill.clone() else {
            return;
        };
        let Some(cases) = self.backend.cases_preview.clone() else {
            return;
        };
        if serde_json::from_str::<Vec<b::Case>>(&self.backend.cases.text)
            .ok()
            .as_ref()
            != Some(&cases)
        {
            self.backend_note(false, "");
            return;
        }
        if self.backend.rubric_review.as_deref() != Some(self.backend.rubric.text.as_str()) {
            self.backend_note(false, "");
            return;
        }
        let rubric = crate::benchmark_store::sha(self.backend.rubric.text.as_bytes());
        let result = self
            .store
            .as_mut()
            .ok_or(rusqlite::Error::InvalidQuery)
            .and_then(|s| s.create_benchmark(owner, chat, &p, cases, rubric));
        match result {
            Ok(id) => {
                self.backend.cases_preview = None;
                self.open_backend_benchmark(id);
                self.refresh_runs();
            }
            Err(_) => self.backend_note(false, ""),
        }
    }
    pub fn open_backend_benchmark(&mut self, id: i64) {
        self.refresh_backend();
        let owner = self.active_bot_id();
        if let Some(store) = &mut self.store {
            self.backend.summary = store.benchmark_summary(owner, id).ok();
            self.backend.pairs = store.benchmark_pairs(owner, id).unwrap_or_default();
            self.backend.benchmark = if self.backend.summary.is_some() {
                Some(id)
            } else {
                None
            };
        }
        self.backend.score_preview = None;
        self.backend.activation = None;
    }
    pub fn begin_backend_score(&mut self, p: PairRun) {
        self.backend.score_target = Some(p);
        self.backend.score.replace_text("");
        self.backend.reviewer.replace_text("");
        self.backend.score_evidence.replace_text("");
        self.backend.score_preview = None;
    }
    fn composed_backend_score(&self) -> Option<b::Review> {
        let target = self.backend.score_target.as_ref()?;
        Some(b::Review {
            run_id: target.run.id,
            output_hash: target.output_hash.clone()?,
            rubric_hash: target.rubric.clone(),
            reviewer: self.backend.reviewer.text.trim().into(),
            evidence: self.backend.score_evidence.text.trim().into(),
            score: self
                .backend
                .score
                .text
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|s| *s <= 10000)?,
        })
    }
    pub fn preview_backend_score(&mut self) {
        self.backend.score_preview = self
            .composed_backend_score()
            .filter(|r| !r.reviewer.is_empty() && !r.evidence.is_empty());
        self.backend_note(self.backend.score_preview.is_some(),"Review score, exact output hash, rubric and independent reviewer evidence before saving.");
    }
    pub fn save_backend_score(&mut self) {
        let owner = self.active_bot_id();
        let Some(id) = self.backend.benchmark else {
            return;
        };
        let Some(review) = self
            .backend
            .score_preview
            .clone()
            .filter(|r| Some(r) == self.composed_backend_score().as_ref())
        else {
            return;
        };
        let ok = self
            .store
            .as_mut()
            .is_some_and(|s| s.score_benchmark(owner, id, review).is_ok());
        self.open_backend_benchmark(id);
        self.backend_note(
            ok,
            "Explicit evidence-bound score saved. No skill was activated.",
        );
    }
    pub fn preview_backend_activation(&mut self) {
        let owner = self.active_bot_id();
        self.backend.activation = self.backend.benchmark.and_then(|id| {
            self.store
                .as_ref()?
                .preview_benchmark_activation(owner, id)
                .ok()
        });
        self.backend_note(self.backend.activation.is_some(),"Review controlled evidence and activation policy. This sets a preferred reference, not tool authority.");
    }
    pub fn apply_backend_activation(&mut self) {
        let owner = self.active_bot_id();
        let Some(p) = self.backend.activation.clone() else {
            return;
        };
        let ok = self
            .store
            .as_mut()
            .is_some_and(|s| s.activate_benchmark(owner, &p).is_ok());
        self.backend_note(ok,"Reviewed preferred revision activated. Existing skill controls provide reviewed rollback/deactivation.");
        self.backend.activation = None;
        self.refresh_registry();
    }
    pub fn toggle_backend_consent(&mut self) {
        self.backend.oauth_consent = !self.backend.oauth_consent;
        self.backend.oauth_client_review = if self.backend.oauth_consent {
            Some(self.backend.github_client.text.trim().into())
        } else {
            None
        };
    }
    pub fn begin_github_consent(&mut self) {
        self.refresh_backend();
        if self.backend.event.is_some() || !self.backend.oauth_consent || !self.live_allowed() {
            return;
        }
        let client = self.backend.github_client.text.trim().to_owned();
        if self.backend.oauth_client_review.as_deref() != Some(client.as_str())
            || self.backend.device.is_some()
        {
            self.backend_note(false, "");
            return;
        }
        self.backend.oauth_consent = false;

        let (tx, rx) = mpsc::sync_channel(1);
        let wake = self.wake.clone();
        self.backend.event = Some(rx);
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| ())
                .and_then(|rt| rt.block_on(oauth::Device::begin(&client, true)));
            let _ = tx.send(Event::Device(result));
            if let Some(w) = wake {
                w();
            }
        });
    }
    pub fn check_github_consent(&mut self) {
        if self.backend.event.is_some() {
            return;
        }
        let Some(mut device) = self.backend.device.take() else {
            return;
        };
        let (tx, rx) = mpsc::sync_channel(1);
        self.backend.event = Some(rx);
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| ())
                .and_then(|rt| rt.block_on(device.poll()))
                .map(|p| (device, p));
            let _ = tx.send(Event::Poll(result));
            if let Some(w) = wake {
                w();
            }
        });
    }
    pub fn cancel_github_consent(&mut self) {
        if let Some(d) = &mut self.backend.device {
            d.cancel();
        }
        self.backend.device = None;
        self.backend.event = None;
        self.backend.oauth_consent = false;
    }
    pub fn open_github_verification(&mut self) {
        if self.backend.device.is_none() {
            return;
        }
        let _ = std::process::Command::new("/usr/bin/xdg-open")
            .env_clear()
            .envs(crate::services::chatgpt::runtime::desktop_environment(
                std::env::vars_os(),
            ))
            .arg("https://github.com/login/device")
            .spawn()
            .map(|mut c| {
                std::thread::spawn(move || {
                    let _ = c.wait();
                })
            });
    }
    pub fn propose_github_identity(&mut self) {
        let owner = self.active_bot_id();
        let Some(grant) = self.backend.grant.clone() else {
            return;
        };
        let result = self
            .store
            .as_mut()
            .ok_or(rusqlite::Error::InvalidQuery)
            .and_then(|s| {
                let r = s.connector_preview(owner, &grant)?;
                let id = s.propose_connector_read(owner, &r)?;
                Ok((id, r, false))
            });
        self.backend.read_review = result.ok();
        self.backend_note(
            self.backend.read_review.is_some(),
            "Review exact read-only identity request and disclosure.",
        );
    }
    pub fn approve_github_identity(&mut self) {
        let owner = self.active_bot_id();
        let Some((id, r, false)) = self.backend.read_review.clone() else {
            return;
        };
        let ok = self
            .store
            .as_mut()
            .is_some_and(|s| s.approve_connector_read(owner, id, &r).is_ok());
        if ok {
            self.backend.read_review = Some((id, r, true));
        }
        self.backend_note(ok, "Identity read approved once. Execute only when ready.");
    }
    pub fn execute_github_identity(&mut self) {
        let owner = self.active_bot_id();
        if self.backend.event.is_some() {
            return;
        }
        let Some((id, r, true)) = self.backend.read_review.clone() else {
            return;
        };
        let Some(session) = self.backend.session.take() else {
            return;
        };
        let claim = self
            .store
            .as_mut()
            .ok_or(rusqlite::Error::InvalidQuery)
            .and_then(|s| s.begin_connector_read(owner, id, &r, &session));
        let Ok(claim) = claim else {
            self.backend.session = Some(session);
            self.backend_note(false, "");
            return;
        };
        let (tx, rx) = mpsc::sync_channel(1);
        self.backend.event = Some(rx);
        self.backend.read_review = None;
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| ())
                .and_then(|rt| rt.block_on(oauth::read_public_profile(&session)));
            let _ = tx.send(Event::Read {
                oauth: session,
                id,
                review: r,
                claim,
                result,
            });
            if let Some(w) = wake {
                w();
            }
        });
    }
    pub fn revoke_backend_connector(&mut self) {
        let owner = self.active_bot_id();
        let Some(g) = self.backend.revoke_review.clone() else {
            return;
        };
        let ok = self
            .store
            .as_mut()
            .is_some_and(|s| s.revoke_connector(owner, &g).is_ok());
        if ok {
            self.backend.session = None;
            self.backend.grant = None;
            self.backend.identity = None;
            self.backend.read_review = None;
            self.backend.revoke_review = None;
        }
        self.backend_note(
            ok,
            "Local access revoked. Remote token revocation remains in GitHub application settings.",
        );
        self.refresh_backend();
    }
    pub fn prepare_backend_ats(&mut self, draft: crate::job_store::Draft) {
        self.refresh_backend();
        self.backend.ats_draft = Some(draft);
        self.backend.ats_confirm = false;
        self.backend.ats_manifest = None;
        self.backend.ats_id = None;
        self.backend.ats_approved = false;
        self.backend.ats_receipt = None;
    }
    pub fn preview_backend_ats(&mut self) {
        let owner = self.active_bot_id();
        if !self.backend.ats_confirm {
            return;
        }
        let Some(draft) = self.backend.ats_draft.clone() else {
            return;
        };
        let result = self
            .store
            .as_mut()
            .ok_or(rusqlite::Error::InvalidQuery)
            .and_then(|s| {
                let candidate = s
                    .job_snapshot(owner)?
                    .candidate
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                let detection = s
                    .runs_checked()?
                    .valid
                    .into_iter()
                    .find(|r| {
                        r.bot == owner
                            && r.status == crate::runs::Status::Completed
                            && r.operation == crate::runs::Operation::McpCall
                            && serde_json::from_str::<serde_json::Value>(&r.payload).ok()
                                == serde_json::from_str::<serde_json::Value>(
                                    &crate::desktop::fixture_proposal(),
                                )
                                .ok()
                    })
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                s.prepare_ats_manifest(
                    owner,
                    &draft,
                    detection.id,
                    vec![
                        ats::Answer {
                            field: "name".into(),
                            value: candidate.facts[0].clone(),
                            confirmed: true,
                        },
                        ats::Answer {
                            field: "experience".into(),
                            value: candidate.facts[3].clone(),
                            confirmed: true,
                        },
                        ats::Answer {
                            field: "reviewed".into(),
                            value: "true".into(),
                            confirmed: true,
                        },
                    ],
                )
            });
        self.backend.ats_manifest = result.ok();
        self.backend_note(
            self.backend.ats_manifest.is_some(),
            "Review exact local manifest. No upload or submission is authorized.",
        );
    }
    pub fn propose_backend_ats(&mut self) {
        if !self.backend.ats_confirm {
            return;
        }
        let owner = self.active_bot_id();
        let Some(m) = self.backend.ats_manifest.clone() else {
            return;
        };
        self.backend.ats_id = self
            .store
            .as_mut()
            .and_then(|s| s.propose_ats_manifest(owner, &m).ok());
        self.backend_note(
            self.backend.ats_id.is_some(),
            "Manifest proposed; separate exact approval required.",
        );
    }
    pub fn approve_backend_ats(&mut self) {
        if !self.backend.ats_confirm {
            return;
        }
        let owner = self.active_bot_id();
        let (Some(id), Some(m)) = (self.backend.ats_id, self.backend.ats_manifest.clone()) else {
            return;
        };
        self.backend.ats_approved = self
            .store
            .as_mut()
            .is_some_and(|s| s.approve_ats_manifest(owner, id, &m).is_ok());
        self.backend_note(
            self.backend.ats_approved,
            "Exact local fixture manifest approved once.",
        );
    }
    pub fn validate_backend_ats(&mut self) {
        if !self.backend.ats_confirm {
            return;
        }
        let owner = self.active_bot_id();
        let (Some(id), Some(m)) = (self.backend.ats_id, self.backend.ats_manifest.clone()) else {
            return;
        };
        self.backend.ats_receipt = self
            .store
            .as_mut()
            .and_then(|s| s.validate_ats_fixture(owner, id, &m).ok());
        self.backend.ats_approved = false;
        self.backend_note(
            self.backend.ats_receipt.is_some(),
            "Local fixture validated. This is not an upload or submission receipt.",
        );
    }
    pub(crate) fn poll_backend(&mut self) -> bool {
        if self.backend.owner != Some(self.active_bot_id()) {
            self.refresh_backend();
            return true;
        }
        let mut refreshed = false;
        if self.backend.refreshed.elapsed() >= std::time::Duration::from_secs(2) {
            self.backend.refreshed = std::time::Instant::now();
            let valid = self.backend.session.as_ref().is_some_and(|v| v.active())
                && self.backend.grant.as_ref().is_some_and(|g| {
                    self.store
                        .as_ref()
                        .is_some_and(|s| s.connector_preview(self.active_bot_id(), g).is_ok())
                });
            if self.backend.session.is_some() && !valid {
                self.backend.session = None;
                self.backend.identity = None;
                refreshed = true;
            }
            self.refresh_backend();
        }
        let event = match self.backend.event.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(event)) => event,
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.backend.event = None;
                self.backend.notice = Some(
                    "Authorization or read worker stopped. Unknown requests are not retried."
                        .into(),
                );
                return true;
            }
            _ => return refreshed,
        };
        self.backend.event = None;
        let owner = self.active_bot_id();
        match event {
            Event::Device(Ok(device)) => {
                self.backend.device = Some(device);
                self.backend.notice =
                    Some("Enter the displayed code in GitHub's normal browser page.".into())
            }
            Event::Poll(Ok((device, oauth::Poll::Pending))) => {
                self.backend.device = Some(device);
                self.backend.notice =
                    Some("Authorization pending; wait for GitHub's polling interval.".into())
            }
            Event::Poll(Ok((_, oauth::Poll::Authorized(session)))) => {
                let grant = self
                    .store
                    .as_mut()
                    .and_then(|s| s.register_connector(owner, &session).ok());
                if let Some(g) = grant {
                    self.backend.grant = Some(g);
                    self.backend.session = Some(session);
                    self.backend.device = None;
                    self.backend.notice = Some(
                        "OAuth authorized. Identity has not been verified; review the read next."
                            .into(),
                    );
                } else {
                    self.backend_note(false, "");
                }
            }
            Event::Read {
                oauth,
                id,
                review,
                claim,
                result,
            } => {
                let saved = self.store.as_mut().is_some_and(|s| {
                    s.finish_connector_read(owner, id, &review, &claim, &result)
                        .is_ok()
                });
                self.backend.identity = if saved {
                    self.store
                        .as_ref()
                        .and_then(|s| s.connector_read_result(owner, id).ok())
                        .filter(|r| r.status == "completed")
                        .and_then(|r| r.public_projection)
                } else {
                    None
                };
                self.backend.session = if self
                    .store
                    .as_ref()
                    .is_some_and(|s| s.connector_preview(owner, &review.grant).is_ok())
                {
                    Some(oauth)
                } else {
                    None
                };
                self.backend_note(
                    self.backend.identity.is_some(),
                    "Read-only identity verified from the official API response.",
                );
            }
            _ => self.backend_note(false, ""),
        }
        self.refresh_backend();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        runs::{self, Decision, Execution, Operation, Status},
        storage::Store,
    };
    #[test]
    fn native_owner_reconciliation_and_consent_edits_do_not_authorize_replay() {
        let path = std::env::temp_dir().join(format!(
            "tara-native-backend-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let store = state.store.as_mut().unwrap();
        let run = store
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    0,
                    chat,
                    Operation::Reason,
                    "synthetic uncertain run",
                    None,
                )
            })
            .unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        store
            .finish_run(run.id, &claim, &Err("synthetic unknown".into()), true)
            .unwrap();
        state.refresh_backend();
        let q = state.backend.quarantines[0].clone();
        state.begin_worker_reconcile(q);
        state.reconcile_backend_worker();
        assert_eq!(state.backend.quarantines.len(), 1);
        state.backend.stop_confirmed = true;
        state
            .backend
            .stop_evidence
            .replace_text("synthetic stopped-worker evidence");
        state.reconcile_backend_worker();
        assert!(state.backend.quarantines.is_empty());
        assert_eq!(
            state.store.as_ref().unwrap().runs().unwrap()[0].status,
            Status::OutcomeUnknown
        );
        state.backend.github_client.replace_text("firstclient");
        state.toggle_backend_consent();
        state.backend.github_client.replace_text("changedclient");
        state.begin_github_consent();
        assert!(!state.backend_busy());
        assert!(state.backend.session.is_none());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn expired_worker_recovery_runs_while_dispatch_is_paused() {
        let path = std::env::temp_dir().join(format!(
            "tara-paused-recovery-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let s = state.store.as_mut().unwrap();
        let r = s
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, Operation::Reason, "synthetic lease", None)
            })
            .unwrap();
        s.decide_run(0, &r, Decision::Approve).unwrap();
        s.execute_run().unwrap();
        s.intelligence_write(|tx| {
            tx.execute("UPDATE backend_worker_leases SET lease_until=1", [])?;
            Ok(())
        })
        .unwrap();
        let pause = s.dispatch_pause().unwrap();
        s.set_dispatch_pause(pause, true).unwrap();
        state.foreground_step(false);
        assert_eq!(
            state.store.as_ref().unwrap().runs().unwrap()[0].status,
            Status::OutcomeUnknown
        );
        assert_eq!(
            state
                .store
                .as_ref()
                .unwrap()
                .worker_quarantines(0)
                .unwrap()
                .len(),
            1
        );
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
}
