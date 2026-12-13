//! Finite, explicitly deployed deterministic local output policies.
//! No agent-run approval, provider call, external I/O or tool dispatch.
use crate::{
    app::State,
    runs::{self, Operation},
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_output_routines(id INTEGER PRIMARY KEY AUTOINCREMENT,owner INTEGER NOT NULL,chat INTEGER NOT NULL,spec TEXT NOT NULL,digest TEXT NOT NULL CHECK(length(digest)=64),pause_revision INTEGER NOT NULL,next_index INTEGER NOT NULL DEFAULT 0,status TEXT NOT NULL CHECK(status IN('active','completed','stopped','expired')));
    CREATE TABLE IF NOT EXISTS local_output_occurrences(routine INTEGER NOT NULL REFERENCES local_output_routines(id),ordinal INTEGER NOT NULL,due INTEGER NOT NULL,generated INTEGER NOT NULL,body TEXT NOT NULL,PRIMARY KEY(routine,ordinal),UNIQUE(routine,due));")
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub owner: i64,
    pub chat: i64,
    pub operation: String,
    pub payload: String,
    pub first: u64,
    pub interval: u64,
    pub count: u64,
    pub expires: u64,
}
impl Spec {
    fn output(&self) -> rusqlite::Result<String> {
        let op = Operation::parse(&self.operation)?;
        if !matches!(op, Operation::DraftNote | Operation::DraftChecklist)
            || self.owner < 0
            || self.chat <= 0
            || !(1..=10).contains(&self.count)
            || self.interval < 60
            || self
                .interval
                .checked_mul(self.count)
                .is_none_or(|v| v > 604800)
            || self
                .first
                .checked_add(self.interval.checked_mul(self.count).ok_or_else(invalid)?)
                != Some(self.expires)
            || self.payload.len() > 2000
            || !crate::intelligence::safe_text(&self.payload)
        {
            return Err(invalid());
        }
        op.execute(&self.payload).ok_or_else(invalid)
    }
    fn due(&self, n: u64) -> rusqlite::Result<u64> {
        self.first
            .checked_add(n.checked_mul(self.interval).ok_or_else(invalid)?)
            .ok_or_else(invalid)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub spec: Spec,
    pub output: String,
    pause: i64,
    review_until: u64,
}
pub fn preview(
    c: &Transaction<'_>,
    owner: i64,
    chat: i64,
    raw: &str,
    count: u64,
    now: u64,
) -> rusqlite::Result<Preview> {
    let pause = crate::dispatch_pause::get(c)?;
    if pause.paused || !runs::owner_exists(c, owner, chat)? {
        return Err(invalid());
    }
    let (interval, op, payload) = crate::schedule::parse(raw)?;
    let first = now.checked_add(interval).ok_or_else(invalid)?;
    let spec = Spec {
        owner,
        chat,
        operation: op.key().into(),
        payload: payload.into(),
        first,
        interval,
        count,
        expires: first
            .checked_add(interval.checked_mul(count).ok_or_else(invalid)?)
            .ok_or_else(invalid)?,
    };
    let output = spec.output()?;
    // Entire deployment from approval to expiry at most seven days.
    if spec.expires - now > 604800 {
        return Err(invalid());
    }
    Ok(Preview {
        spec,
        output,
        pause: pause.revision,
        review_until: first.min(now.checked_add(300).ok_or_else(invalid)?),
    })
}
pub fn deploy(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &Preview,
    now: u64,
) -> rusqlite::Result<i64> {
    let p = crate::dispatch_pause::get(tx)?;
    if p.paused
        || p.revision != r.pause
        || now >= r.review_until
        || r.review_until > now + 300
        || r.spec.first <= now
        || r.spec.expires - now > 604800
        || r.spec.owner != owner
        || r.spec.chat != chat
        || !runs::owner_exists(tx, owner, chat)?
        || r.spec.output()? != r.output
    {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM local_output_routines WHERE owner=?",
        [owner],
        |r| r.get(0),
    )?;
    let active: i64 = tx.query_row(
        "SELECT count(*) FROM local_output_routines WHERE status='active'",
        [],
        |r| r.get(0),
    )?;
    if count >= 16 || active >= 64 {
        return Err(invalid());
    }
    let spec = serde_json::to_string(&r.spec).map_err(|_| invalid())?;
    let digest = crate::library::digest(spec.as_bytes());
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_output_routines WHERE owner=? AND digest=?)",
        params![owner, digest],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid());
    }
    tx.execute("INSERT INTO local_output_routines(owner,chat,spec,digest,pause_revision,status) VALUES(?,?,?,?,?,'active')",params![owner,chat,spec,digest,r.pause])?;
    Ok(tx.last_insert_rowid())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub ordinal: u64,
    pub due: u64,
    pub body: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routine {
    pub id: i64,
    pub spec: Spec,
    pub status: String,
    pub next: u64,
    pub outputs: Vec<Occurrence>,
}
pub fn list(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Routine>> {
    let mut q=c.prepare("SELECT id,chat,spec,digest,next_index,status FROM local_output_routines WHERE owner=? ORDER BY id DESC LIMIT 17")?;
    let rows = q
        .query_map([owner], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, u64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 16 {
        return Err(invalid());
    }
    let mut out = Vec::new();
    for (id, chat, raw, digest, next, status) in rows {
        let spec: Spec = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if spec.owner != owner
            || spec.chat != chat
            || crate::library::digest(raw.as_bytes()) != digest
            || next > spec.count
        {
            return Err(invalid());
        }
        let body = spec.output()?;
        let mut q=c.prepare("SELECT ordinal,due,body FROM local_output_occurrences WHERE routine=? ORDER BY ordinal LIMIT 11")?;
        let outputs = q
            .query_map([id], |r| {
                Ok(Occurrence {
                    ordinal: r.get(0)?,
                    due: r.get(1)?,
                    body: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if outputs.len() > 10
            || outputs
                .iter()
                .any(|o| o.ordinal >= next || spec.due(o.ordinal) != Ok(o.due) || o.body != body)
        {
            return Err(invalid());
        }
        out.push(Routine {
            id,
            spec,
            status,
            next,
            outputs,
        });
    }
    Ok(out)
}
pub fn stop(tx: &Transaction<'_>, owner: i64, r: &Routine) -> rusqlite::Result<()> {
    if r.status != "active" || !list(tx, owner)?.contains(r) {
        return Err(invalid());
    }
    tx.execute(
        "UPDATE local_output_routines SET status='stopped' WHERE id=? AND owner=?",
        params![r.id, owner],
    )?;
    Ok(())
}
pub fn tick(tx: &Transaction<'_>, now: u64) -> rusqlite::Result<bool> {
    let p = crate::dispatch_pause::get(tx)?;
    let mut q=tx.prepare("SELECT id,owner,chat,spec,digest,pause_revision,next_index FROM local_output_routines WHERE status='active' ORDER BY id LIMIT 64")?;
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, u64>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut changed = false;
    for (id, owner, chat, raw, digest, revision, next) in rows {
        let spec = serde_json::from_str::<Spec>(&raw).ok().filter(|s| {
            s.owner == owner
                && s.chat == chat
                && crate::library::digest(raw.as_bytes()) == digest
                && s.output().is_ok()
                && next < s.count
        });
        if p.paused
            || p.revision != revision
            || spec.is_none()
            || !runs::owner_exists(tx, owner, chat)?
        {
            tx.execute(
                "UPDATE local_output_routines SET status='stopped' WHERE id=?",
                [id],
            )?;
            changed = true;
            continue;
        }
        let s = spec.unwrap();
        if now >= s.expires {
            tx.execute(
                "UPDATE local_output_routines SET status='expired' WHERE id=?",
                [id],
            )?;
            changed = true;
            continue;
        }
        if now < s.due(next)? {
            continue;
        }
        let ordinal = ((now - s.first) / s.interval).min(s.count - 1);
        // Deterministic output and occurrence identity commit together.
        tx.execute(
            "INSERT INTO local_output_occurrences VALUES(?,?,?,?,?)",
            params![id, ordinal, s.due(ordinal)?, now, s.output()?],
        )?;
        tx.execute(
            "UPDATE local_output_routines SET next_index=?,status=? WHERE id=?",
            params![
                ordinal + 1,
                if ordinal + 1 == s.count {
                    "completed"
                } else {
                    "active"
                },
                id
            ],
        )?;
        return Ok(true);
    }
    Ok(changed)
}
#[derive(Default)]
pub struct Panel {
    pub raw: TextEdit,
    pub count: TextEdit,
    pub preview: Option<Preview>,
    pub rows: Vec<Routine>,
    pub notice: String,
}
impl State {
    pub fn refresh_local_routines(&mut self) {
        let owner = self.active_bot_id();
        self.local_routines.rows = self
            .store
            .as_ref()
            .and_then(|s| list(s.connection(), owner).ok())
            .unwrap_or_default();
        if self
            .local_routines
            .preview
            .as_ref()
            .is_some_and(|p| p.spec.owner != owner || p.spec.chat != self.current().id)
        {
            self.local_routines.preview = None;
        }
    }
    pub fn preview_local_routine(&mut self) {
        self.local_routines.preview = None;
        if !self.live_allowed() || self.current().archived {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let raw = self.local_routines.raw.text.clone();
        let r = self
            .local_routines
            .count
            .text
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|count| {
                self.store
                    .as_mut()?
                    .intelligence_write(|tx| {
                        preview(tx, owner, chat, &raw, count, runs::unix_now())
                    })
                    .ok()
            });
        self.local_routines.notice = if r.is_some() {
            "Review exact local output and deployment bounds. No execution yet."
        } else {
            "Use seconds + note: or checklist:, 1–10 occurrences, total <=7 days."
        }
        .into();
        self.local_routines.preview = r;
    }
    pub fn deploy_local_routine(&mut self) {
        if !self.live_allowed() || self.current().archived {
            return;
        }
        let Some(r) = self.local_routines.preview.take() else {
            return;
        };
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let exact = crate::schedule::parse(&self.local_routines.raw.text).is_ok_and(|(i, o, p)| {
            i == r.spec.interval && o.key() == r.spec.operation && p == r.spec.payload
        }) && self.local_routines.count.text.trim().parse::<u64>().ok()
            == Some(r.spec.count);
        let ok = exact
            && self
                .store
                .as_mut()
                .unwrap()
                .intelligence_write(|tx| deploy(tx, owner, chat, &r, runs::unix_now()))
                .is_ok();
        self.local_routines.notice = if ok {
            "Finite local output routine deployed. No tools, provider or external actions."
        } else {
            "Review changed or expired; no deployment."
        }
        .into();
        self.refresh_local_routines();
    }
    pub fn stop_local_routine(&mut self, r: &Routine) {
        if !self.live_allowed() || r.spec.owner != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| stop(tx, r.spec.owner, r))
            .is_ok();
        self.local_routines.notice = if ok {
            "Future local outputs stopped; history retained."
        } else {
            "Routine changed; review current record."
        }
        .into();
        self.refresh_local_routines();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut out=col().gap(6.).child(text("Finite local output routines").font(k.ty.ui_medium))
        .child(text("Explicit standing permission for deterministic note/checklist snapshots only. Worker must be active. Max 10 scheduled slots / 7 days, missed slots coalesce, pause stops future output. No provider, tool or file action.").font(k.ty.small).wrap_anywhere())
        .child(TextInput::new(&s.local_routines.raw).label("Seconds + note: or checklist:").width(None).on_edit(|s:&mut State|{s.local_routines.preview=None;&mut s.local_routines.raw}).build(k).key("local-routine-raw"))
        .child(TextInput::new(&s.local_routines.count).label("Occurrence count (1–10)").width(None).on_edit(|s:&mut State|{s.local_routines.preview=None;&mut s.local_routines.count}).build(k).key("local-routine-count"))
        .child(Button::new("Preview local routine").variant(ButtonVariant::Outline).on_press(State::preview_local_routine).build(k).key("local-routine-preview"))
        .child(text(&s.local_routines.notice).font(k.ty.small).wrap_anywhere());
    if let Some(p) = s
        .local_routines
        .preview
        .as_ref()
        .filter(|p| p.spec.owner == s.active_bot_id() && p.spec.chat == s.current().id)
    {
        out=out.child(text(format!("First UTC epoch {} · every {} seconds · {} slots · expires {}\nExact output:\n{}",p.spec.first,p.spec.interval,p.spec.count,p.spec.expires,p.output)).font(k.ty.small).wrap_anywhere())
        .child(Button::new("Deploy exact finite local output policy").on_press(State::deploy_local_routine).build(k).key("local-routine-deploy"));
    }
    for r in s
        .local_routines
        .rows
        .iter()
        .filter(|r| r.spec.owner == s.active_bot_id())
    {
        out = out.child(
            text(format!(
                "Routine #{} · {} · {} outputs / {} slots",
                r.id,
                r.status,
                r.outputs.len(),
                r.spec.count
            ))
            .font(k.ty.ui_medium)
            .wrap_anywhere(),
        );
        if let Some(o) = r.outputs.last() {
            out = out.child(
                text(format!(
                    "Latest slot {} (UTC epoch {}):\n{}",
                    o.ordinal + 1,
                    o.due,
                    o.body
                ))
                .font(k.ty.small)
                .wrap_anywhere(),
            );
        }
        if r.status == "active" {
            let r = r.clone();
            out = out.child(
                Button::new("Stop future local outputs")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.stop_local_routine(&r))
                    .build(k),
            );
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finite_local_outputs_coalesce_and_stop_without_agent_run() {
        let path = std::env::temp_dir().join(format!(
            "tara-local-output-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let r = store
            .intelligence_write(|tx| preview(tx, 0, chat, "60 checklist: First; Second", 4, 100))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| preview(tx, 0, chat, "60 reason: forbidden", 4, 100))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| deploy(tx, 1, chat, &r, 101))
                .is_err()
        );
        store
            .intelligence_write(|tx| deploy(tx, 0, chat, &r, 101))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| deploy(tx, 0, chat, &r, 101))
                .is_err()
        );
        assert!(!store.intelligence_write(|tx| tick(tx, 159)).unwrap());
        assert!(store.intelligence_write(|tx| tick(tx, 221)).unwrap());
        let row = list(store.connection(), 0).unwrap().remove(0);
        assert_eq!(row.next, 2);
        assert_eq!(row.outputs.len(), 1);
        assert_eq!(row.outputs[0].ordinal, 1);
        drop(store);
        let mut store = State::from_store(crate::storage::Store::open(&path).unwrap())
            .unwrap()
            .store
            .unwrap();
        assert!(!store.intelligence_write(|tx| tick(tx, 221)).unwrap());
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, true).unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, false).unwrap();
        assert!(store.intelligence_write(|tx| tick(tx, 281)).unwrap());
        assert_eq!(list(store.connection(), 0).unwrap()[0].status, "stopped");
        assert_eq!(list(store.connection(), 0).unwrap()[0].outputs.len(), 1);
        assert!(store.runs().unwrap().is_empty());
        assert!(list(store.connection(), 1).unwrap().is_empty());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
