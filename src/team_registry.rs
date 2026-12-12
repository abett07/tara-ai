//! User-reviewed reusable procedures and explicit cross-agent result sharing.
use crate::runs::{self, Operation, Run, Status};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS reusable_procedures(
      id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,name TEXT NOT NULL,
      revision INTEGER NOT NULL CHECK(revision>0),kind TEXT NOT NULL CHECK(kind IN ('workflow','skill')),
      body TEXT NOT NULL,source_id INTEGER NOT NULL,
      UNIQUE(bot_id,kind,name,revision));
    CREATE TABLE IF NOT EXISTS coordinator_shared_results(
      parent_run INTEGER PRIMARY KEY REFERENCES agent_runs(id),
      child_run INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),
      body TEXT NOT NULL CHECK(length(body)<=2000)
    );")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Procedure {
    pub id: i64,
    pub bot: i64,
    pub name: String,
    pub revision: i64,
    pub kind: String,
    pub body: String,
    pub source: i64,
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Procedure>> {
    let mut q=c.prepare("SELECT id,bot_id,name,revision,kind,body,source_id FROM reusable_procedures WHERE bot_id=? ORDER BY id DESC LIMIT 101")?;
    let v = q
        .query_map([bot], |r| {
            Ok(Procedure {
                id: r.get(0)?,
                bot: r.get(1)?,
                name: r.get(2)?,
                revision: r.get(3)?,
                kind: r.get(4)?,
                body: r.get(5)?,
                source: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if v.len() > 100 {
        return Err(invalid());
    }
    Ok(v)
}
fn save(
    tx: &Transaction<'_>,
    bot: i64,
    name: &str,
    kind: &str,
    body: &str,
    source: i64,
) -> rusqlite::Result<()> {
    if name.trim() != name
        || name.is_empty()
        || name.len() > 80
        || name.chars().any(char::is_control)
        || body.len() > 8192
        || body.is_empty()
    {
        return Err(invalid());
    }
    let v = list(tx, bot)?;
    if v.len() >= 100 {
        return Err(invalid());
    }
    let previous = v.iter().find(|p| p.name == name && p.kind == kind);
    if previous.is_some_and(|p| p.body == body && p.source == source) {
        return Ok(());
    }
    let revision = previous
        .map_or(Some(1), |p| p.revision.checked_add(1))
        .ok_or_else(invalid)?;
    tx.execute("INSERT INTO reusable_procedures(bot_id,name,revision,kind,body,source_id) VALUES(?,?,?,?,?,?)",params![bot,name,revision,kind,body,source])?;
    Ok(())
}
pub fn save_workflow(
    tx: &Transaction<'_>,
    bot: i64,
    p: &crate::plans::Plan,
) -> rusqlite::Result<()> {
    if p.bot != bot
        || p.status != "completed"
        || !crate::plans::list(tx)?.contains(p)
        || !runs::owner_exists(tx, bot, p.chat)?
    {
        return Err(invalid());
    }
    let mut lines = Vec::new();
    for s in &p.steps {
        let op = match s.operation {
            Operation::DraftNote => "note",
            Operation::DraftChecklist => "checklist",
            Operation::Reason => "reason",
            _ => return Err(invalid()),
        };
        if s.payload.chars().any(|c| c.is_control() || c == '|') {
            return Err(invalid());
        }
        lines.push(format!("{op}: {}", s.payload));
    }
    let body = lines.join("\n");
    crate::plans::parse(&body)?;
    save(
        tx,
        bot,
        &format!("Plan #{} workflow", p.id),
        "workflow",
        &body,
        p.id,
    )
}
pub fn save_skill(
    tx: &Transaction<'_>,
    bot: i64,
    r: &Run,
    name: &str,
    body: &str,
) -> rusqlite::Result<()> {
    if r.bot != bot
        || r.status != Status::Completed
        || r.operation != Operation::Reason
        || runs::find(tx, r.id)?.as_ref() != Some(r)
        || !runs::approval_matches(tx, r)?
        || !runs::owner_exists(tx, bot, r.chat)?
    {
        return Err(invalid());
    }
    let instructions = body.lines().collect::<Vec<_>>();
    let src = [r.id];
    crate::skill_metadata::validate_skill(&crate::skill_metadata::SkillMetadata {
        name,
        revision: 1,
        instructions: &instructions,
        constraints: &[],
        source_ids: &src,
    })
    .map_err(|_| invalid())?;
    save(tx, bot, name, "skill", body, r.id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub parent: i64,
    pub child: i64,
    pub body: String,
}
pub fn shares(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Shared>> {
    let mut q=c.prepare("SELECT s.parent_run,s.child_run,s.body FROM coordinator_shared_results s JOIN agent_runs p ON p.id=s.parent_run WHERE p.bot_id=? ORDER BY s.parent_run DESC LIMIT 200")?;
    q.query_map([bot], |r| {
        Ok(Shared {
            parent: r.get(0)?,
            child: r.get(1)?,
            body: r.get(2)?,
        })
    })?
    .collect()
}
pub fn share(tx: &Transaction<'_>, bot: i64, r: &Run, excerpt: &str) -> rusqlite::Result<()> {
    if r.bot != bot
        || r.status != Status::Completed
        || runs::find(tx, r.id)?.as_ref() != Some(r)
        || !runs::approval_matches(tx, r)?
        || !runs::owner_exists(tx, bot, r.chat)?
        || excerpt.trim().is_empty()
        || excerpt.len() > 2000
        || !r.result.as_ref().is_some_and(|s| s.contains(excerpt))
    {
        return Err(invalid());
    }
    let parent: i64 = tx
        .query_row(
            "SELECT parent_run FROM coordinator_handoffs WHERE child_run=?",
            [r.id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(invalid)?;
    let p = runs::find(tx, parent)?.ok_or_else(invalid)?;
    if p.operation != Operation::Delegate
        || p.status != Status::Completed
        || !runs::owner_exists(tx, p.bot, p.chat)?
        || !runs::approval_matches(tx, &p)?
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO coordinator_shared_results(parent_run,child_run,body) VALUES(?,?,?)",
        params![parent, r.id, excerpt],
    )?;
    Ok(())
}
/// Local explainable lexical recommendation; profile text is never sent.
pub fn rank(task: &str, name: &str, instructions: &str) -> usize {
    let tokens = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|v| v.len() >= 3)
            .map(str::to_lowercase)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let q = tokens(task);
    let p = tokens(&format!("{name} {instructions}"));
    q.intersection(&p).count()
}
#[cfg(test)]
mod tests {
    #[test]
    fn exact_tokens_rank_without_substring_inflation() {
        assert_eq!(
            super::rank("Rust data", "Rust engineer", "data analysis"),
            2
        );
        assert_eq!(super::rank("Java", "JavaScript", ""), 0);
    }
}
