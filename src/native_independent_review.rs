//! Independent review requirement UI. No trusted independent executor is registered.
use crate::{app::State, security_preflight::independent_action_review as m, workspace::Section};
use rune::TextEdit;
#[derive(Default)]
pub struct Panel {
    pub policy: Option<Option<m::Policy>>,
    pub input: TextEdit,
    pub notice: Option<String>,
    scope: Option<(i64, i64)>,
    review: Option<(m::PolicyReview, String, String)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.review = None;
        self.input.replace_text("");
    }
}
impl State {
    fn independent_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed()
            && self.section == Some(Section::Connectors)
            && !self.current().archived)
            .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn refresh_independent_review(&mut self) {
        let s = (self.active_bot_id(), self.current().id);
        self.independent_review.policy = self
            .store
            .as_ref()
            .and_then(|db| m::policy(db.connection(), s.0).ok());
        if self.independent_review.scope.is_some_and(|v| v != s) {
            self.independent_review.clear();
        }
    }
    pub fn begin_independent_review(&mut self) {
        let Some(s) = self.independent_scope() else {
            return;
        };
        let Some(previous) = &self.independent_review.policy else {
            return;
        };
        let mut candidate = if let Some(p) = previous {
            let mut v = p.clone();
            let Some(next) = v.revision.checked_add(1) else {
                return;
            };
            v.revision = next;
            v
        } else {
            let Some(b) = self.bots.iter().find(|b| b.id != s.0) else {
                self.independent_review.notice=Some("Create a distinct local reviewer identity first. A name alone is not an executor.".into());
                return;
            };
            m::Policy {
                bot: s.0,
                revision: 1,
                reviewer: b.id,
                instructions: "Review exact proposed action; deny unsafe or uncertain actions."
                    .into(),
                operations: vec![],
            }
        };
        candidate.bot = s.0;
        let Ok(raw) = serde_json::to_string_pretty(&candidate) else {
            return;
        };
        self.independent_review.clear();
        self.independent_review.scope = Some(s);
        self.independent_review.input.replace_text(&raw);
    }
    pub fn review_independent_policy(&mut self) {
        self.independent_review.review = None;
        let Some((bot, chat)) = self.independent_scope() else {
            return;
        };
        if self.independent_review.scope != Some((bot, chat)) {
            return;
        }
        let raw = self.independent_review.input.text.clone();
        let result = (|| {
            if raw.len() > 16384 {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let candidate: m::Policy =
                serde_json::from_str(&raw).map_err(|_| rusqlite::Error::InvalidQuery)?;
            if candidate.bot != bot {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let c = self
                .store
                .as_ref()
                .ok_or(rusqlite::Error::InvalidQuery)?
                .connection();
            if m::policy(c, bot).ok().as_ref() != self.independent_review.policy.as_ref() {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let r = m::preview_policy(c, chat, candidate)?;
            let token =
                crate::native_session_auth::nonce().map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok((r, token, raw))
        })();
        match result {
            Ok(v) => {
                self.independent_review.review = Some(v);
                self.independent_review.notice = None;
            }
            Err(_) => {
                self.independent_review.notice =
                    Some("Invalid reviewer identity, policy, revision or queue.".into())
            }
        }
    }
    pub fn confirm_independent_policy(&mut self, token: &str) {
        if self
            .independent_review
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, raw) = self.independent_review.review.take().unwrap();
        let Some((bot, chat)) = self.independent_scope() else {
            return;
        };
        if self.independent_review.scope != Some((bot, chat))
            || self.independent_review.input.text != raw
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
            .intelligence_write(|tx| m::apply_policy(tx, bot, chat, &r));
        self.independent_review.notice=Some(if result.is_ok(){"Exact requirement saved; queued approvals invalidated. Covered actions are blocked until a real trusted independent reviewer is available."}else{"Policy or queue changed; review again."}.into());
        self.independent_review.clear();
        self.refresh_runs();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c=rune::col().gap(6.).w_full().key("independent-review-panel").child(rune::text("Independent action review — unavailable executor").font(k.ty.ui_medium).color(k.c.text_base)).child(rune::text("A local identity is not proof of independent execution. No trusted reviewer adapter is registered. Requiring review blocks covered approvals/claims; it never approves an action. Removing this extra requirement does not bypass existing approval, connector, safety or local preflight gates.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
    let Some(scope) = s.independent_scope() else {
        return c;
    };
    if let Some(n) = &s.independent_review.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    let Some(p) = &s.independent_review.policy else {
        return c.child(
            rune::text("Policy unavailable; covered operation gate fails closed.")
                .font(k.ty.small)
                .color(k.c.text_base),
        );
    };
    c = c
        .child(
            rune::text(format!("Current independent requirement: {:?}", p))
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        )
        .child(
            Button::new("Review independent-review requirement")
                .variant(ButtonVariant::Outline)
                .on_press(State::begin_independent_review)
                .build(k)
                .key("independent-review-new"),
        );
    if s.independent_review.scope == Some(scope) {
        c=c.child(TextInput::new(&s.independent_review.input).label("Exact policy JSON: distinct reviewer ID, instructions and sorted operation keys").width(None).height(160.).on_edit(|s:&mut State|&mut s.independent_review.input).build(k).key("independent-review-input"))
 .child(Button::new("Review policy and affected queue").on_press(State::review_independent_policy).build(k).key("independent-review-preview"))
 .child(Button::new("Discard policy draft").on_press(|s:&mut State|s.independent_review.clear()).build(k));
        if let Some((r, t, _)) = &s.independent_review.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(format!(
                        "Exact candidate {:?}\nInvalidated queued tools: {:?}",
                        r.candidate(),
                        r.affected_queue()
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere()
                    .color(k.c.text_base),
                )
                .child(
                    Button::new("Apply exact reviewed requirement")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_independent_policy(&token))
                        .build(k)
                        .key("independent-review-save"),
                );
        }
    }
    c
}
