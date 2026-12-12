//! User-private milestones and commitments. No implicit context sharing.
use crate::{commitment_attention, context_access::Kind, milestone_progress, personal};
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Milestone,
    Commitment,
}
impl ItemKind {
    fn key(self) -> &'static str {
        match self {
            Self::Milestone => "milestone",
            Self::Commitment => "commitment",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: i64,
    pub goal: i64,
    pub kind: ItemKind,
    pub body: String,
    pub due: Option<i64>,
    pub done: bool,
    pub revision: i64,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS personal_goal_tracking(id INTEGER PRIMARY KEY AUTOINCREMENT,goal_id INTEGER NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('milestone','commitment')),body TEXT NOT NULL CHECK(length(body)<=512),due INTEGER,done INTEGER NOT NULL DEFAULT 0 CHECK(done IN(0,1)),revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0));")
}
pub fn list(c: &Connection) -> rusqlite::Result<Vec<Item>> {
    let mut q=c.prepare("SELECT id,goal_id,kind,body,due,done,revision FROM personal_goal_tracking ORDER BY id LIMIT 501")?;
    let v = q
        .query_map([], |r| {
            let item = Item {
                id: r.get(0)?,
                goal: r.get(1)?,
                kind: match r.get::<_, String>(2)?.as_str() {
                    "milestone" => ItemKind::Milestone,
                    "commitment" => ItemKind::Commitment,
                    _ => return Err(invalid()),
                },
                body: r.get(3)?,
                due: r.get(4)?,
                done: r.get(5)?,
                revision: r.get(6)?,
            };
            if item.id <= 0
                || item.goal <= 0
                || item.revision <= 0
                || !valid_body(&item.body)
                || item.due.is_some_and(|d| d < 0)
            {
                return Err(invalid());
            }
            Ok(item)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if v.len() > 500 {
        return Err(invalid());
    }
    Ok(v)
}
fn valid_body(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.len() <= 512 && !s.chars().any(char::is_control)
}
pub fn due_after(now: i64, hours: &str) -> Result<Option<i64>, String> {
    let hours = hours.trim();
    if hours.is_empty() {
        return Ok(None);
    }
    let n = hours
        .parse::<i64>()
        .map_err(|_| "Enter a whole number of hours (1–8760).")?;
    if !(1..=8760).contains(&n) || now < 0 {
        return Err("Deadline is outside the supported range.".into());
    }
    now.checked_add(n * 3600)
        .map(Some)
        .ok_or_else(|| "Deadline overflow.".into())
}
pub fn create(
    tx: &Transaction<'_>,
    goal: &personal::Record,
    kind: ItemKind,
    body: &str,
    due: Option<i64>,
) -> rusqlite::Result<()> {
    if goal.kind != Kind::Goal
        || goal.done
        || personal::get(tx, goal.id)?.as_ref() != Some(goal)
        || !valid_body(body)
        || due.is_some_and(|d| d < 0)
    {
        return Err(invalid());
    }
    let all = list(tx)?;
    if all.len() >= 500
        || all
            .iter()
            .filter(|i| i.goal == goal.id && i.kind == kind)
            .count()
            >= if kind == ItemKind::Milestone { 50 } else { 100 }
        || kind == ItemKind::Commitment && all.iter().filter(|i| i.kind == kind).count() >= 100
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO personal_goal_tracking(goal_id,kind,body,due) VALUES(?,?,?,?)",
        params![goal.id, kind.key(), body, due],
    )?;
    Ok(())
}
pub fn change(tx: &Transaction<'_>, expected: &Item, remove: bool) -> rusqlite::Result<()> {
    if !list(tx)?.contains(expected) {
        return Err(invalid());
    }
    if remove {
        tx.execute(
            "DELETE FROM personal_goal_tracking WHERE id=? AND revision=?",
            params![expected.id, expected.revision],
        )?;
    } else {
        // A removed goal remains explicitly visible as a detached record.
        let next = expected.revision.checked_add(1).ok_or_else(invalid)?;
        tx.execute(
            "UPDATE personal_goal_tracking SET done=?,revision=? WHERE id=? AND revision=?",
            params![!expected.done, next, expected.id, expected.revision],
        )?;
    }
    Ok(())
}
pub fn progress(
    now: i64,
    items: &[Item],
    goal: i64,
) -> Result<milestone_progress::MilestoneSummary, &'static str> {
    milestone_progress::summarize_milestones(
        now,
        &items
            .iter()
            .filter(|i| i.goal == goal && i.kind == ItemKind::Milestone)
            .map(|i| milestone_progress::Milestone {
                id: i.id,
                complete: i.done,
                due: i.due,
            })
            .collect::<Vec<_>>(),
    )
}
pub fn attention(
    now: i64,
    items: &[Item],
) -> Result<Vec<commitment_attention::RankedCommitment>, &'static str> {
    commitment_attention::rank_commitments(
        now,
        &items
            .iter()
            .filter(|i| i.kind == ItemKind::Commitment)
            .map(|i| commitment_attention::Commitment {
                id: i.id,
                unresolved: !i.done,
                due: i.due,
            })
            .collect::<Vec<_>>(),
    )
}
pub fn due_label(now: i64, due: Option<i64>) -> String {
    let Some(due) = due else {
        return "No deadline".into();
    };
    let delta = due.saturating_sub(now);
    if delta < 0 {
        format!(
            "Overdue by {}h",
            delta.saturating_abs().saturating_add(3599) / 3600
        )
    } else {
        format!("Due in {}h", delta.saturating_add(3599) / 3600)
    }
}
pub fn briefing(now: i64, items: &[Item]) -> Result<String, &'static str> {
    use crate::briefing_sections::{BriefingItem, draft_briefing};
    let mut upcoming = items
        .iter()
        .filter(|i| {
            !i.done
                && i.due
                    .is_some_and(|due| due >= now && due <= now.saturating_add(7 * 86400))
        })
        .collect::<Vec<_>>();
    let mut overdue = items
        .iter()
        .filter(|i| i.kind == ItemKind::Commitment && !i.done && i.due.is_some_and(|due| due < now))
        .collect::<Vec<_>>();
    upcoming.sort_by_key(|i| (i.due, i.id));
    overdue.sort_by_key(|i| (i.due, i.id));
    // Use explicit labels and mark excerpts; no run records included.
    let summaries = |rows: Vec<&Item>| {
        rows.into_iter()
            .take(12)
            .map(|i| {
                let mut body = i.body.clone();
                if body.len() > 160 {
                    let mut end = 157;
                    while !body.is_char_boundary(end) {
                        end -= 1;
                    }
                    body.truncate(end);
                    body.push_str("…");
                }
                (i.id, body, i.due)
            })
            .collect::<Vec<_>>()
    };
    let a = summaries(upcoming);
    let b = summaries(overdue);
    let a = a
        .iter()
        .map(|(id, text, due)| BriefingItem {
            source_id: *id,
            text,
            recorded_seconds: *due,
        })
        .collect::<Vec<_>>();
    let b = b
        .iter()
        .map(|(id, text, due)| BriefingItem {
            source_id: *id,
            text,
            recorded_seconds: *due,
        })
        .collect::<Vec<_>>();
    draft_briefing(&a, &b, &[])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_goal_tracking_revision_deadlines_and_restart() {
        use crate::{app::State, personal::Change, storage::Store};
        let path =
            std::env::temp_dir().join(format!("tara-goal-tracking-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        store
            .create_personal(Kind::Goal, "Project", "Synthetic project")
            .unwrap();
        let goal = store.personal().unwrap().remove(0);
        store
            .create_tracking(&goal, ItemKind::Milestone, "First milestone", Some(100))
            .unwrap();
        store
            .create_tracking(&goal, ItemKind::Commitment, "Review plan", Some(200))
            .unwrap();
        let items = store.goal_tracking().unwrap();
        assert_eq!(
            progress(150, &items, goal.id).unwrap().overdue_ids,
            [items[0].id]
        );
        assert_eq!(attention(250, &items).unwrap()[0].id, items[1].id);
        store.change_tracking(&items[0], false).unwrap();
        assert!(store.change_tracking(&items[0], false).is_err());
        assert_eq!(
            progress(250, &store.goal_tracking().unwrap(), goal.id)
                .unwrap()
                .complete_percent,
            Some(100)
        );
        assert!(
            !store
                .personal_context(0)
                .unwrap()
                .contains("First milestone")
        );
        store.change_personal(&goal, Change::Remove).unwrap();
        assert!(
            store
                .create_tracking(&goal, ItemKind::Milestone, "Stale", None)
                .is_err()
        );
        drop(store);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        let items = store.goal_tracking().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].done);
        store.change_tracking(&items[1], true).unwrap();
        assert_eq!(store.goal_tracking().unwrap().len(), 1);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn relative_deadline_checks() {
        assert_eq!(due_after(100, "1").unwrap(), Some(3700));
        assert_eq!(due_after(0, "").unwrap(), None);
        assert!(due_after(0, "0").is_err());
        assert!(due_after(i64::MAX, "1").is_err());
    }
}
