//! Explicit local inventory inspection, separate from authority to execute.
use crate::{app::State, skill_metadata as m, workspace::Section};
use rune::TextEdit;
use std::path::Path;
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    root: String,
    registrations: Vec<m::InstalledRegistration>,
}
#[derive(Default)]
pub struct Panel {
    pub input: TextEdit,
    pub notice: Option<String>,
    pub identities: Vec<m::InstalledIdentity>,
    scope: Option<(i64, i64)>,
    review: Option<(Inventory, String, String, std::time::Instant)>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.review = None;
        self.identities.clear();
        self.input.replace_text("");
    }
}
impl State {
    fn installed_scope(&self) -> Option<(i64, i64)> {
        (self.live_allowed() && self.section == Some(Section::Goals) && !self.current().archived)
            .then(|| (self.active_bot_id(), self.current().id))
    }
    pub fn begin_installed_inventory(&mut self) {
        let Some(s) = self.installed_scope() else {
            return;
        };
        self.installed_skills.clear();
        self.installed_skills.scope = Some(s);
        self.installed_skills
            .input
            .replace_text(r#"{"root":"","registrations":[]}"#);
    }
    pub fn review_installed_inventory(&mut self) {
        self.installed_skills.review = None;
        self.installed_skills.identities.clear();
        let Some(s) = self.installed_scope() else {
            return;
        };
        if self.installed_skills.scope != Some(s) {
            return;
        }
        let raw = self.installed_skills.input.text.clone();
        let result = (|| {
            if raw.len() > 65536 {
                return Err(());
            }
            let v: Inventory = serde_json::from_str(&raw).map_err(|_| ())?;
            if v.root.len() > 4096
                || !Path::new(&v.root).is_absolute()
                || v.registrations.is_empty()
                || v.registrations.len() > m::MAX_INSTALLED_SKILLS
                || v.registrations.iter().any(|r| r.owner != s.0)
            {
                return Err(());
            }
            let token = crate::native_session_auth::nonce().map_err(|_| ())?;
            Ok((
                v,
                token,
                raw,
                std::time::Instant::now() + std::time::Duration::from_secs(300),
            ))
        })();
        match result {
            Ok(v) => {
                self.installed_skills.review = Some(v);
                self.installed_skills.notice = None;
            }
            Err(_) => {
                self.installed_skills.notice = Some(
                    "Supply an explicit absolute local root and exact owner registrations.".into(),
                )
            }
        }
    }
    pub fn inspect_installed_inventory(&mut self, token: &str) {
        if self
            .installed_skills
            .review
            .as_ref()
            .is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (r, _, raw, until) = self.installed_skills.review.take().unwrap();
        self.installed_skills.identities.clear();
        let Some((bot, chat)) = self.installed_scope() else {
            return;
        };
        if self.installed_skills.scope != Some((bot, chat))
            || self.installed_skills.input.text != raw
            || std::time::Instant::now() >= until
        {
            return;
        }
        if !self.store.as_ref().is_some_and(|db| {
            crate::domain_revision_store::owned(db.connection(), bot, chat).unwrap_or(false)
                && crate::dispatch_pause::get(db.connection()).is_ok_and(|p| !p.paused)
        }) {
            return;
        }
        // The only filesystem read is the explicitly reviewed bounded inventory.
        // No registry is inferred from the selected directory or skill instructions.
        match m::discover_installed(Path::new(&r.root), &r.registrations) {
            Ok(v) => {
                self.installed_skills.identities = v.iter().map(|s| s.identity().clone()).collect();
                self.installed_skills.notice=Some("Exact installed metadata verified at inspection. No trusted runner registered; invocation unavailable.".into());
            }
            Err(_) => {
                self.installed_skills.notice = Some(
                    "Inventory unavailable, changed, unsafe path or hash mismatch; no invocation."
                        .into(),
                )
            }
        }
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c=rune::col().gap(6.).w_full().key("installed-skills-panel").child(rune::text("Installed local skills — inspection only").font(k.ty.ui_medium).color(k.c.text_base)).child(rune::text("Explicit local root and exact registered file hashes only. No recursive scanning, install, promotion, shell, provider call or runner execution. SkillLens remains inactive.").font(k.ty.small).wrap_anywhere().color(k.c.text_base));
    let Some(scope) = s.installed_scope() else {
        return c;
    };
    if let Some(n) = &s.installed_skills.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .wrap_anywhere()
                .color(k.c.text_base),
        );
    }
    c = c.child(
        Button::new("Inspect explicit local skill inventory")
            .variant(ButtonVariant::Outline)
            .on_press(State::begin_installed_inventory)
            .build(k)
            .key("installed-skills-new"),
    );
    if s.installed_skills.scope == Some(scope) {
        c=c.child(rune::text("Registration fields: id, version, directory (immediate child), source, owner and sha256 of exact SKILL.md. Inspection is not execution authority.").font(k.ty.small).wrap_anywhere().color(k.c.text_base))
 .child(TextInput::new(&s.installed_skills.input).label("Exact local inventory JSON").width(None).height(140.).on_edit(|s:&mut State|&mut s.installed_skills.input).build(k).key("installed-skills-input"))
 .child(Button::new("Review exact local read").on_press(State::review_installed_inventory).build(k).key("installed-skills-review"))
 .child(Button::new("Discard inspection").on_press(|s:&mut State|s.installed_skills.clear()).build(k));
        if let Some((r, t, _, _)) = &s.installed_skills.review {
            let token = t.clone();
            c = c
                .child(
                    rune::text(format!(
                        "Read only the listed SKILL.md files under {}. Registrations: {:?}",
                        r.root, r.registrations
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere()
                    .color(k.c.text_base),
                )
                .child(
                    Button::new("Inspect exact reviewed inventory")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.inspect_installed_inventory(&token))
                        .build(k)
                        .key("installed-skills-inspect"),
                );
        }
        for r in &s.installed_skills.identities {
            c=c.child(rune::text(format!("Historical inspected identity: {} v{} · owner {} · {} · SHA-256 {} · source {}",r.id,r.version,r.owner,r.path,r.sha256,r.source)).font(k.ty.small).wrap_anywhere().color(k.c.text_base));
        }
        if !s.installed_skills.identities.is_empty() {
            c=c.child(rune::text("Invocation blocked: no accepted bounded local runner registration. An inspected file or text is not a runnable skill.").font(k.ty.small).wrap_anywhere().color(k.c.text_base).key("installed-skills-blocked"));
        }
    }
    c
}
