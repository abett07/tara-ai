//! Exact same-agent, originating-chat follow-up drafts. No send or resolution authority.
use crate::{
    app::State,
    commitment_record::{CommitmentRecord, CommitmentState},
    document_block_model::{BlockKind, Document, DocumentBlock},
    project_record::{ProjectRecord, ProjectState},
    structured_store::{self, Content},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Review {
    bot: i64,
    chat: i64,
    project: ProjectRecord,
    commitment: CommitmentRecord,
    raw: String,
    content: Content,
}
fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    p: &ProjectRecord,
    m: &CommitmentRecord,
    raw: &str,
) -> rusqlite::Result<Review> {
    if !crate::domain_revision_store::owned(c, bot, chat)?
        || p.key.owner_agent != bot
        || p.state != ProjectState::Active
        || m.key.agent != bot
        || m.key.source_chat != chat
        || m.state != CommitmentState::Open
        || raw.trim() != raw
        || raw.is_empty()
        || raw.len() > 2000
        || !crate::intelligence::safe_text(raw)
        || !crate::intelligence::safe_identity(raw)
    {
        return Err(invalid());
    }
    let projects = crate::project_store::list(c, bot)?;
    if !projects
        .iter()
        .any(|v| v.record == *p && v.commitments.contains(m))
    {
        return Err(invalid());
    }
    let body=serde_json::json!({"kind":"local_commitment_followup","owner_agent":bot,"origin_chat":chat,"project_id":p.key.id,"project_revision":p.key.revision,"project_title":p.title,"commitment_id":m.key.id,"commitment_revision":m.key.revision,"statement":m.statement,"due_utc_epoch":m.due,"state_at_review":"open","draft_digest":crate::library::digest(raw.as_bytes())}).to_string();
    let content=Content::Document(Document{title:format!("Follow-up · responsibility #{}",m.key.id),blocks:vec![
        DocumentBlock{id:1,kind:BlockKind::Paragraph,text:"LOCAL DRAFT ONLY — not sent; no inferred resolution. Historical snapshot; recheck responsibility before use.".into()},
        DocumentBlock{id:2,kind:BlockKind::Paragraph,text:body},
        DocumentBlock{id:3,kind:BlockKind::Paragraph,text:raw.into()}]});
    content.validate().map_err(|_| invalid())?;
    if structured_store::list(c, bot)?
        .iter()
        .any(|v| v.content == content)
    {
        return Err(invalid());
    }
    Ok(Review {
        bot,
        chat,
        project: p.clone(),
        commitment: m.clone(),
        raw: raw.into(),
        content,
    })
}
fn save(tx: &Transaction<'_>, r: &Review) -> rusqlite::Result<()> {
    if preview(tx, r.bot, r.chat, &r.project, &r.commitment, &r.raw)? != *r {
        return Err(invalid());
    }
    structured_store::save(tx, r.bot, r.chat, None, &r.content)
}
#[derive(Default)]
pub struct Panel {
    pub input: TextEdit,
    selection: Option<(i64, i64, ProjectRecord, CommitmentRecord)>,
    review: Option<(Review, String, Instant)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.selection = None;
        self.review = None;
        self.input.replace_text("");
    }
}
impl State {
    fn followup_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed() && self.section == Some(Section::Goals) && !self.current().archived)
            .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn begin_commitment_followup(&mut self, p: &ProjectRecord, m: &CommitmentRecord) {
        self.commitment_followup.clear();
        let Some((bot, chat)) = self.followup_scope() else {
            return;
        };
        if m.key.source_chat != chat
            || !self
                .projects
                .iter()
                .any(|v| v.record == *p && v.commitments.contains(m))
            || p.state != ProjectState::Active
            || m.state != CommitmentState::Open
        {
            return;
        }
        self.commitment_followup.selection = Some((bot, chat, p.clone(), m.clone()));
        self.commitment_followup.input.replace_text(&format!(
            "Following up on: {}. Please confirm the current status and next step.",
            m.statement
        ));
        self.project_notice = None;
    }
    pub fn review_commitment_followup(&mut self) {
        self.commitment_followup.review = None;
        let Some((bot, chat)) = self.followup_scope() else {
            return;
        };
        let Some((b, c, p, m)) = &self.commitment_followup.selection else {
            return;
        };
        if (*b, *c) != (bot, chat) {
            return;
        }
        let Some(db) = &self.store else {
            return;
        };
        match preview(db.connection(),bot,chat,p,m,&self.commitment_followup.input.text).and_then(|r|Ok((r,crate::native_session_auth::nonce().map_err(|_|invalid())?,Instant::now()+Duration::from_secs(300)))){
            Ok(r)=>{self.commitment_followup.review=Some(r);self.project_notice=None;}
            Err(_)=>self.project_notice=Some("Follow-up review rejected: check the current open responsibility, exact originating chat, draft or duplicate.".into()),
        }
    }
    pub fn confirm_commitment_followup(&mut self, token: &str) {
        if self
            .commitment_followup
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, until) = self.commitment_followup.review.take().unwrap();
        if Instant::now() >= until
            || self.followup_scope() != Some((r.bot, r.chat))
            || self.commitment_followup.input.text != r.raw
            || self.commitment_followup.selection.as_ref()
                != Some(&(r.bot, r.chat, r.project.clone(), r.commitment.clone()))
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
        self.project_notice=Some(if result.is_ok(){"Reviewed follow-up saved as a local document in Spaces. Nothing sent; responsibility remains open."}else{"Responsibility or project changed; follow-up not saved."}.into());
        if result.is_ok() {
            self.commitment_followup.clear();
        }
        self.refresh_projects();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit, p: &ProjectRecord, m: &CommitmentRecord) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .w_full()
        .gap(6.)
        .key(format!("followup-panel-{}", m.key.id));
    let Some((bot, chat)) = s.followup_scope() else {
        return c;
    };
    if p.state != ProjectState::Active
        || m.state != CommitmentState::Open
        || m.key.source_chat != chat
    {
        return c;
    }
    let ps = p.clone();
    let ms = m.clone();
    c = c.child(
        Button::new("Draft local follow-up")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut State| s.begin_commitment_followup(&ps, &ms))
            .build(k)
            .key(format!("followup-open-{}", m.key.id)),
    );
    let panel = &s.commitment_followup;
    if panel.selection.as_ref() == Some(&(bot, chat, p.clone(), m.clone())) {
        c=c.child(rune::text("Edit a local follow-up for this exact open responsibility. Nothing is sent or marked resolved.").font(k.ty.small).color(k.c.text_base).wrap_anywhere())
        .child(TextInput::new(&panel.input).label("Follow-up draft").width(None).height(100.).on_edit(|s:&mut State|&mut s.commitment_followup.input).build(k).key("followup-input"))
        .child(Button::new("Review exact follow-up").on_press(State::review_commitment_followup).build(k).key("followup-review"))
        .child(Button::new("Discard follow-up").on_press(|s:&mut State|s.commitment_followup.clear()).build(k));
        if let Some((r, t, _)) = &panel.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(r.content.encode())
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    Button::new("Save reviewed local follow-up")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_commitment_followup(&token))
                        .build(k)
                        .key("followup-confirm"),
                );
        }
    }
    c
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commitment_record::CommitmentAction, goal_tracking::ItemKind, project_record::ProjectEdit,
        storage::Store,
    };
    use rune::{Env, Runtime, accesskit::Action};
    #[test]
    fn sr081_native_followup_exact_review_reopen_and_stale_denial() {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(|| {
                let activate = |r: &mut Runtime<State>, key: &str| {
                    assert!(
                        r.accessibility_action(key, Action::Click, None),
                        "native {key}"
                    );
                    r.frame(0.);
                };
                let dir = std::env::temp_dir().join(format!(
                    "tara-sr081-{}",
                    crate::native_session_auth::nonce().unwrap()
                ));
                std::fs::create_dir(&dir).unwrap();
                let db = dir.join("fixture.sqlite");
                let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
                let (bot, chat) = (state.active_bot_id(), state.current().id);
                let st = state.store.as_mut().unwrap();
                st.intelligence_write(|tx| {
                    crate::project_store::save(
                        tx,
                        bot,
                        chat,
                        None,
                        ProjectEdit {
                            title: "Synthetic project",
                            objective: "Check supplied status",
                            state: ProjectState::Active,
                            due: None,
                        },
                        10,
                    )
                })
                .unwrap();
                let p = crate::project_store::list(st.connection(), bot).unwrap()[0]
                    .record
                    .clone();
                st.intelligence_write(|tx| {
                    crate::project_store::add_item(
                        tx,
                        bot,
                        chat,
                        &p,
                        ItemKind::Commitment,
                        "Confirm receipt",
                        Some(20),
                        10,
                    )
                })
                .unwrap();
                state.open_section(Section::Goals);
                state.refresh_projects();
                let m = state.projects[0].commitments[0].clone();
                let mut r = Runtime::new(
                    state,
                    crate::view::view,
                    (1440., 7000.),
                    Env::new(false, 1.),
                );
                r.frame(0.);
                activate(&mut r, &format!("followup-open-{}", m.key.id));
                r.state
                    .commitment_followup
                    .input
                    .replace_text("Please confirm the receipt and next step.");
                r.invalidate();
                r.frame(0.);
                activate(&mut r, "followup-review");
                assert!(r.find("followup-confirm").is_some());
                assert!(
                    r.state
                        .store
                        .as_ref()
                        .unwrap()
                        .structured_artifacts(bot)
                        .unwrap()
                        .is_empty()
                );
                activate(&mut r, "followup-confirm");
                let docs = r
                    .state
                    .store
                    .as_ref()
                    .unwrap()
                    .structured_artifacts(bot)
                    .unwrap();
                assert_eq!(docs.len(), 1, "{:?}", r.state.project_notice);
                let doc = docs[0].clone();
                assert_eq!(r.state.projects[0].commitments[0], m);
                assert!(r.state.runs.is_empty());
                let c = r.state.store.as_ref().unwrap().connection();
                assert!(
                    preview(
                        c,
                        bot,
                        chat,
                        &p,
                        &m,
                        "Please confirm the receipt and next step."
                    )
                    .is_err()
                );
                assert!(preview(c, bot, chat + 100, &p, &m, "Different draft").is_err());
                activate(&mut r, &format!("followup-open-{}", m.key.id));
                r.state
                    .commitment_followup
                    .input
                    .replace_text("Second synthetic draft.");
                r.invalidate();
                r.frame(0.);
                activate(&mut r, "followup-review");
                assert!(r.find("followup-confirm").is_some());
                let token = r
                    .state
                    .commitment_followup
                    .review
                    .as_ref()
                    .unwrap()
                    .1
                    .clone();
                r.state
                    .store
                    .as_mut()
                    .unwrap()
                    .intelligence_write(|tx| {
                        crate::project_store::change_commitment(
                            tx,
                            bot,
                            p.key.id,
                            &m,
                            CommitmentAction::Resolve,
                            30,
                        )
                    })
                    .unwrap();
                r.state.confirm_commitment_followup(&token);
                assert_eq!(
                    r.state
                        .store
                        .as_ref()
                        .unwrap()
                        .structured_artifacts(bot)
                        .unwrap()
                        .len(),
                    1
                );
                drop(r);
                let state = State::from_store(Store::open(&db).unwrap()).unwrap();
                assert_eq!(
                    state
                        .store
                        .as_ref()
                        .unwrap()
                        .structured_artifacts(bot)
                        .unwrap()[0],
                    doc
                );
                assert!(state.runs.is_empty());
                if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
                    std::fs::write(
                        std::path::PathBuf::from(e).join("sr081-followup.json"),
                        doc.content.encode(),
                    )
                    .unwrap();
                }
                drop(state);
                std::fs::remove_dir_all(dir).unwrap();
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
