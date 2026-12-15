//! Foreground native review controls for the fixed local fixture. No model-tool access.
use crate::{app::State, local_ats as ats, workspace::Section};
use rune::TextEdit;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use zeroize::Zeroizing;
struct Pending {
    action: String,
    rid: String,
    result: Receiver<Result<Value, ()>>,
}
pub struct Panel {
    pub answers: [TextEdit; 10],
    pub phase: &'static str,
    pub notice: String,
    pub manifest: Option<ats::Manifest>,
    draft: Option<crate::job_store::Draft>,
    copied_candidate: Option<i64>,
    owner: i64,
    chat: i64,
    session: Zeroizing<String>,
    detection: Value,
    transfer: Option<i64>,
    review: Option<String>,
    pending: Option<Pending>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            answers: Default::default(),
            phase: "closed",
            notice: String::new(),
            manifest: None,
            draft: None,
            copied_candidate: None,
            owner: -1,
            chat: -1,
            session: Zeroizing::new(String::new()),
            detection: Value::Null,
            transfer: None,
            review: None,
            pending: None,
        }
    }
}
impl Panel {
    fn fields(&self) -> BTreeMap<String, String> {
        ats::NAMES
            .iter()
            .enumerate()
            .map(|(i, n)| (n.to_string(), self.answers[i].text.clone()))
            .collect()
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn owned(&self, owner: i64) -> bool {
        self.owner == owner
    }
}
fn enabled() -> bool {
    std::env::var("TARA_LOCAL_ATS_ENABLED").as_deref() == Ok("1")
}
fn send(body: Value, rid: String, wake: Option<rune::Waker>) -> Result<Pending, ()> {
    let action = body["action"].as_str().ok_or(())?.to_string();
    let returned = rid.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let path = std::env::var_os("TARA_NATIVE_AUTH_FILE").ok_or(())?;
    let key = crate::native_session_auth::load(std::path::Path::new(&path))?;
    let port = std::env::var("TARA_BROWSER_PORT")
        .unwrap_or("8767".into())
        .parse::<u16>()
        .map_err(|_| ())?;
    std::thread::Builder::new()
        .name("tara-local-ats".into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| ())
                .and_then(|rt| rt.block_on(ats::request(&key, port, &rid, &body)));
            let _ = tx.send(result);
            if let Some(w) = wake {
                w();
            }
        })
        .map_err(|_| ())?;
    Ok(Pending {
        action,
        rid: returned,
        result: rx,
    })
}
/// Conservative suggestions from saved user facts, never inferred eligibility.
fn candidate_suggestion(candidate: &crate::job_store::Candidate, index: usize) -> Option<String> {
    let valid = |s: &str| {
        !s.is_empty() && s.len() <= 320 && s.trim() == s && !s.chars().any(char::is_control)
    };
    match index {
        0 | 1 => {
            let parts = candidate.facts[0].split_whitespace().collect::<Vec<_>>();
            // Explicit token choice, not a culturally inferred name mapping.
            if parts.len() == 2 && parts.iter().all(|v| valid(v)) {
                Some(parts[index].to_owned())
            } else {
                None
            }
        }
        2 => {
            let email = candidate.facts[1].as_str();
            let (local, domain) = email.split_once('@')?;
            if valid(email)
                && email.is_ascii()
                && !local.is_empty()
                && !domain.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !domain.contains('@')
                && email
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._%+-@".contains(&b))
            {
                Some(email.into())
            } else {
                None
            }
        }
        _ => None,
    }
}
impl State {
    fn local_ats_ready(&mut self) -> bool {
        if !enabled()
            || !self.live_allowed()
            || self.section != Some(Section::Library)
            || self.local_ats.busy()
            || self.dispatch_is_paused()
        {
            return false;
        }
        self.job_write_ready(self.active_bot_id())
    }
    pub fn detect_local_ats(&mut self) {
        if !self.local_ats_ready() || self.local_ats.phase != "closed" {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let rid = match crate::native_session_auth::nonce() {
            Ok(v) => v,
            Err(_) => return,
        };
        match send(
            json!({"action":"detect","agent":owner}),
            rid,
            self.wake.clone(),
        ) {
            Ok(p) => {
                self.local_ats = Panel {
                    owner,
                    chat,
                    pending: Some(p),
                    phase: "detecting",
                    notice: "Reading only the local ATS fixture; no resume or answers transferred."
                        .into(),
                    ..Default::default()
                };
            }
            Err(_) => self.local_ats.notice =
                "Configure the dedicated native viewer credential and foreground fixture bridge."
                    .into(),
        }
    }
    pub fn copy_local_ats_fact(&mut self, index: usize, version: i64, expected: &str) {
        if !self.local_ats_ready()
            || !self.local_ats.owned(self.active_bot_id())
            || self.local_ats.chat != self.current().id
            || self.local_ats.phase != "detected"
            || index >= 10
            || !self.local_ats.answers[index].text.is_empty()
        {
            return;
        }
        let candidate = self
            .store
            .as_ref()
            .and_then(|s| s.job_snapshot(self.active_bot_id()).ok())
            .and_then(|v| v.candidate);
        let Some(candidate) = candidate else {
            return;
        };
        if candidate.id != version
            || self
                .local_ats
                .copied_candidate
                .is_some_and(|v| v != version)
            || candidate_suggestion(&candidate, index).as_deref() != Some(expected)
        {
            self.local_ats.notice =
                "Saved candidate changed; review a fresh fixture session.".into();
            return;
        }
        self.local_ats.answers[index].replace_text(expected);
        self.local_ats.copied_candidate = Some(version);
        self.local_ats.notice = format!(
            "Copied a reviewed saved candidate token from revision #{version}. Check the exact field; it remains editable until transfer preview. No other answers inferred."
        );
    }
    pub fn select_local_ats_draft(&mut self, d: &crate::job_store::Draft) {
        if !self.local_ats_ready()
            || self.local_ats.phase != "detected"
            || self.local_ats.owner != self.active_bot_id()
            || self.local_ats.chat != self.current().id
        {
            return;
        }
        if ats::draft_link(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            d,
        )
        .is_ok()
        {
            self.local_ats.draft = Some(d.clone());
            self.local_ats.notice="Selected exact application preparation for synthetic exercise only. Fixture answers remain separately reviewed; no employer contacted.".into();
        } else {
            self.local_ats.notice = "Draft must be current and locally reviewed.".into();
        }
    }
    pub fn prepare_local_ats(&mut self) {
        if !self.local_ats_ready()
            || !self.local_ats.owned(self.active_bot_id())
            || self.local_ats.chat != self.current().id
            || self.local_ats.phase != "detected"
        {
            return;
        }
        let result = (|| -> Result<_, ()> {
            if let Some(version) = self.local_ats.copied_candidate {
                let current = self
                    .store
                    .as_ref()
                    .ok_or(())?
                    .job_snapshot(self.local_ats.owner)
                    .map_err(|_| ())?
                    .candidate;
                if current.as_ref().map(|c| c.id) != Some(version) {
                    return Err(());
                }
            }
            let fields = self.local_ats.fields();
            if fields.values().any(|v| v.len() > 2048) {
                return Err(());
            }
            let answers = fields
                .into_iter()
                .map(|(k, v)| {
                    let revision = crate::library::digest(
                        serde_json::to_string(&(self.local_ats.owner, self.local_ats.chat, &k, &v))
                            .expect("strings")
                            .as_bytes(),
                    );
                    (
                        k,
                        ats::Answer {
                            value: v,
                            user_revision: revision,
                        },
                    )
                })
                .collect();
            self.store
                .as_mut()
                .ok_or(())?
                .intelligence_write(|tx| {
                    if let Some(version) = self.local_ats.copied_candidate {
                        if crate::job_store::candidate(tx)?.as_ref().map(|c| c.id) != Some(version)
                        {
                            return Err(rusqlite::Error::InvalidQuery);
                        }
                    }
                    let mut m = ats::prepare(
                        tx,
                        self.local_ats.owner,
                        self.local_ats.chat,
                        &self.local_ats.detection,
                        answers,
                    )?;
                    if let Some(d) = &self.local_ats.draft {
                        ats::bind_draft(tx, &mut m, d)?;
                    }
                    let id = ats::propose(tx, &m)?;
                    Ok((id, m))
                })
                .map_err(|_| ())
        })();
        match result{Ok((id,m))=>{self.local_ats.transfer=Some(id);self.local_ats.manifest=Some(m);self.local_ats.phase="proposed";self.local_ats.notice="Review the exact fields and original file below. Nothing has been uploaded.".into();},Err(_)=>self.local_ats.notice="Review rejected: supply all ten explicit answer strings, current candidate profile and selected original PDF/DOCX. Sensitive answers must be yours.".into()}
    }
    pub fn approve_local_ats(&mut self) {
        if !self.local_ats_ready()
            || !self.local_ats.owned(self.active_bot_id())
            || self.local_ats.chat != self.current().id
        {
            return;
        }
        let Some(m) = self.local_ats.manifest.clone() else {
            return;
        };
        let Some(id) = self.local_ats.transfer else {
            return;
        };
        if self.local_ats.fields() != m.fields() {
            self.local_ats.notice =
                "Answers changed after preview. Close this session and review a fresh manifest."
                    .into();
            return;
        }
        let action = match self.local_ats.phase {
            "proposed" => "review",
            "reviewed" => "submit",
            _ => return,
        };
        let claimed = self.store.as_mut().unwrap().intelligence_write(|tx| {
            ats::approve(
                tx,
                id,
                &m,
                action,
                if action == "submit" {
                    self.local_ats.review.as_deref()
                } else {
                    None
                },
            )?;
            ats::claim(tx, id, &m, &self.local_ats.session, action)
        });
        let result = claimed
            .map_err(|_| ())
            .and_then(|(rid, body)| send(body, rid, self.wake.clone()));
        match result {
            Ok(p) => {
                self.local_ats.pending = Some(p);
                self.local_ats.phase = if action == "review" {
                    "review_claimed"
                } else {
                    "submit_claimed"
                };
                self.local_ats.notice="One approved operation in progress. Do not retry if the outcome becomes unknown.".into();
            }
            Err(_) => {
                let _ = self
                    .store
                    .as_mut()
                    .unwrap()
                    .intelligence_write(|tx| ats::quarantine(tx, m.owner));
                self.local_ats.phase = "unknown";
                self.local_ats.notice =
                    "Dispatch unavailable, paused, stale or uncertain. No automatic retry.".into();
            }
        }
    }
    pub fn reconcile_local_ats(&mut self) {
        if !self.local_ats_ready()
            || !self.local_ats.owned(self.active_bot_id())
            || self.local_ats.phase != "unknown"
        {
            return;
        }
        let Some(m) = &self.local_ats.manifest else {
            return;
        };
        let Ok(rid) = crate::native_session_auth::nonce() else {
            return;
        };
        if let Ok(p) = send(
            json!({"action":"reconcile","agent":m.owner,"session":self.local_ats.session.as_str(),"manifest":m.digest()}),
            rid,
            self.wake.clone(),
        ) {
            self.local_ats.pending = Some(p);
        }
    }
    pub(crate) fn hold_local_ats_on_pause(&mut self) {
        if self.local_ats.phase == "closed" {
            return;
        }
        if let Some(m) = &self.local_ats.manifest {
            if let Some(s) = &mut self.store {
                let _ = s.intelligence_write(|tx| ats::quarantine(tx, m.owner));
            }
        }
        if self.local_ats.busy() {
            self.local_ats.phase = "unknown";
        }
        self.local_ats.notice="Workspace paused. No new fixture actions. Already dispatched effects may be unknown; close or reconcile explicitly.".into();
    }
    pub fn close_local_ats(&mut self) {
        if !self.live_allowed() || !self.local_ats.owned(self.active_bot_id()) {
            return;
        }
        if let Some(m) = &self.local_ats.manifest {
            let _ = self
                .store
                .as_mut()
                .unwrap()
                .intelligence_write(|tx| ats::quarantine(tx, m.owner));
        }
        if self.local_ats.busy() {
            self.local_ats.phase = "unknown";
            self.local_ats.notice="Stop requested locally. In-flight effects may already exist; await the response and reconcile. No retry.".into();
            return;
        }
        if self.local_ats.session.is_empty() {
            self.local_ats = Panel::default();
            return;
        }
        if let Ok(rid) = crate::native_session_auth::nonce() {
            if let Ok(p) = send(
                json!({"action":"close","agent":self.local_ats.owner,"session":self.local_ats.session.as_str()}),
                rid,
                self.wake.clone(),
            ) {
                self.local_ats.pending = Some(p);
                return;
            }
        }
        self.local_ats.notice="Close could not be verified. The ephemeral context expires at the bridge; no automatic reconnect.".into();
    }
    pub(crate) fn poll_local_ats(&mut self) -> bool {
        let Some(p) = &self.local_ats.pending else {
            return false;
        };
        let result = match p.result.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return false,
            Err(_) => Err(()),
        };
        let p = self.local_ats.pending.take().unwrap();
        if p.action == "close" {
            if result.as_ref().is_ok_and(|v| v["closed"] == true) {
                if let (Some(m), Some(id), Some(store)) = (
                    &self.local_ats.manifest,
                    self.local_ats.transfer,
                    &mut self.store,
                ) {
                    let _ = store.intelligence_write(|tx| {
                        ats::cancel_closed(tx, id, m, &p.rid, result.as_ref().unwrap())
                    });
                }
                self.local_ats = Panel::default();
            } else {
                self.local_ats.phase = "unknown";
                self.local_ats.notice =
                    "Close unverified; no reconnect. Await bridge expiry cleanup.".into();
            }
            return true;
        }
        let completed = (|| -> Result<_, ()> {
            let value = result?;
            if p.action == "detect" {
                let session = value["session"]
                    .as_str()
                    .filter(|s| {
                        s.len() == 64
                            && s.bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    })
                    .ok_or(())?;
                self.local_ats.session = Zeroizing::new(session.into());
                self.local_ats.detection = value;
                if self.local_ats.phase == "unknown" {
                    self.local_ats.pending = Some(send(
                        json!({"action":"close","agent":self.local_ats.owner,"session":self.local_ats.session.as_str()}),
                        crate::native_session_auth::nonce()?,
                        self.wake.clone(),
                    )?);
                    return Ok(());
                }
                self.local_ats.phase = "detected";
                self.local_ats.notice="Detected the fixture's actual fields. Enter explicit answers; no candidate values are inferred. Select an original resume in Library before preview.".into();
                return Ok(());
            }
            let m = self.local_ats.manifest.as_ref().ok_or(())?;
            let id = self.local_ats.transfer.ok_or(())?;
            if p.action == "reconcile" {
                self.store
                    .as_mut()
                    .ok_or(())?
                    .intelligence_write(|tx| ats::reconcile(tx, id, m, &p.rid, &value))
                    .map_err(|_| ())?;
            } else {
                if self.local_ats.phase == "unknown" {
                    return Err(());
                }
                self.store
                    .as_mut()
                    .ok_or(())?
                    .intelligence_write(|tx| ats::finish(tx, id, m, &p.rid, &p.action, &value))
                    .map_err(|_| ())?;
            }
            if p.action == "review" {
                self.local_ats.review = value["review"].as_str().map(str::to_owned);
                self.local_ats.phase = "reviewed";
                self.local_ats.notice="Original file and fields verified at the fixture review page. Final submission still requires separate approval.".into();
            } else {
                self.local_ats.phase = "submitted";
                self.local_ats.notice = format!(
                    "Verified local fixture receipt: {}. No real employer submission.",
                    value["site_receipt"]["receipt_id"].as_str().ok_or(())?
                );
            }
            Ok(())
        })();
        if completed.is_err() {
            if let Some(m) = &self.local_ats.manifest {
                if let Some(s) = &mut self.store {
                    let _ = s.intelligence_write(|tx| ats::quarantine(tx, m.owner));
                }
            }
            self.local_ats.phase = "unknown";
            self.local_ats.notice="No verified completion. The outcome is held; never repeat submission. Explicit known-receipt reconciliation may be possible while the session remains alive.".into();
        }
        self.local_ats_history = self
            .store
            .as_ref()
            .and_then(|s| ats::history(s.connection(), self.active_bot_id()).ok())
            .unwrap_or_default();
        true
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant, TextInput};
    let p = &s.local_ats;
    let active = enabled() && s.live_allowed();
    let owned = p.owned(s.active_bot_id());
    let mut card=col().gap(8.).w_full().padding(12.).radius(14.).fill(k.c.layer_01)
      .child(text("Local ATS fixture acceptance").color(k.c.text_base).font(k.ty.ui_medium))
      .child(text("127.0.0.1:8090 · synthetic testing only. Original resume bytes are sent only after transfer approval; submission requires a separate approval.").color(k.c.text_base).font(k.ty.small).wrap());
    if !active {
        return card.child(text("Enable the foreground local fixture bridge and TARA_LOCAL_ATS_ENABLED=1 for this native review flow.").color(k.c.text_base).wrap());
    }
    if p.phase == "closed" {
        return card
            .child(
                Button::new("Detect local fixture fields")
                    .on_press(State::detect_local_ats)
                    .build(k)
                    .key("local-ats-detect"),
            )
            .child(text(&p.notice).color(k.c.text_base).wrap());
    }
    if !owned {
        return card.child(text("A fixture session belongs to another agent. Return to its owner to review or close it.").color(k.c.text_base).wrap());
    }
    card = card
        .child(
            text(format!("State: {}", p.phase))
                .color(k.c.text_base)
                .wrap(),
        )
        .child(text(&p.notice).color(k.c.text_base).wrap());
    if p.phase == "detected" {
        card=card.child(text("Optional exact application-preparation link. This remains a synthetic fixture exercise, not an employer application. The fixture answers are separate from the employer preparation.").font(k.ty.small).wrap_anywhere());
        for draft in s.job_data.drafts.iter().filter(|d| {
            d.bot == s.active_bot_id()
                && d.status == crate::jobs::Status::Queued
                && d.field_review.reviewed
        }) {
            let snap = draft.clone();
            card = card.child(
                Button::new(format!(
                    "Link draft #{} · {} · fields r{}",
                    draft.id, draft.title, draft.field_review.revision
                ))
                .variant(ButtonVariant::Outline)
                .pressed(p.draft.as_ref() == Some(draft))
                .on_press(move |s: &mut State| s.select_local_ats_draft(&snap))
                .build(k)
                .key(format!("local-ats-link-{}", draft.id)),
            );
        }
        card = card.child(
            Button::new("Unlinked fixture exercise")
                .variant(ButtonVariant::Outline)
                .pressed(p.draft.is_none())
                .on_press(|s: &mut State| {
                    if s.local_ats.phase == "detected" {
                        s.local_ats.draft = None;
                    }
                })
                .build(k),
        );
        let descriptors: Vec<Value> =
            serde_json::from_str(include_str!("../assets/tools/local-ats-catalog.json"))
                .expect("bundled catalog");
        for (i, field) in descriptors.iter().take(10).enumerate() {
            let label = format!(
                "{}{}",
                field["label"].as_str().unwrap(),
                if field["required"] == true {
                    " (required)"
                } else {
                    " (optional)"
                }
            );
            card = card
                .child(text(&label).font(k.ty.small).color(k.c.text_base))
                .child(
                    TextInput::new(&p.answers[i])
                        .label(label)
                        .width(None)
                        .on_edit(move |s: &mut State| &mut s.local_ats.answers[i])
                        .height(crate::theme::TOUCH_TARGET)
                        .build(k)
                        .key(format!("local-ats-answer-{i}")),
                );
            if p.answers[i].text.is_empty() {
                if let Some(candidate) = &s.job_data.candidate {
                    if let Some(value) = candidate_suggestion(candidate, i) {
                        let version = candidate.id;
                        let copy = value.clone();
                        card = card
                            .child(
                                text(format!("Saved candidate v{version}: {value}"))
                                    .font(k.ty.small)
                                    .wrap_anywhere(),
                            )
                            .child(
                                Button::new(match i {
                                    0 => "Use first saved name token as first name",
                                    1 => "Use second saved name token as last name",
                                    _ => "Copy exact saved email",
                                })
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.copy_local_ats_fact(i, version, &copy)
                                })
                                .build(k)
                                .key(format!("local-ats-copy-{i}")),
                            );
                    }
                }
            }
        }
    }
    if p.phase == "detected" {
        card = card.child(
            Button::new("Preview exact fields and original resume")
                .on_press(State::prepare_local_ats)
                .build(k)
                .key("local-ats-preview"),
        );
    }
    if let Some(m) = &p.manifest {
        if let Some(link) = &m.draft_link {
            card=card.child(text(format!("Synthetic exercise linked to draft #{} · source #{} / run #{} · fields r{}; no employer submission",link.draft,link.source_record,link.source_run,link.field_revision)).font(k.ty.small).wrap_anywhere());
        }
        card = card.child(
            text(format!(
                "Original: {} · {} bytes · SHA-256 {}",
                m.name, m.original_size, m.original_sha256
            ))
            .color(k.c.text_base)
            .font(k.ty.small)
            .wrap(),
        );
        for (field, answer) in &m.answers {
            card = card.child(
                text(format!("{field}: {}", answer.value))
                    .color(k.c.text_base)
                    .font(k.ty.small)
                    .wrap(),
            );
        }
        if !p.busy() && matches!(p.phase, "proposed" | "reviewed") {
            card = card.child(
                Button::new(if p.phase == "proposed" {
                    "Approve exact resume transfer to local review"
                } else {
                    "Approve final local fixture submission"
                })
                .on_press(State::approve_local_ats)
                .build(k)
                .key("local-ats-approve"),
            );
        }
        if !p.busy() && p.phase == "unknown" {
            card = card.child(
                Button::new("Reconcile known receipt only (no submission)")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::reconcile_local_ats)
                    .build(k)
                    .key("local-ats-reconcile"),
            );
        }
    }
    card.child(
        Button::new(if p.busy() {
            "Stop and hold uncertain outcome"
        } else {
            "Close local fixture session"
        })
        .variant(ButtonVariant::Ghost)
        .on_press(State::close_local_ats)
        .build(k)
        .key("local-ats-close"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    #[test]
    fn candidate_suggestions_require_exact_non_sensitive_values() {
        let mut c = crate::job_store::Candidate {
            id: 2,
            facts: Default::default(),
        };
        c.facts[0] = "Synthetic Candidate".into();
        c.facts[1] = "synthetic@example.invalid".into();
        c.facts[3] = "Three years".into();
        assert_eq!(candidate_suggestion(&c, 0).as_deref(), Some("Synthetic"));
        assert_eq!(candidate_suggestion(&c, 1).as_deref(), Some("Candidate"));
        assert_eq!(
            candidate_suggestion(&c, 2).as_deref(),
            Some("synthetic@example.invalid")
        );
        for i in 3..10 {
            assert!(candidate_suggestion(&c, i).is_none());
        }
        c.facts[0] = "Synthetic Long Name".into();
        c.facts[1] = "email: synthetic@example.invalid".into();
        assert!(candidate_suggestion(&c, 0).is_none());
        assert!(candidate_suggestion(&c, 2).is_none());
    }
    fn click(r: &mut Runtime<State>, key: &str) {
        let (x, y) = r.find(key).unwrap_or_else(|| {
            panic!(
                "Missing native control {key}, phase {}",
                r.state.local_ats.phase
            )
        });
        r.pointer_move(x, y);
        r.frame(0.);
        r.pointer_down(x, y);
        r.pointer_up(x, y);
        r.frame(0.);
    }
    fn wait(r: &mut Runtime<State>) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while r.state.local_ats.busy() {
            assert!(
                std::time::Instant::now() < end,
                "bounded native fixture action"
            );
            if r.state.poll_local_ats() {
                r.invalidate();
            }
            r.frame(0.);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    #[test]
    #[ignore = "Requires explicit local ATS authorization, native auth and foreground fixture bridge"]
    fn actual_native_controls_require_both_approvals_and_close_the_owned_context() {
        assert_eq!(std::env::var("TARA_ACCEPT_NATIVE_ATS").as_deref(), Ok("1"));
        assert!(enabled());
        let path = std::env::temp_dir().join(format!(
            "tara-native-ats-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut state = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut facts: [String; crate::job_store::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Recovered".into();
        facts[1] = "synthetic-recovery@example.invalid".into();
        state
            .store
            .as_mut()
            .unwrap()
            .save_candidate(None, facts)
            .unwrap();
        let file = path.with_extension("pdf");
        std::fs::write(&file, include_bytes!("../assets/tools/resume-fixture.pdf")).unwrap();
        let store = state.store.as_mut().unwrap();
        store
            .import_library(0, crate::library::read(&file, false).unwrap())
            .unwrap();
        let id = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, id).unwrap();
        state.open_library();
        let mut r = Runtime::new(
            state,
            |s: &State, _: &mut rune::Cx<State>| card(s, &s.appearance.kit(false)),
            (800., 2400.),
            Env::new(false, 1.),
        );
        r.frame(0.);
        click(&mut r, "local-ats-detect");
        wait(&mut r);
        assert_eq!(r.state.local_ats.phase, "detected");
        for (i, value) in [
            "Synthetic",
            "Recovered",
            "synthetic-recovery@example.invalid",
            "",
            "",
            "",
            "",
            "Test authorization only",
            "no",
            "",
        ]
        .iter()
        .enumerate()
        {
            if i < 3 {
                click(&mut r, &format!("local-ats-copy-{i}"));
                assert_eq!(r.state.local_ats.answers[i].text, *value);
                continue;
            }
            click(&mut r, &format!("local-ats-answer-{i}"));
            r.key(rune::KeyEvent {
                key: rune::Key::Text(value.to_string().into()),
                mods: Default::default(),
            });
            r.frame(0.);
        }
        click(&mut r, "local-ats-preview");
        assert_eq!(r.state.local_ats.phase, "proposed");
        assert!(!r.state.local_ats.busy());
        click(&mut r, "local-ats-approve");
        wait(&mut r);
        assert_eq!(r.state.local_ats.phase, "reviewed");
        let store = r.state.store.as_ref().unwrap();
        let n: i64 = store
            .connection()
            .query_row(
                "SELECT count(*) FROM local_ats_actions WHERE action='submit'",
                [],
                |v| v.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
        click(&mut r, "local-ats-approve");
        wait(&mut r);
        assert_eq!(r.state.local_ats.phase, "submitted");
        assert!(r.find("local-ats-approve").is_none());
        println!("NATIVE_ATS_EVIDENCE {}", r.state.local_ats.notice);
        click(&mut r, "local-ats-close");
        wait(&mut r);
        assert_eq!(r.state.local_ats.phase, "closed");
        drop(r);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
