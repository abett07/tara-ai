//! Three-column Agent Builder layout derived only from the local draft.
//!
//! The orbit is a presentation model: it never creates, grants or saves an
//! agent. Every row is derived from the same `Panel` fields the reviewed
//! preview uses, so the columns cannot disagree with the proposal. The
//! only external handoff is the typed `OpenWebsite` action: it stages the
//! existing `open_website` run operation for approval, and only for an
//! exact https origin pinned in the browser-agent egress allowlist
//! (default deny). Staging itself performs no network or launch.
use crate::agent_builder::Panel;

pub const COLUMNS: usize = 3;
const MAX_TOOL_ROWS: usize = 6;
const MAX_OBJECTIVE: usize = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub key: &'static str,
    pub title: &'static str,
    pub rows: Vec<String>,
    pub empty: &'static str,
}

/// Bounded excerpt that keeps a single line shape and never splits a
/// multi-byte character.
fn excerpt(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= MAX_OBJECTIVE {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(MAX_OBJECTIVE).collect();
    out.push('…');
    out
}

pub fn columns(panel: &Panel) -> [Column; COLUMNS] {
    let name = excerpt(&panel.name.text);
    let objective = excerpt(&panel.objective.text);
    let identity = Column {
        key: "orbit-identity",
        title: "Identity",
        rows: [
            (!name.is_empty()).then(|| format!("Name · {name}")),
            (!objective.is_empty()).then(|| format!("Objective · {objective}")),
            (!panel.instructions.text.trim().is_empty()).then(|| "Instructions · present".into()),
        ]
        .into_iter()
        .flatten()
        .collect(),
        empty: "Add a name and objective.",
    };
    let tools = panel
        .tools
        .text
        .split(',')
        .map(str::trim)
        .filter(|tool| !tool.is_empty())
        .take(MAX_TOOL_ROWS)
        .map(|tool| format!("Proposed · {}", excerpt(tool)))
        .collect::<Vec<_>>();
    let capabilities = Column {
        key: "orbit-capabilities",
        title: "Capabilities",
        rows: tools,
        empty: "No proposed capabilities. Proposals never grant access.",
    };
    let schedule = panel.schedule.text.trim();
    let review = if panel.review.is_some() {
        "Review prepared; confirm separately."
    } else {
        "Review not prepared."
    };
    let schedule_column = Column {
        key: "orbit-schedule",
        title: "Schedule & review",
        rows: [
            (!schedule.is_empty()).then(|| format!("Schedule · {}", excerpt(schedule))),
            Some(review.to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect(),
        empty: "",
    };
    [identity, capabilities, schedule_column]
}

/// Deterministic progress label for the header: complete columns over three.
pub fn progress(panel: &Panel) -> String {
    let done = columns(panel)
        .iter()
        .filter(|column| !column.rows.is_empty())
        .count();
    format!("{done}/{COLUMNS} panels with information · not an execution or deployment status")
}

/// Typed local Orbit handoff. Staging does not send a message, create a
/// run, approve a tool or deploy a routine. The existing composer and
/// durable reviewed-run/schedule paths are the only execution authority.
#[derive(Default)]
pub struct ActionPanel {
    pub scope: Option<(i64, i64)>,
    pub text: rune::TextEdit,
    pub notice: Option<&'static str>,
}
#[derive(Clone, Copy)]
pub enum Action {
    Message,
    Clarification,
    LocalNote,
    ScheduledNote,
    OpenWebsite,
}

/// Typed external handoff target. Constructible only for an https URL
/// whose exact origin is pinned in the browser egress allowlist
/// (`allowed_origins`); an empty or non-matching allowlist denies by
/// default. No credentials, query or fragment are accepted, so the
/// staged command shows the exact destination that approval covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWebsite {
    origin: String,
    url: String,
}
impl OpenWebsite {
    pub fn pinned(raw: &str, allowed_origins: &[String]) -> Option<Self> {
        if raw.len() > 1000 {
            return None;
        }
        let url = crate::tools::website(raw)?;
        if url.query().is_some() || url.fragment().is_some() {
            return None;
        }
        let host = url.host_str()?;
        let origin = match url.port() {
            Some(port) => format!("https://{host}:{port}"),
            None => format!("https://{host}"),
        };
        // Exact-origin pin only: IP literals, punycode, subdomains and
        // unlisted origins all fail closed here.
        let origin = crate::browser_worker::normalize_allowed_origin(&origin)?;
        if !crate::browser_worker::origin_allowlisted(allowed_origins, &origin, url.as_str()) {
            return None;
        }
        Some(Self {
            origin,
            url: url.to_string(),
        })
    }
    pub fn origin(&self) -> &str {
        &self.origin
    }
    pub fn url(&self) -> &str {
        &self.url
    }
    /// Existing reviewed command for the `open_website` run operation.
    pub fn command(&self) -> String {
        format!("/open-web {}", self.url)
    }
}
impl crate::app::State {
    pub fn open_orbit_actions(&mut self) {
        if self.dialog != crate::app::Dialog::BotDetails
            || self.current().archived
            || !self.live_allowed()
        {
            return;
        }
        self.orbit_action = ActionPanel {
            scope: Some((self.active_bot_id(), self.current().id)),
            ..Default::default()
        };
    }
    pub fn stage_orbit_action(&mut self, owner: i64, chat: i64, kind: Action) {
        // Egress policy source for the external handoff: the reviewed
        // browser-worker settings allowlist. Missing, malformed or
        // expired settings yield no pinned origins (default deny).
        let allowed_origins = if matches!(kind, Action::OpenWebsite) {
            crate::browser_dispatch::browser_settings_path()
                .and_then(|path| crate::browser_dispatch::load_browser_settings(&path))
                .map(|settings| settings.allowed_origins)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.stage_orbit_action_with_origins(owner, chat, kind, &allowed_origins);
    }
    pub(crate) fn stage_orbit_action_with_origins(
        &mut self,
        owner: i64,
        chat: i64,
        kind: Action,
        allowed_origins: &[String],
    ) {
        let scope = (owner, chat);
        if self.dialog != crate::app::Dialog::BotDetails
            || self.orbit_action.scope != Some(scope)
            || (self.active_bot_id(), self.current().id) != scope
            || self.current().archived
            || !self.live_allowed()
            || self.dispatch_is_paused()
            || self.busy()
        {
            return;
        }
        let raw = self.orbit_action.text.text.trim();
        if raw.is_empty()
            || raw.len() > 1000
            || raw.starts_with('/')
            || raw.chars().any(char::is_control)
            || !crate::intelligence::safe_identity(raw)
        {
            self.orbit_action.notice = Some(
                "Enter a nonsecret single-line task within 1000 bytes. Commands are not accepted.",
            );
            return;
        }
        if !self.current().draft.text.trim().is_empty() {
            self.orbit_action.notice =
                Some("Existing chat draft kept. Clear or send it before preparing another action.");
            return;
        }
        let command = match kind {
            Action::Message => raw.to_owned(),
            Action::Clarification => format!("Clarification requested: {raw}"),
            Action::LocalNote => format!("/note {raw}"),
            Action::ScheduledNote => format!("/schedule 60 note: {raw}"),
            Action::OpenWebsite => match OpenWebsite::pinned(raw, allowed_origins) {
                Some(target) => target.command(),
                None => {
                    self.orbit_action.notice = Some(
                        "Open website needs an exact https origin pinned in the browser egress allowlist. Unpinned origins are denied; nothing was staged.",
                    );
                    return;
                }
            },
        };
        self.orbit_action = Default::default();
        self.prepare_tool(&command);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use rune::TextEdit;

    fn panel(name: &str, objective: &str, tools: &str, schedule: &str) -> Panel {
        let mut p = Panel::default();
        p.name = TextEdit::default();
        p.name.replace_text(name);
        p.objective.replace_text(objective);
        p.tools.replace_text(tools);
        p.schedule.replace_text(schedule);
        p
    }

    #[inline(never)]
    fn reopen(path: &std::path::Path) -> Box<crate::app::State> {
        Box::new(crate::app::State::from_store(crate::storage::Store::open(path).unwrap()).unwrap())
    }
    #[test]
    fn orbit_local_note_uses_selected_chat_review_and_durable_execution() {
        use crate::runs::{Decision, Execution, Operation, Status};
        let path = std::env::temp_dir().join(format!(
            "tara-orbit-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = reopen(&path);
        s.start_bot();
        s.bot_name.replace_text("Orbit QA");
        s.create_bot();
        s.checkpoint();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        assert_ne!(owner, 0);
        s.bot_details();
        s.open_orbit_actions();
        s.orbit_action
            .text
            .replace_text("Selected agent synthetic note");
        s.stage_orbit_action(0, chat, Action::LocalNote);
        assert!(s.current().draft.text.is_empty());
        s.stage_orbit_action(owner, chat, Action::LocalNote);
        assert_eq!(
            s.current().draft.text,
            "/note Selected agent synthetic note"
        );
        assert!(s.runs.is_empty());
        assert!(s.send_draft());
        let r = s.runs[0].clone();
        assert_eq!(
            (r.bot, r.chat, r.operation, r.status),
            (owner, chat, Operation::DraftNote, Status::AwaitingApproval)
        );
        let store = s.store.as_mut().unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        assert!(store.decide_run(0, &r, Decision::Approve).is_err());
        store.decide_run(owner, &r, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        drop(s);
        let s = reopen(&path);
        assert_eq!(s.runs.len(), 1);
        assert_eq!(s.runs[0].status, Status::Completed);
        assert_eq!(
            s.runs[0].result.as_deref(),
            Some("Selected agent synthetic note")
        );
        assert_eq!((s.runs[0].bot, s.runs[0].chat), (owner, chat));
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn open_website_requires_exact_pinned_origin_default_deny() {
        let allowed = vec!["https://example.com".to_owned()];
        let target = OpenWebsite::pinned("https://example.com/", &allowed).unwrap();
        assert_eq!(target.origin(), "https://example.com");
        assert_eq!(target.url(), "https://example.com/");
        assert_eq!(target.command(), "/open-web https://example.com/");
        assert!(OpenWebsite::pinned("https://example.com/docs", &allowed).is_some());
        // Default deny: no pinned origin, no staging target.
        assert!(OpenWebsite::pinned("https://example.com/", &[]).is_none());
        for bad in [
            "http://example.com/",
            "https://sub.example.com/",
            "https://example.com.evil.test/",
            "https://user:pass@example.com/",
            "https://example.com/?q=1",
            "https://example.com/#frag",
            "https://example.com:8443/",
            "http://127.0.0.1:18099/",
            "https://127.0.0.1/",
            "example.com",
            "/open-web https://example.com/",
        ] {
            assert!(OpenWebsite::pinned(bad, &allowed).is_none(), "{bad}");
        }
    }
    #[test]
    fn orbit_open_website_stages_pinned_origin_for_approval_without_sending() {
        use crate::runs::{Decision, Execution, Operation, Status};
        let path = std::env::temp_dir().join(format!(
            "tara-orbit-web-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = reopen(&path);
        s.start_bot();
        s.bot_name.replace_text("Orbit Web QA");
        s.create_bot();
        s.checkpoint();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        s.bot_details();
        s.open_orbit_actions();
        s.orbit_action.text.replace_text("https://example.com/");
        // Unpinned (default deny): nothing staged, no run, notice shown.
        s.stage_orbit_action_with_origins(owner, chat, Action::OpenWebsite, &[]);
        assert!(s.current().draft.text.is_empty());
        assert!(s.orbit_action.notice.is_some());
        assert!(s.runs.is_empty());
        // Exact pinned origin: staged into the composer only, not sent.
        let allowed = vec!["https://example.com".to_owned()];
        s.stage_orbit_action_with_origins(owner, chat, Action::OpenWebsite, &allowed);
        assert_eq!(s.current().draft.text, "/open-web https://example.com/");
        assert!(s.runs.is_empty());
        // Sending creates the existing open_website run awaiting approval;
        // it does not launch anything before that approval.
        assert!(s.send_draft());
        let r = s.runs[0].clone();
        assert_eq!(
            (r.bot, r.chat, r.operation, r.status),
            (
                owner,
                chat,
                Operation::OpenWebsite,
                Status::AwaitingApproval
            )
        );
        assert_eq!(r.payload, "https://example.com/");
        let store = s.store.as_mut().unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        store.decide_run(owner, &r, Decision::Deny).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        drop(s);
        let s = reopen(&path);
        assert_eq!(s.runs.len(), 1);
        assert_eq!(s.runs[0].status, Status::Denied);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn columns_are_derived_and_bounded() {
        let p = panel(
            "Researcher",
            "Summarise public sources",
            "draft_note, reason, open_website",
            "Weekdays",
        );
        let c = columns(&p);
        assert_eq!(c.len(), COLUMNS);
        assert_eq!(c[0].rows[0], "Name · Researcher");
        assert_eq!(c[1].rows.len(), 3);
        assert_eq!(c[2].rows.len(), 2);
        assert!(progress(&p).starts_with("3/3"));
        assert_eq!(
            c.iter().map(|c| c.key).collect::<Vec<_>>(),
            vec!["orbit-identity", "orbit-capabilities", "orbit-schedule"]
        );
    }

    #[test]
    fn empty_draft_reports_empty_columns_without_inventing_agent_state() {
        let c = columns(&Panel::default());
        assert!(c[0].rows.is_empty());
        assert!(c[1].rows.is_empty());
        assert_eq!(c[2].rows, vec!["Review not prepared."]);
        assert!(progress(&Panel::default()).starts_with("1/3"));
        assert!(!c[1].empty.is_empty());
    }

    #[test]
    fn tool_rows_are_capped_and_whitespace_is_ignored() {
        let p = panel("A", "B", " a , ,b,c,d,e,f,g,h ", "");
        let c = columns(&p);
        assert_eq!(c[1].rows.len(), MAX_TOOL_ROWS);
        assert_eq!(c[1].rows[0], "Proposed · a");
    }

    #[test]
    fn long_objective_is_truncated_on_a_character_boundary() {
        let p = panel("A", &"é".repeat(400), "", "");
        let row = &columns(&p)[0].rows[1];
        assert!(row.ends_with('…'));
        assert!(row.chars().count() <= MAX_OBJECTIVE + 1 + "Objective · ".len());
    }
}
