//! Explicit read-only cross-agent sharing of title, state and due date.
//! Never inject context or dispatch; edits invalidate the exact grant.
use crate::{
    app::State,
    project_record::{ProjectRecord, ProjectState},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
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
}
fn exists(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)", [id], |r| {
        r.get(0)
    })
}
fn preview(
    c: &Connection,
    source: i64,
    p: &ProjectRecord,
    recipient: i64,
) -> rusqlite::Result<Preview> {
    if source != p.key.owner_agent
        || source == recipient
        || recipient < 0
        || !exists(c, source)?
        || !exists(c, recipient)?
        || !crate::project_store::list(c, source)?
            .iter()
            .any(|v| v.record == *p)
        || !crate::intelligence::safe_text(&p.title)
    {
        return Err(invalid());
    }
    Ok(Preview {
        project: p.clone(),
        recipient,
    })
}
fn save(tx: &Transaction<'_>, source: i64, r: &Preview) -> rusqlite::Result<()> {
    if preview(tx, source, &r.project, r.recipient)? != *r {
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
    Ok(())
}
pub fn list(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Share>> {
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
            Ok(Share {
                id: r.get(0)?,
                source: r.get(1)?,
                recipient: r.get(2)?,
                project: r.get(3)?,
                revision: r.get(4)?,
                revoked: r.get(5)?,
                title: r.get(6)?,
                state,
                due: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 200 {
        return Err(invalid());
    }
    Ok(rows)
}
fn revoke(tx: &Transaction<'_>, owner: i64, r: &Share) -> rusqlite::Result<()> {
    if r.source != owner || r.revoked || !list(tx, owner)?.contains(r) {
        return Err(invalid());
    }
    if tx.execute(
        "UPDATE project_status_grants SET revoked=1 WHERE id=? AND source=? AND revoked=0",
        params![r.id, owner],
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
    pub review: Option<Preview>,
    pub notice: String,
}
impl State {
    pub fn refresh_project_shares(&mut self) {
        self.project_sharing.selected = None;
        self.project_sharing.review = None;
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
        {
            return false;
        }
        self.checkpoint();
        self.backend_snapshot_ready()
    }
    pub fn begin_project_share(&mut self, p: &ProjectRecord) {
        if !self.sharing_ready(p.key.owner_agent) {
            return;
        }
        self.project_sharing.selected = Some(p.clone());
        self.project_sharing.review = None;
        self.project_sharing.target.replace_text("");
    }
    pub fn preview_project_share(&mut self) {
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
                preview(
                    self.store.as_ref()?.connection(),
                    p.key.owner_agent,
                    &p,
                    recipient,
                )
                .ok()
            });
        self.project_sharing.notice = if self.project_sharing.review.is_some() {
            "Review exact status fields and recipient."
        } else {
            "Choose an existing different agent ID and current project."
        }
        .into();
    }
    pub fn save_project_share(&mut self) {
        let Some(r) = self.project_sharing.review.take() else {
            return;
        };
        let owner = r.project.key.owner_agent;
        if !self.sharing_ready(owner) {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, owner, &r))
            .is_ok();
        self.refresh_project_shares();
        self.project_sharing.notice = if ok {
            "Exact project status shared; edits invalidate this grant."
        } else {
            "Share rejected or stale."
        }
        .into();
    }
    pub fn revoke_project_share(&mut self, r: &Share) {
        if !self.sharing_ready(r.source) {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| revoke(tx, r.source, r))
            .is_ok();
        self.refresh_project_shares();
        self.project_sharing.notice = if ok {
            "Project status share revoked."
        } else {
            "Share changed; refresh."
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
                    .build(k),
            )
            .child(
                Button::new("Preview exact status share")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::preview_project_share)
                    .build(k),
            );
        if let Some(r) = s
            .project_sharing
            .review
            .as_ref()
            .filter(|r| r.project == *p)
        {
            out=out.child(text(format!("Share to #{}: {} · {:?} · due {:?}. No objective, commitments, memory or automatic model context. Edits invalidate.",r.recipient,p.title,p.state,p.due)).font(k.ty.small).wrap_anywhere())
            .child(Button::new("Approve status sharing").on_press(State::save_project_share).build(k));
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
                Button::new("Revoke status share")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.revoke_project_share(&snap))
                    .build(k)
                    .key(format!("project-share-revoke-{}", r.id)),
            );
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(preview(store.connection(), 0, &p, 0).is_err());
        assert!(preview(store.connection(), 1, &p, 0).is_err());
        let r = preview(store.connection(), 0, &p, 1).unwrap();
        store.intelligence_write(|tx| save(tx, 0, &r)).unwrap();
        assert!(store.intelligence_write(|tx| save(tx, 0, &r)).is_err());
        let row = list(store.connection(), 1).unwrap().remove(0);
        assert_eq!(row.title.as_deref(), Some("Synthetic status"));
        assert!(list(store.connection(), 2).unwrap().is_empty());
        assert!(store.intelligence_write(|tx| revoke(tx, 1, &row)).is_err());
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
        store.intelligence_write(|tx| revoke(tx, 0, &row)).unwrap();
        assert!(list(store.connection(), 1).unwrap()[0].revoked);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
