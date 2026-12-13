//! Native reviewed DENY-only policies, not an execution grant.
use crate::{
    app::State, custom_safety_rule_store as m, custom_safety_rules as rules, workspace::Section,
};
use rune::TextEdit;
#[derive(Default)]
pub struct Panel {
    pub policy: Option<rules::Policy>,
    pub input: TextEdit,
    pub notice: Option<String>,
    scope: Option<(i64, i64)>,
    review: Option<(m::Review, String)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.review = None;
        self.input.replace_text("");
    }
}
impl State {
    fn safety_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed()
            && self.section == Some(Section::Connectors)
            && !self.current().archived)
            .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn refresh_custom_safety(&mut self) {
        let bot = self.active_bot_id();
        self.custom_safety.policy = self
            .store
            .as_ref()
            .and_then(|db| m::policy(db.connection(), bot).ok());
        if self
            .custom_safety
            .scope
            .is_some_and(|s| s != (bot, self.current().id))
        {
            self.custom_safety.clear();
        }
    }
    pub fn begin_custom_safety(&mut self) {
        let Some(s) = self.safety_scope() else {
            return;
        };
        let Some(p) = self.custom_safety.policy.as_ref().filter(|p| p.bot == s.0) else {
            return;
        };
        let Ok(raw) = serde_json::to_string_pretty(&p.rules) else {
            return;
        };
        self.custom_safety.clear();
        self.custom_safety.scope = Some(s);
        self.custom_safety.input.replace_text(&raw);
    }
    pub fn review_custom_safety(&mut self) {
        self.custom_safety.review = None;
        let Some((bot, chat)) = self.safety_scope() else {
            return;
        };
        if self.custom_safety.scope != Some((bot, chat)) {
            return;
        }
        let Some(p) = &self.custom_safety.policy else {
            return;
        };
        let raw = self.custom_safety.input.text.clone();
        let result = rules::parse_rules(&raw)
            .and_then(|r| m::preview(self.store.as_ref().unwrap().connection(), bot, chat, p, r));
        match result {
            Ok(r) => {
                self.custom_safety.review = Some((r, raw));
                self.custom_safety.notice = None;
            }
            Err(_) => {
                self.custom_safety.notice =
                    Some("Invalid rules or stale policy/queue. No change.".into())
            }
        }
    }
    pub fn confirm_custom_safety(&mut self, nonce: &str) {
        if self
            .custom_safety
            .review
            .as_ref()
            .is_none_or(|(r, _)| r.nonce() != nonce)
        {
            return;
        }
        let (r, raw) = self.custom_safety.review.take().unwrap();
        let Some((bot, chat)) = self.safety_scope() else {
            return;
        };
        if self.custom_safety.scope != Some((bot, chat))
            || self.custom_safety.input.text != raw
            || self.custom_safety.policy.as_ref() != Some(r.expected())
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
            .intelligence_write(|tx| m::apply_reviewed(tx, bot, chat, &r, nonce));
        self.custom_safety.notice=Some(if result.is_ok(){"Exact reviewed restrictions saved. Queued approvals invalidated; no authority granted."}else{"Policy or queue changed; review again."}.into());
        self.custom_safety.clear();
        self.refresh_runs();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c=rune::col().gap(6.).w_full().key("custom-safety-panel").child(rune::text("Custom safety rules — additional DENY only").font(k.ty.ui_medium).color(k.c.text_base)).child(rune::text("Seven durable registered tool actions only. These rules cannot grant access, override approval, cancel running effects, or enforce browser/OS isolation. Every change cancels/revokes all queued registered tools for this agent.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
    let Some(scope) = s.safety_scope() else {
        return c;
    };
    if let Some(n) = &s.custom_safety.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    let Some(p) = s.custom_safety.policy.as_ref().filter(|p| p.bot == scope.0) else {
        return c.child(
            rune::text("Policy unavailable; covered operations denied.")
                .font(k.ty.small)
                .color(k.c.text_base),
        );
    };
    c = c
        .child(
            rune::text(format!("Revision {} · {:?}", p.revision, p.rules))
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        )
        .child(
            Button::new("Edit custom deny rules")
                .variant(ButtonVariant::Outline)
                .on_press(State::begin_custom_safety)
                .build(k)
                .key("custom-safety-new"),
        );
    if s.custom_safety.scope == Some(scope) {
        c=c.child(rune::text("Example: [{\"id\":1,\"action\":\"open_app\",\"effect\":\"deny\",\"resource\":{\"kind\":\"launcher\",\"launcher\":\"calculator\"}}]. Empty array removes additional restrictions only; all mandatory gates remain.").font(k.ty.small).wrap_anywhere().color(k.c.text_base))
 .child(TextInput::new(&s.custom_safety.input).label("Typed deny rules JSON").width(None).height(160.).on_edit(|s:&mut State|&mut s.custom_safety.input).build(k).key("custom-safety-input"))
 .child(Button::new("Review exact policy replacement").on_press(State::review_custom_safety).build(k).key("custom-safety-review"))
 .child(Button::new("Discard rule draft").on_press(|s:&mut State|s.custom_safety.clear()).build(k));
        if let Some((r, _)) = &s.custom_safety.review {
            let token = r.nonce().to_owned();
            c=c.child(rune::text(format!("Before {:?}\nAfter {:?}\nChat {} · pause revision {}\nAll invalidated queued tools: {:?}",r.expected(),r.candidate(),r.chat(),r.pause_revision(),r.invalidated())).font(k.ty.small).wrap_anywhere().color(k.c.text_base))
 .child(Button::new("Apply exact reviewed deny rules").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_custom_safety(&token)).build(k).key("custom-safety-save"));
        }
    }
    c
}
