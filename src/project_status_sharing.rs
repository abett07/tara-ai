//! Explicit read-only cross-agent sharing of title, state and due date.
//! Never inject context or dispatch; edits invalidate the exact grant.
use crate::{
    app::State,
    project_record::{ProjectRecord, ProjectState},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS project_status_grants(id INTEGER PRIMARY KEY AUTOINCREMENT,source INTEGER NOT NULL,recipient INTEGER NOT NULL,project_id INTEGER NOT NULL REFERENCES agent_projects(id),revision INTEGER NOT NULL,revoked INTEGER NOT NULL DEFAULT 0 CHECK(revoked IN(0,1)),CHECK(source<>recipient));CREATE UNIQUE INDEX IF NOT EXISTS project_status_grant_active ON project_status_grants(source,recipient,project_id,revision) WHERE revoked=0;")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub id: i64,
    pub source: i64,
    pub recipient: i64,
    pub project: i64,
    pub revision: i64,
    pub title: Option<String>,
    pub state: Option<ProjectState>,
    pub due: Option<i64>,
    pub revoked: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    project: ProjectRecord,
    recipient: i64,
    chat: i64,
    sequence: i64,
}
fn exists(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)", [id], |r| {
        r.get(0)
    })
}
fn valid_scope(c: &Connection, source: i64, chat: i64) -> rusqlite::Result<bool> {
    Ok(crate::runs::owner_exists(c, source, chat)?
        && !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?)
}
fn sequence(c: &Connection) -> rusqlite::Result<i64> {
    let seq: i64 = c.query_row(
        "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name='project_status_grants'),0)",
        [],
        |r| r.get(0),
    )?;
    if seq < 0
        || seq
            < c.query_row(
                "SELECT COALESCE(max(id),0) FROM project_status_grants",
                [],
                |r| r.get::<_, i64>(0),
            )?
    {
        return Err(invalid());
    }
    Ok(seq)
}
fn preview(
    c: &Connection,
    source: i64,
    chat: i64,
    p: &ProjectRecord,
    recipient: i64,
) -> rusqlite::Result<Preview> {
    if source != p.key.owner_agent
        || source == recipient
        || recipient < 0
        || !valid_scope(c, source, chat)?
        || !exists(c, recipient)?
        || !crate::project_store::list(c, source)?
            .iter()
            .any(|v| v.record == *p)
        || !crate::intelligence::safe_text(&p.title)
    {
        return Err(invalid());
    }
    let rows = list(c, source)?;
    let targets = list(c, recipient)?;
    if rows.len() >= 200
        || targets.len() >= 200
        || rows.iter().any(|r| {
            r.source == source
                && r.recipient == recipient
                && r.project == p.key.id
                && r.revision == p.key.revision
                && !r.revoked
        })
    {
        return Err(invalid());
    }
    Ok(Preview {
        project: p.clone(),
        recipient,
        chat,
        sequence: sequence(c)?,
    })
}
fn save(tx: &Transaction<'_>, source: i64, chat: i64, r: &Preview) -> rusqlite::Result<()> {
    if preview(tx, source, chat, &r.project, r.recipient)? != *r {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM project_status_grants WHERE source=? OR recipient=?",
        [source, source],
        |r| r.get(0),
    )?;
    let recipient_count: i64 = tx.query_row(
        "SELECT count(*) FROM project_status_grants WHERE source=? OR recipient=?",
        [r.recipient, r.recipient],
        |r| r.get(0),
    )?;
    if count >= 200 || recipient_count >= 200 {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO project_status_grants(source,recipient,project_id,revision) VALUES(?,?,?,?)",
        params![
            source,
            r.recipient,
            r.project.key.id,
            r.project.key.revision
        ],
    )?;
    if tx.last_insert_rowid() <= r.sequence {
        return Err(invalid());
    }
    Ok(())
}
pub fn list(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Share>> {
    if owner < 0 {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT g.id,g.source,g.recipient,g.project_id,g.revision,g.revoked,p.title,p.state,p.due FROM project_status_grants g LEFT JOIN agent_projects p ON p.id=g.project_id AND p.bot_id=g.source AND p.revision=g.revision AND g.revoked=0 AND EXISTS(SELECT 1 FROM bots WHERE id=g.source) AND EXISTS(SELECT 1 FROM bots WHERE id=g.recipient) WHERE g.source=? OR g.recipient=? ORDER BY g.id DESC LIMIT 201")?;
    let rows = q
        .query_map(params![owner, owner], |r| {
            let state = match r.get::<_, Option<String>>(7)?.as_deref() {
                Some("active") => Some(ProjectState::Active),
                Some("paused") => Some(ProjectState::Paused),
                Some("completed") => Some(ProjectState::Completed),
                None => None,
                _ => return Err(invalid()),
            };
            let row = Share {
                id: r.get(0)?,
                source: r.get(1)?,
                recipient: r.get(2)?,
                project: r.get(3)?,
                revision: r.get(4)?,
                revoked: match r.get::<_, i64>(5)? {
                    0 => false,
                    1 => true,
                    _ => return Err(invalid()),
                },
                title: r.get(6)?,
                state,
                due: r.get(8)?,
            };
            if row.id <= 0
                || row.source < 0
                || row.recipient < 0
                || row.source == row.recipient
                || row.project <= 0
                || row.revision <= 0
                || row.title.is_some() != row.state.is_some()
                || row.title.as_ref().is_some_and(|t| {
                    t.trim().is_empty() || t.len() > 120 || !crate::intelligence::safe_text(t)
                })
                || row.title.is_none() && row.due.is_some()
            {
                return Err(invalid());
            }
            Ok(row)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 200 {
        return Err(invalid());
    }
    Ok(rows)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokePreview {
    share: Share,
    chat: i64,
    sequence: i64,
}
fn preview_revoke(
    c: &Connection,
    owner: i64,
    chat: i64,
    r: &Share,
) -> rusqlite::Result<RevokePreview> {
    if r.source != owner
        || r.revoked
        || !valid_scope(c, owner, chat)?
        || !list(c, owner)?.contains(r)
    {
        return Err(invalid());
    }
    Ok(RevokePreview {
        share: r.clone(),
        chat,
        sequence: sequence(c)?,
    })
}
fn revoke(tx: &Transaction<'_>, owner: i64, chat: i64, r: &RevokePreview) -> rusqlite::Result<()> {
    if preview_revoke(tx, owner, chat, &r.share)? != *r {
        return Err(invalid());
    }
    if tx.execute(
        "UPDATE project_status_grants SET revoked=1 WHERE id=? AND source=? AND revoked=0",
        params![r.share.id, owner],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
#[derive(Default)]
pub struct Panel {
    pub rows: Vec<Share>,
    pub target: TextEdit,
    pub selected: Option<ProjectRecord>,
    pub review: Option<(Preview, String, Instant)>,
    pub revoke_review: Option<(RevokePreview, String, Instant)>,
    pub notice: String,
}
impl Panel {
    pub fn clear_reviews(&mut self) {
        self.selected = None;
        self.review = None;
        self.revoke_review = None;
    }
}
impl State {
    pub fn refresh_project_shares(&mut self) {
        self.project_sharing.clear_reviews();
        self.project_sharing.rows = self
            .store
            .as_ref()
            .and_then(|s| list(s.connection(), self.active_bot_id()).ok())
            .unwrap_or_default();
    }
    fn sharing_ready(&mut self, owner: i64) -> bool {
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || self.active_bot_id() != owner
            || self.current().archived
        {
            return false;
        }
        self.checkpoint();
        self.backend_snapshot_ready()
    }
    pub fn begin_project_share(&mut self, p: &ProjectRecord) {
        self.project_sharing.clear_reviews();
        if !self.sharing_ready(p.key.owner_agent) {
            return;
        }
        self.project_sharing.selected = Some(p.clone());
        self.project_sharing.target.replace_text("");
    }
    pub fn preview_project_share(&mut self) {
        self.project_sharing.review = None;
        self.project_sharing.revoke_review = None;
        let Some(p) = self.project_sharing.selected.clone() else {
            return;
        };
        if !self.sharing_ready(p.key.owner_agent) {
            return;
        }
        self.project_sharing.review = self
            .project_sharing
            .target
            .text
            .trim()
            .parse::<i64>()
            .ok()
            .and_then(|recipient| {
                let r = preview(
                    self.store.as_ref()?.connection(),
                    p.key.owner_agent,
                    self.current().id,
                    &p,
                    recipient,
                )
                .ok()?;
                Some((
                    r,
                    crate::native_session_auth::nonce().ok()?,
                    Instant::now() + Duration::from_secs(300),
                ))
            });
        self.project_sharing.notice=if self.project_sharing.review.is_some(){"Review exact status fields and recipient."}else{"Choose an existing different agent ID and current project without an active exact grant."}.into();
    }
    pub fn save_project_share(&mut self, token: &str) {
        if !self
            .project_sharing
            .review
            .as_ref()
            .is_some_and(|(_, t, _)| t == token)
        {
            return;
        }
        let Some((r, _, until)) = self.project_sharing.review.take() else {
            return;
        };
        let owner = r.project.key.owner_agent;
        if self.current().id != r.chat
            || Instant::now() >= until
            || self.project_sharing.selected.as_ref() != Some(&r.project)
            || self.project_sharing.target.text.trim().parse::<i64>().ok() != Some(r.recipient)
            || !self.sharing_ready(owner)
        {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, owner, r.chat, &r))
            .is_ok();
        self.refresh_project_shares();
        self.project_sharing.notice = if ok {
            "Exact project status shared; edits invalidate this grant."
        } else {
            "Share rejected or stale; review again."
        }
        .into();
    }
    pub fn review_project_revoke(&mut self, r: &Share) {
        self.project_sharing.clear_reviews();
        if !self.sharing_ready(r.source) {
            return;
        }
        self.project_sharing.revoke_review = preview_revoke(
            self.store.as_ref().unwrap().connection(),
            r.source,
            self.current().id,
            r,
        )
        .ok()
        .and_then(|p| {
            Some((
                p,
                crate::native_session_auth::nonce().ok()?,
                Instant::now() + Duration::from_secs(300),
            ))
        });
        self.project_sharing.notice = if self.project_sharing.revoke_review.is_some() {
            "Review exact grant revocation."
        } else {
            "Share changed; refresh."
        }
        .into();
    }
    pub fn confirm_project_revoke(&mut self, token: &str) {
        if !self
            .project_sharing
            .revoke_review
            .as_ref()
            .is_some_and(|(_, t, _)| t == token)
        {
            return;
        }
        let Some((r, _, until)) = self.project_sharing.revoke_review.take() else {
            return;
        };
        if self.current().id != r.chat
            || Instant::now() >= until
            || !self.sharing_ready(r.share.source)
        {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| revoke(tx, r.share.source, r.chat, &r))
            .is_ok();
        self.refresh_project_shares();
        self.project_sharing.notice = if ok {
            "Project status share revoked. Earlier disclosures are not recalled."
        } else {
            "Share changed; review again."
        }
        .into();
    }
}
pub fn project_button(s: &State, k: &rune_kit::Kit, p: &ProjectRecord) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant, TextInput};
    let id = p.key.id;
    let snap = p.clone();
    let mut out = col().gap(5.).child(
        Button::new("Review sharing project status")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut State| s.begin_project_share(&snap))
            .build(k)
            .key(format!("share-project-{id}")),
    );
    if s.project_sharing.selected.as_ref() == Some(p) {
        let agents = s
            .bots
            .iter()
            .filter(|b| b.id != p.key.owner_agent)
            .take(30)
            .map(|b| format!("#{} {}", b.id, b.profile.name))
            .collect::<Vec<_>>()
            .join(" · ");
        out = out
            .child(
                text(format!("Available recipients: {agents}"))
                    .font(k.ty.small)
                    .wrap_anywhere(),
            )
            .child(
                TextInput::new(&s.project_sharing.target)
                    .label("Recipient agent ID")
                    .width(None)
                    .on_edit(|s: &mut State| {
                        s.project_sharing.review = None;
                        &mut s.project_sharing.target
                    })
                    .build(k)
                    .key("project-sharing-target")
                    .h(crate::theme::TOUCH_TARGET),
            )
            .child(
                Button::new("Preview exact status share")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::preview_project_share)
                    .build(k),
            );
        if let Some((r, token, _)) = s
            .project_sharing
            .review
            .as_ref()
            .filter(|(r, _, _)| r.project == *p && r.chat == s.current().id)
        {
            let token = token.clone();
            out=out.child(text(format!("Grant agent #{} read access to project #{} r{}: {} · {:?} · due {:?}. Only these status fields; no objective, commitments, memory or automatic model context. Edits invalidate.",r.recipient,p.key.id,p.key.revision,p.title,p.state,p.due)).font(k.ty.small).wrap_anywhere())
                .child(Button::new("Confirm reviewed status grant").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.save_project_share(&token)).build(k).key("project-share-confirm"))
                .child(Button::new("Discard grant review").on_press(|s:&mut State|s.project_sharing.clear_reviews()).build(k));
        }
    }
    out
}
pub fn panel(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let owner = s.active_bot_id();
    let mut out = col()
        .gap(5.)
        .child(text("Reviewed cross-agent project status").font(k.ty.ui_medium))
        .child(
            text(&s.project_sharing.notice)
                .font(k.ty.small)
                .wrap_anywhere(),
        );
    for r in s
        .project_sharing
        .rows
        .iter()
        .filter(|r| r.source == owner || r.recipient == owner)
        .take(30)
    {
        out = out.child(
            text(format!(
                "Share #{} · #{} → #{} · project #{} v{} · {}",
                r.id,
                r.source,
                r.recipient,
                r.project,
                r.revision,
                match (&r.title, r.state) {
                    (Some(title), Some(state)) => format!("{title} · {state:?} · due {:?}", r.due),
                    _ =>
                        if r.revoked {
                            "revoked".into()
                        } else {
                            "stale or unavailable".into()
                        },
                }
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );
        if r.source == owner && !r.revoked {
            let snap = r.clone();
            out = out.child(
                Button::new("Review revoke status share")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_project_revoke(&snap))
                    .build(k)
                    .key(format!("project-share-revoke-{}", r.id)),
            );
            if let Some((p, token, _)) = s
                .project_sharing
                .revoke_review
                .as_ref()
                .filter(|(p, _, _)| p.share == *r && p.chat == s.current().id)
            {
                let token = token.clone();
                out=out.child(text(format!("Revoke exact grant #{} from agent #{} for project #{} r{}. No future disclosure through this grant; previously viewed data not recalled.",p.share.id,p.share.recipient,p.share.project,p.share.revision)).font(k.ty.small).wrap_anywhere())
                    .child(Button::new("Confirm reviewed revocation").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_project_revoke(&token)).build(k).key("project-revoke-confirm"))
                    .child(Button::new("Keep status grant").on_press(|s:&mut State|s.project_sharing.clear_reviews()).build(k));
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_project_grant_and_revoke_scope_expiry_replay() {
        use crate::{project_record::ProjectEdit, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-project-grant-review-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        store.intelligence_write(|tx|{tx.execute("INSERT INTO bots(id,name,avatar,instructions) VALUES(1,'Synthetic recipient',X'','')",[])?;Ok(())}).unwrap();
        store
            .save_project(
                0,
                chat,
                None,
                ProjectEdit {
                    title: "Synthetic project",
                    objective: "Private objective stays private",
                    state: ProjectState::Active,
                    due: Some(100),
                },
                1,
            )
            .unwrap();
        let p = store.projects(0).unwrap().remove(0).record;
        assert!(preview(store.connection(), 0, chat + 1, &p, 1).is_err());
        s.open_section(Section::Goals);
        s.begin_project_share(&p);
        s.project_sharing.target.replace_text("1");
        s.preview_project_share();
        let (old, token, _) = s.project_sharing.review.clone().unwrap();
        assert!(
            list(s.store.as_ref().unwrap().connection(), 1)
                .unwrap()
                .is_empty()
        );
        s.save_project_share("wrong");
        assert!(s.project_sharing.review.is_some());
        s.project_sharing.review.as_mut().unwrap().2 = Instant::now();
        s.save_project_share(&token);
        assert!(
            list(s.store.as_ref().unwrap().connection(), 1)
                .unwrap()
                .is_empty()
        );
        s.begin_project_share(&p);
        s.project_sharing.target.replace_text("1");
        s.preview_project_share();
        let token = s.project_sharing.review.as_ref().unwrap().1.clone();
        s.show_chat();
        s.open_section(Section::Goals);
        s.save_project_share(&token);
        assert!(
            list(s.store.as_ref().unwrap().connection(), 1)
                .unwrap()
                .is_empty()
        );
        s.begin_project_share(&p);
        s.project_sharing.target.replace_text("1");
        s.preview_project_share();
        let token = s.project_sharing.review.as_ref().unwrap().1.clone();
        s.save_project_share(&token);
        let row = list(s.store.as_ref().unwrap().connection(), 1)
            .unwrap()
            .remove(0);
        assert_eq!(row.title.as_deref(), Some("Synthetic project"));
        assert!(!format!("{row:?}").contains("Private objective"));
        s.review_project_revoke(&row);
        let (old_revoke, token, _) = s.project_sharing.revoke_review.clone().unwrap();
        assert!(
            list(s.store.as_ref().unwrap().connection(), 1).unwrap()[0]
                .title
                .is_some()
        );
        s.confirm_project_revoke("wrong");
        assert!(s.project_sharing.revoke_review.is_some());
        s.confirm_project_revoke(&token);
        let store = s.store.as_mut().unwrap();
        assert!(list(store.connection(), 1).unwrap()[0].revoked);
        assert!(
            store
                .intelligence_write(|tx| save(tx, 0, chat, &old))
                .is_err()
        );
        let fresh = preview(store.connection(), 0, chat, &p, 1).unwrap();
        store
            .intelligence_write(|tx| save(tx, 0, chat, &fresh))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| revoke(tx, 0, chat, &old_revoke))
                .is_err()
        );
        let rows = list(store.connection(), 1).unwrap();
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].id, row.id);
        assert!(rows[0].title.is_some());
        let stale = preview_revoke(store.connection(), 0, chat, &rows[0]).unwrap();
        store
            .save_project(
                0,
                chat,
                Some(&p),
                ProjectEdit {
                    title: "Revised",
                    objective: "New private objective",
                    state: ProjectState::Completed,
                    due: None,
                },
                2,
            )
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| revoke(tx, 0, chat, &stale))
                .is_err()
        );
        assert!(
            list(store.connection(), 1)
                .unwrap()
                .iter()
                .all(|r| r.title.is_none())
        );
        assert!(store.runs().unwrap().is_empty());
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(
            list(s.store.as_ref().unwrap().connection(), 1)
                .unwrap()
                .iter()
                .all(|r| r.title.is_none())
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn reviewed_share_is_scoped_and_invalidated_by_edit() {
        use crate::project_record::ProjectEdit;
        use crate::storage::Store;
        let path = std::env::temp_dir().join(format!(
            "tara-project-share-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        // Existing bot row shape is copied from synthetic owner, not a real identity.
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "INSERT INTO bots(id,name,avatar,instructions) VALUES(1,'Synthetic recipient',X'','')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        store
            .save_project(
                0,
                chat,
                None,
                ProjectEdit {
                    title: "Synthetic status",
                    objective: "Private objective",
                    state: ProjectState::Active,
                    due: Some(100),
                },
                1,
            )
            .unwrap();
        let p = store.projects(0).unwrap().remove(0).record;
        assert!(preview(store.connection(), 0, chat, &p, 0).is_err());
        assert!(preview(store.connection(), 1, chat, &p, 0).is_err());
        let r = preview(store.connection(), 0, chat, &p, 1).unwrap();
        store
            .intelligence_write(|tx| save(tx, 0, chat, &r))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| save(tx, 0, chat, &r))
                .is_err()
        );
        let row = list(store.connection(), 1).unwrap().remove(0);
        assert_eq!(row.title.as_deref(), Some("Synthetic status"));
        assert!(list(store.connection(), 2).unwrap().is_empty());
        assert!(preview_revoke(store.connection(), 1, chat, &row).is_err());
        store
            .save_project(
                0,
                chat,
                Some(&p),
                ProjectEdit {
                    title: "Changed",
                    objective: "New private objective",
                    state: ProjectState::Completed,
                    due: None,
                },
                2,
            )
            .unwrap();
        let row = list(store.connection(), 1).unwrap().remove(0);
        assert!(row.title.is_none());
        assert!(row.state.is_none());
        let rev = preview_revoke(store.connection(), 0, chat, &row).unwrap();
        store
            .intelligence_write(|tx| revoke(tx, 0, chat, &rev))
            .unwrap();
        assert!(list(store.connection(), 1).unwrap()[0].revoked);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
