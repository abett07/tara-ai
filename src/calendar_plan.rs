//! Owner-reviewed absolute fixed-offset dates and local scheduled briefing snapshots.
// Event plans are separate from reminder/briefing execution and provider writes.
#[path = "calendar_event_review.rs"]
pub mod event_review;

use crate::{
    local_time_offset::{LocalTime, from_epoch_seconds, to_epoch_seconds},
    schedule_calendar_review::{CalendarProposal, review_calendar},
};
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub bot: i64,
    pub chat: i64,
    pub offset: i16,
    pub due: Vec<i64>,
    pub offsets: Vec<i16>,
    pub named_labels: Vec<String>,
    pub skipped: Vec<String>,
    pub rule: Option<crate::zoned_calendar::Rule>,
    pub briefing: bool,
    pub task: String,
    pub input: String,
    pub offset_input: String,
}
fn date(s: &str) -> Result<LocalTime, String> {
    let bad = || "Use YYYY-MM-DD HH:MM (24-hour clock).".to_owned();
    if s.len() != 16
        || !s.is_ascii()
        || &s[4..5] != "-"
        || &s[7..8] != "-"
        || &s[10..11] != " "
        || &s[13..14] != ":"
    {
        return Err(bad());
    }
    for (a, b) in [(0, 4), (5, 7), (8, 10), (11, 13), (14, 16)] {
        if !s[a..b].bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
    }
    Ok(LocalTime {
        year: s[..4].parse().map_err(|_| bad())?,
        month: s[5..7].parse().map_err(|_| bad())?,
        day: s[8..10].parse().map_err(|_| bad())?,
        hour: s[11..13].parse().map_err(|_| bad())?,
        minute: s[14..16].parse().map_err(|_| bad())?,
        second: 0,
    })
}
pub fn label(due: i64, offset: i16) -> String {
    from_epoch_seconds(due, offset)
        .map(|t| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02} · UTC offset {offset:+} min",
                t.year, t.month, t.day, t.hour, t.minute
            )
        })
        .unwrap_or_else(|_| format!("UTC epoch {due}"))
}
impl Preview {
    pub fn prepare(
        bot: i64,
        chat: i64,
        now: i64,
        input: &str,
        offset_input: &str,
        briefing: bool,
        task: &str,
    ) -> Result<Self, String> {
        if input.len() > 2048 || offset_input.len() > 96 || task.len() > 2048 || chat < 0 {
            return Err("Input too large or invalid owner.".into());
        }
        let rule = crate::zoned_calendar::Rule::parse(input, offset_input)?;
        let (offset, due, offsets, named_labels, skipped) = if let Some(rule) = &rule {
            let occ = rule.next_after(now)?;
            (
                0,
                vec![occ.due],
                vec![occ.offset],
                vec![occ.label],
                Vec::new(),
            )
        } else if let Ok(offset) = offset_input.trim().parse::<i16>() {
            let mut due = Vec::new();
            for line in input.lines().filter(|s| !s.trim().is_empty()) {
                if due.len() >= 50 {
                    return Err("At most 50 explicit dates.".into());
                }
                due.push(to_epoch_seconds(date(line.trim())?, offset).map_err(str::to_owned)?);
            }
            let offsets = vec![offset; due.len()];
            (offset, due, offsets, Vec::new(), Vec::new())
        } else {
            let expanded = crate::zoned_calendar::expand(input, offset_input)?;
            let due = expanded.dates.iter().map(|d| d.due).collect::<Vec<_>>();
            let offsets = expanded.dates.iter().map(|d| d.offset).collect::<Vec<_>>();
            let labels = expanded
                .dates
                .iter()
                .map(|d| d.label.clone())
                .collect::<Vec<_>>();
            (0, due, offsets, labels, expanded.skipped)
        };
        review_calendar(
            now,
            CalendarProposal {
                owner_agent: bot,
                zone_label: "Reviewed local calendar",
                offset_minutes: offset,
                occurrences: &due,
            },
        )
        .map_err(str::to_owned)?;
        for (&d, &o) in due.iter().zip(&offsets) {
            from_epoch_seconds(d, o).map_err(str::to_owned)?;
        }
        if due.iter().any(|d| d.saturating_sub(now) > 31_536_000) {
            return Err("Occurrences must be within the next 365 days.".into());
        }
        let task = if briefing {
            String::new()
        } else {
            let raw = format!("1 {}", task.trim());
            crate::schedule::parse(&raw)
                .map_err(|_| "Use note: text, checklist: text or reason: instruction.")?;
            task.trim().into()
        };
        Ok(Self {
            bot,
            chat,
            offset,
            due,
            offsets,
            named_labels,
            skipped,
            rule,
            briefing,
            task,
            input: input.into(),
            offset_input: offset_input.into(),
        })
    }
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS calendar_occurrence_metadata(schedule_id INTEGER PRIMARY KEY REFERENCES scheduled_proposals(id),original_due INTEGER NOT NULL,offset_minutes INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS local_scheduled_briefings(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,due INTEGER NOT NULL,offset_minutes INTEGER NOT NULL,status TEXT NOT NULL CHECK(status IN ('pending','ready','cancelled')),generated_at INTEGER,body TEXT,UNIQUE(bot_id,due));")?;
    for table in ["calendar_occurrence_metadata", "local_scheduled_briefings"] {
        let exists: bool = tx.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('{table}') WHERE name='named_label')"
            ),
            [],
            |r| r.get(0),
        )?;
        if !exists {
            tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN named_label TEXT NOT NULL DEFAULT '' CHECK(length(named_label)<=160)"))?;
        }
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS recurring_local_briefings(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,rule TEXT NOT NULL CHECK(length(rule)<=512),next_due INTEGER NOT NULL,offset_minutes INTEGER NOT NULL,named_label TEXT NOT NULL CHECK(length(named_label)<=160),status TEXT NOT NULL CHECK(status IN ('active','cancelled','paused')),generated_at INTEGER,last_due INTEGER,body TEXT,delivery_count INTEGER NOT NULL DEFAULT 0,UNIQUE(bot_id,rule));")?;
    let revision:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('recurring_local_briefings') WHERE name='revision')",[],|r|r.get(0))?;
    if !revision {
        tx.execute_batch("ALTER TABLE recurring_local_briefings ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0);")?;
    }
    let start:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('recurring_local_briefings') WHERE name='receipt_start')",[],|r|r.get(0))?;
    if !start {
        tx.execute_batch("ALTER TABLE recurring_local_briefings ADD COLUMN receipt_start INTEGER CHECK(receipt_start>0);")?;
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS recurring_briefing_receipts(briefing_id INTEGER NOT NULL REFERENCES recurring_local_briefings(id),ordinal INTEGER NOT NULL CHECK(ordinal>0),due INTEGER NOT NULL CHECK(due>0),generated INTEGER NOT NULL CHECK(generated>=due),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(briefing_id,ordinal),UNIQUE(briefing_id,due));")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Briefing {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub due: i64,
    pub offset: i16,
    pub status: String,
    pub generated: Option<i64>,
    pub body: Option<String>,
    pub named_label: String,
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Briefing>> {
    let mut q=c.prepare("SELECT id,chat_id,due,offset_minutes,status,generated_at,body,named_label FROM local_scheduled_briefings WHERE bot_id=? ORDER BY due,id LIMIT 101")?;
    let rows = q
        .query_map([bot], |r| {
            let b = Briefing {
                id: r.get(0)?,
                bot,
                chat: r.get(1)?,
                due: r.get(2)?,
                offset: r.get(3)?,
                status: r.get(4)?,
                generated: r.get(5)?,
                body: r.get(6)?,
                named_label: r.get(7)?,
            };
            if b.id <= 0
                || b.due <= 0
                || b.chat < 0
                || b.named_label.len() > 160
                || b.named_label.chars().any(char::is_control)
                || from_epoch_seconds(b.due, b.offset).is_err()
                || match b.status.as_str() {
                    "pending" | "cancelled" => b.generated.is_some() || b.body.is_some(),
                    "ready" => {
                        b.generated.is_none_or(|n| n < b.due)
                            || b.body.as_ref().is_none_or(|s| s.len() > 8192)
                    }
                    _ => true,
                }
            {
                return Err(invalid());
            }
            Ok(b)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 100 {
        return Err(invalid());
    }
    Ok(rows)
}
pub fn save(tx: &Transaction<'_>, p: &Preview, now: i64) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, p.bot, p.chat)?
        || Preview::prepare(
            p.bot,
            p.chat,
            now,
            &p.input,
            &p.offset_input,
            p.briefing,
            &p.task,
        )
        .map_err(|_| invalid())?
            != *p
    {
        return Err(invalid());
    }
    if p.briefing {
        if let Some(rule) = &p.rule {
            return save_recurring(tx, p, rule);
        }
        if list(tx, p.bot)?.len() + p.due.len() > 100 {
            return Err(invalid());
        }
        for (i, due) in p.due.iter().enumerate() {
            tx.execute("INSERT INTO local_scheduled_briefings(bot_id,chat_id,due,offset_minutes,status,named_label) VALUES(?,?,?,?,'pending',?)",params![p.bot,p.chat,due,p.offsets[i],p.named_labels.get(i).map_or("",String::as_str)])?;
        }
    } else {
        for (i, due) in p.due.iter().enumerate() {
            let delay = due.checked_sub(now).ok_or_else(invalid)?;
            crate::schedule::create(
                tx,
                p.bot,
                p.chat,
                &format!("{delay} {}", p.task),
                now as u64,
                false,
            )?;
            let id = tx.last_insert_rowid();
            if let Some(rule) = &p.rule {
                let raw = serde_json::to_string(rule).map_err(|_| invalid())?;
                tx.execute(
                    "INSERT INTO zoned_schedule_rules VALUES(?,?)",
                    params![id, raw],
                )?;
            }
            tx.execute(
                "INSERT INTO calendar_occurrence_metadata(schedule_id,original_due,offset_minutes,named_label) VALUES(?,?,?,?)",
                params![id,due,p.offsets[i],p.named_labels.get(i).map_or("",String::as_str)],
            )?;
        }
    }
    Ok(())
}
pub fn occurrence_labels(c: &Connection, bot: i64) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut q=c.prepare("SELECT m.schedule_id,m.original_due,m.offset_minutes,s.due,m.named_label,z.rule FROM calendar_occurrence_metadata m JOIN scheduled_proposals s ON s.id=m.schedule_id LEFT JOIN zoned_schedule_rules z ON z.schedule_id=s.id WHERE s.bot_id=? ORDER BY m.schedule_id DESC LIMIT 200")?;
    q.query_map([bot], |r| {
        let id = r.get(0)?;
        let original: i64 = r.get(1)?;
        let offset: i16 = r.get(2)?;
        let current: i64 = r.get(3)?;
        let named: String = r.get(4)?;
        let rule:Option<String>=r.get(5)?;
        if let Some(rule)=rule{
            let rule:crate::zoned_calendar::Rule=serde_json::from_str(&rule).map_err(|_|invalid())?;
            return Ok((id,format!("Indefinite named routine · every {} day(s) · {} · next UTC epoch {current} · fresh approval each time",rule.days,rule.zone)));
        }
        let reviewed = if named.is_empty() {
            label(original, offset)
        } else {
            format!("{named} · UTC epoch {original}")
        };
        Ok((
            id,
            if current == original {
                format!("Reviewed calendar date: {}", reviewed)
            } else {
                format!(
                    "Originally reviewed: {} · schedule subsequently edited",
                    reviewed
                )
            },
        ))
    })?
    .collect()
}
pub fn cancel(tx: &Transaction<'_>, bot: i64, old: &Briefing) -> rusqlite::Result<()> {
    if old.bot != bot || old.status != "pending" || !list(tx, bot)?.contains(old) {
        return Err(invalid());
    }
    if tx.execute("UPDATE local_scheduled_briefings SET status='cancelled' WHERE id=? AND bot_id=? AND status='pending'",params![old.id,bot])?!=1{return Err(invalid());}
    Ok(())
}
pub fn has_due(c: &Connection, bot: i64, now: i64) -> rusqlite::Result<bool> {
    if crate::dispatch_pause::get(c)?.paused {
        return Ok(false);
    }
    Ok(list(c, bot)?
        .iter()
        .any(|b| b.status == "pending" && b.due <= now)
        || recurring_list(c, bot)?
            .iter()
            .any(|r| r.status == "active" && r.next_due <= now))
}
pub(crate) fn body(c: &Connection, bot: i64, now: i64) -> rusqlite::Result<String> {
    let mut due = Vec::new();
    let projects = crate::project_store::list(c, bot)?;
    let edges = crate::project_links::list(c, bot)?;
    for p in projects
        .iter()
        .filter(|p| p.record.state == crate::project_record::ProjectState::Active)
    {
        let id = p.record.key.id;
        if let Some(d) = p.record.due {
            due.push((d, format!("Project #{id} · {}", p.record.title)));
        }
        for m in p.milestones.iter().filter(|m| m.completed_at.is_none()) {
            if let Some(d) = m.due {
                due.push((
                    d,
                    format!("Project #{id}, milestone #{} · {}", m.key.id, m.title),
                ));
            }
        }
        for m in p
            .commitments
            .iter()
            .filter(|m| m.state == crate::commitment_record::CommitmentState::Open)
        {
            if let Some(d) = m.due {
                due.push((
                    d,
                    format!(
                        "Project #{id}, responsibility #{} · {}",
                        m.key.id, m.statement
                    ),
                ));
            }
        }
    }
    due.sort();
    let mut out = format!(
        "Local project briefing · generated UTC epoch {now}\nOnly open dated records from the selected agent; no external sources or AI inference.\n"
    );
    for (heading, overdue) in [
        ("Overdue and due now", true),
        ("Upcoming seven days", false),
    ] {
        out.push_str(&format!("\n{heading}\n"));
        let records = due
            .iter()
            .filter(|(d, _)| {
                if overdue {
                    *d <= now
                } else {
                    *d > now && *d <= now.saturating_add(7 * 86400)
                }
            })
            .collect::<Vec<_>>();
        if records.is_empty() {
            out.push_str("No matching local records.\n");
        }
        for (d, text) in records.iter().take(12) {
            out.push_str(&format!("- {text} · due UTC epoch {d}\n"));
        }
        if records.len() > 12 {
            out.push_str(&format!("{} more not shown.\n", records.len() - 12));
        }
    }
    out.push_str("\nProject prerequisites (advisory, no dispatch)\n");
    let mut blocked = 0;
    for p in projects
        .iter()
        .filter(|p| p.record.state == crate::project_record::ProjectState::Active)
    {
        let unresolved = crate::project_links::unresolved(&projects, &edges, p.record.key.id);
        if !unresolved.is_empty() {
            blocked += 1;
            if blocked <= 12 {
                out.push_str(&format!(
                    "- Project #{}: {} unresolved prerequisite(s)\n",
                    p.record.key.id,
                    unresolved.len()
                ));
            }
        }
    }
    if blocked == 0 {
        out.push_str("No unresolved prerequisites on active local projects.\n");
    }
    if blocked > 12 {
        out.push_str(&format!("{} more not shown.\n", blocked - 12));
    }
    if out.len() > 8192 {
        let mut end = 8000;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push_str("\n[Briefing truncated to local display limit.]");
    }
    Ok(out)
}
pub fn tick(tx: &Transaction<'_>, bot: i64, now: i64) -> rusqlite::Result<bool> {
    if crate::dispatch_pause::get(tx)?.paused {
        return Ok(false);
    }
    if tick_recurring(tx, bot, now)? {
        return Ok(true);
    }
    let Some(b) = list(tx, bot)?
        .into_iter()
        .find(|b| b.status == "pending" && b.due <= now)
    else {
        return Ok(false);
    };
    if !crate::runs::owner_exists(tx, bot, b.chat)? {
        cancel(tx, bot, &b)?;
        return Ok(true);
    }
    let text = body(tx, bot, now)?;
    if tx.execute("UPDATE local_scheduled_briefings SET status='ready',generated_at=?,body=? WHERE id=? AND status='pending'",params![now,text,b.id])?!=1{return Err(invalid());}
    Ok(true)
}
/// Explicit latest-only local briefing policy. Each delivery atomically
/// replaces its previous snapshot, records the actual due time and advances
/// the rule. No external calls or implicit task approvals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecurringBriefing {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub rule: crate::zoned_calendar::Rule,
    pub next_due: i64,
    pub offset: i16,
    pub named_label: String,
    pub status: String,
    pub generated: Option<i64>,
    pub last_due: Option<i64>,
    pub body: Option<String>,
    pub deliveries: i64,
    pub revision: i64,
    pub receipts: Vec<DeliveryReceipt>,
    receipt_start: Option<i64>,
}
/// Retain only metadata for the last twelve new deliveries, never old bodies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryReceipt {
    pub ordinal: i64,
    pub due: i64,
    pub generated: i64,
    pub digest: String,
}
fn receipt_list(c: &Connection, b: &RecurringBriefing) -> rusqlite::Result<Vec<DeliveryReceipt>> {
    let mut q=c.prepare("SELECT ordinal,due,generated,digest FROM recurring_briefing_receipts WHERE briefing_id=? ORDER BY ordinal DESC LIMIT 13")?;
    let v = q
        .query_map([b.id], |r| {
            Ok(DeliveryReceipt {
                ordinal: r.get(0)?,
                due: r.get(1)?,
                generated: r.get(2)?,
                digest: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let expected = match b.receipt_start {
        None => 0,
        Some(n) if n > 0 && n <= b.deliveries => (b.deliveries - n + 1).min(12) as usize,
        _ => return Err(invalid()),
    };
    if v.len() != expected
        || v.len() > 12
        || v.iter().any(|r| {
            r.ordinal <= 0
                || r.ordinal > b.deliveries
                || r.due <= 0
                || r.generated < r.due
                || r.digest.len() != 64
                || !r
                    .digest
                    .bytes()
                    .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
        })
        || v.windows(2).any(|w| {
            w[1].ordinal.checked_add(1) != Some(w[0].ordinal)
                || w[1].due >= w[0].due
                || w[1].generated > w[0].generated
        })
    {
        return Err(invalid());
    }
    if let Some(r) = v.first() {
        if r.ordinal != b.deliveries
            || Some(r.due) != b.last_due
            || Some(r.generated) != b.generated
            || b.body
                .as_ref()
                .is_none_or(|t| crate::library::digest(t.as_bytes()) != r.digest)
        {
            return Err(invalid());
        }
    }
    Ok(v)
}
pub fn recurring_list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<RecurringBriefing>> {
    let mut q=c.prepare("SELECT id,chat_id,rule,next_due,offset_minutes,named_label,status,generated_at,last_due,body,delivery_count,revision,receipt_start FROM recurring_local_briefings WHERE bot_id=? ORDER BY next_due,id LIMIT 33")?;
    let mut rows = q
        .query_map([bot], |r| {
            let raw: String = r.get(2)?;
            let rule =
                serde_json::from_str::<crate::zoned_calendar::Rule>(&raw).map_err(|_| invalid())?;
            let b = RecurringBriefing {
                id: r.get(0)?,
                bot,
                chat: r.get(1)?,
                rule,
                next_due: r.get(3)?,
                offset: r.get(4)?,
                named_label: r.get(5)?,
                status: r.get(6)?,
                generated: r.get(7)?,
                last_due: r.get(8)?,
                body: r.get(9)?,
                deliveries: r.get(10)?,
                revision: r.get(11)?,
                receipts: vec![],
                receipt_start: r.get(12)?,
            };
            if raw.len() > 512
                || b.id <= 0
                || b.chat < 0
                || b.next_due <= 0
                || b.named_label.len() > 160
                || b.named_label.chars().any(char::is_control)
                || from_epoch_seconds(b.next_due, b.offset).is_err()
                || !matches!(b.status.as_str(), "active" | "paused" | "cancelled")
                || b.deliveries < 0
                || b.revision <= 0
                || match (b.generated, b.last_due, &b.body) {
                    (None, None, None) => b.deliveries != 0,
                    (Some(g), Some(d), Some(t)) => {
                        b.deliveries == 0 || d <= 0 || g < d || d >= b.next_due || t.len() > 8192
                    }
                    _ => true,
                }
            {
                return Err(invalid());
            }
            Ok(b)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    for b in &mut rows {
        b.receipts = receipt_list(c, b)?;
    }
    Ok(rows)
}
fn save_recurring(
    tx: &Transaction<'_>,
    p: &Preview,
    rule: &crate::zoned_calendar::Rule,
) -> rusqlite::Result<()> {
    if recurring_list(tx, p.bot)?.len() >= 32 || p.due.len() != 1 {
        return Err(invalid());
    }
    let raw = serde_json::to_string(rule).map_err(|_| invalid())?;
    tx.execute("INSERT INTO recurring_local_briefings(bot_id,chat_id,rule,next_due,offset_minutes,named_label,status) VALUES(?,?,?,?,?,?,'active')",params![p.bot,p.chat,raw,p.due[0],p.offsets[0],p.named_labels[0]])?;
    Ok(())
}
pub fn cancel_recurring(
    tx: &Transaction<'_>,
    bot: i64,
    b: &RecurringBriefing,
) -> rusqlite::Result<()> {
    if b.bot != bot || b.status == "cancelled" || !recurring_list(tx, bot)?.contains(b) {
        return Err(invalid());
    }
    if tx.execute(
        "UPDATE recurring_local_briefings SET status='cancelled',revision=revision+1 WHERE id=? AND bot_id=? AND revision=?",
        params![b.id, bot,b.revision],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyReview {
    pub briefing: RecurringBriefing,
    pub resume: Option<crate::zoned_calendar::Occurrence>,
    pause: crate::dispatch_pause::Pause,
    until: i64,
}
pub fn review_policy(
    c: &Connection,
    bot: i64,
    chat: i64,
    b: &RecurringBriefing,
    now: i64,
) -> rusqlite::Result<PolicyReview> {
    if now<0||b.bot!=bot||b.chat!=chat||!recurring_list(c,bot)?.contains(b)||
        !c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let pause = crate::dispatch_pause::get(c)?;
    let resume = match b.status.as_str() {
        "active" => None,
        "paused" if !pause.paused && b.generated.is_none_or(|t| now >= t) => {
            Some(b.rule.next_after(now).map_err(|_| invalid())?)
        }
        _ => return Err(invalid()),
    };
    Ok(PolicyReview {
        briefing: b.clone(),
        resume,
        pause,
        until: now.checked_add(300).ok_or_else(invalid)?,
    })
}
pub fn apply_policy(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &PolicyReview,
    now: i64,
) -> rusqlite::Result<()> {
    if now >= r.until
        || now < r.until.checked_sub(300).ok_or_else(invalid)?
        || review_policy(tx, bot, chat, &r.briefing, r.until - 300)? != *r
        || r.resume
            .as_ref()
            .is_some_and(|o| r.briefing.rule.next_after(now).ok().as_ref() != Some(o))
    {
        return Err(invalid());
    }
    let b = &r.briefing;
    let rev = b.revision.checked_add(1).ok_or_else(invalid)?;
    let n = if let Some(o) = &r.resume {
        tx.execute("UPDATE recurring_local_briefings SET status='active',next_due=?,offset_minutes=?,named_label=?,revision=? WHERE id=? AND revision=? AND status='paused'",params![o.due,o.offset,o.label,rev,b.id,b.revision])?
    } else {
        tx.execute("UPDATE recurring_local_briefings SET status='paused',revision=? WHERE id=? AND revision=? AND status='active'",params![rev,b.id,b.revision])?
    };
    if n != 1 {
        return Err(invalid());
    }
    Ok(())
}
fn tick_recurring(tx: &Transaction<'_>, bot: i64, now: i64) -> rusqlite::Result<bool> {
    let Some(b) = recurring_list(tx, bot)?
        .into_iter()
        .find(|r| r.status == "active" && r.next_due <= now)
    else {
        return Ok(false);
    };
    if !crate::runs::owner_exists(tx, bot, b.chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [b.chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        cancel_recurring(tx, bot, &b)?;
        return Ok(true);
    }
    let old = b.rule.next_after(b.next_due - 1);
    let next = b.rule.next_after(now);
    if !old.is_ok_and(|o| {
        o.due == b.next_due
            && o.offset == b.offset
            && crate::zoned_calendar::validate_identity(&b.rule, b.bot, b.id, &o).is_ok()
    }) || !next
        .as_ref()
        .is_ok_and(|o| crate::zoned_calendar::validate_identity(&b.rule, b.bot, b.id, o).is_ok())
    {
        tx.execute(
            "UPDATE recurring_local_briefings SET status='paused',revision=revision+1 WHERE id=? AND bot_id=?",
            params![b.id, bot],
        )?;
        return Ok(true);
    }
    let next = next.map_err(|_| invalid())?;
    let content = body(tx, bot, now)?;
    let count = b.deliveries.checked_add(1).ok_or_else(invalid)?;
    if b.generated.is_some_and(|g| now < g) {
        return Err(invalid());
    }
    let revision = b.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute(
        "INSERT INTO recurring_briefing_receipts VALUES(?,?,?,?,?)",
        params![
            b.id,
            count,
            b.next_due,
            now,
            crate::library::digest(content.as_bytes())
        ],
    )?;
    tx.execute(
        "DELETE FROM recurring_briefing_receipts WHERE briefing_id=? AND ordinal<=?",
        params![b.id, count.saturating_sub(12)],
    )?;
    if tx.execute("UPDATE recurring_local_briefings SET next_due=?,offset_minutes=?,named_label=?,generated_at=?,last_due=?,body=?,delivery_count=?,revision=?,receipt_start=coalesce(receipt_start,?) WHERE id=? AND bot_id=? AND status='active' AND next_due=? AND revision=?",params![next.due,next.offset,next.label,now,b.next_due,content,count,revision,count,b.id,bot,b.next_due,b.revision])?!=1{return Err(invalid());}
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_briefing_pause_resume_receipts_and_migration() {
        use crate::{app::State, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-briefing-policy-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = state.active_bot_id();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let now = 1_800_000_000;
        let p = Preview::prepare(
            bot,
            chat,
            now,
            "2027-03-07 02:30\nweekly forever",
            "America/Chicago;earlier;skip",
            true,
            "",
        )
        .unwrap();
        store.save_calendar(&p, now).unwrap();
        let b = store.recurring_briefings(bot).unwrap().remove(0);
        let pause = review_policy(store.connection(), bot, chat, &b, now).unwrap();
        assert!(
            store
                .intelligence_write(|tx| apply_policy(tx, bot, chat, &pause, now + 300))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| apply_policy(tx, bot, chat + 1, &pause, now))
                .is_err()
        );
        store
            .intelligence_write(|tx| apply_policy(tx, bot, chat, &pause, now))
            .unwrap();
        let paused = store.recurring_briefings(bot).unwrap().remove(0);
        assert_eq!(paused.status, "paused");
        assert!(!store.tick_briefing(bot, b.next_due + 21 * 86400).unwrap());
        let later = b.next_due + 21 * 86400;
        let resume = review_policy(store.connection(), bot, chat, &paused, later).unwrap();
        let global = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, global, true))
            .unwrap();
        let global = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, global, false))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| apply_policy(tx, bot, chat, &resume, later))
                .is_err()
        );
        let resume = review_policy(store.connection(), bot, chat, &paused, later).unwrap();
        store
            .intelligence_write(|tx| apply_policy(tx, bot, chat, &resume, later))
            .unwrap();
        let active = store.recurring_briefings(bot).unwrap().remove(0);
        assert_eq!(active.revision, 3);
        assert!(active.next_due > later);
        assert!(
            store
                .intelligence_write(|tx| apply_policy(tx, bot, chat, &pause, now))
                .is_err()
        );
        assert!(!store.tick_briefing(bot, later).unwrap());
        for _ in 0..14 {
            let next = store.recurring_briefings(bot).unwrap().remove(0);
            assert!(store.tick_briefing(bot, next.next_due).unwrap());
            assert!(!store.tick_briefing(bot, next.next_due).unwrap());
        }
        let delivered = store.recurring_briefings(bot).unwrap().remove(0);
        assert_eq!(delivered.deliveries, 14);
        assert_eq!(delivered.receipts.len(), 12);
        assert_eq!(delivered.receipts[0].ordinal, 14);
        assert_eq!(delivered.receipts[11].ordinal, 3);
        assert_eq!(
            delivered.receipts[0].digest,
            crate::library::digest(delivered.body.as_ref().unwrap().as_bytes())
        );
        assert!(store.recurring_briefings(bot + 1).unwrap().is_empty());
        assert!(store.runs().unwrap().is_empty());
        drop(store);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        assert_eq!(store.recurring_briefings(bot).unwrap()[0], delivered);
        // Missing post-upgrade receipt is not interpreted as legacy history.
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "DELETE FROM recurring_briefing_receipts WHERE briefing_id=? AND ordinal=14",
                    [delivered.id],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(store.recurring_briefings(bot).is_err());
        drop(store);
        // Reconstruct the old schema with its actual latest-only record. An
        // upgrade preserves count/body, but must not invent receipt history.
        let c = Connection::open(&path).unwrap();
        c.execute_batch("DROP TABLE recurring_briefing_receipts;ALTER TABLE recurring_local_briefings DROP COLUMN receipt_start;ALTER TABLE recurring_local_briefings DROP COLUMN revision;").unwrap();
        drop(c);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let legacy = store.recurring_briefings(bot).unwrap().remove(0);
        assert_eq!(legacy.deliveries, 14);
        assert_eq!(legacy.body, delivered.body);
        assert!(legacy.receipts.is_empty());
        assert!(store.tick_briefing(bot, legacy.next_due).unwrap());
        let next = store.recurring_briefings(bot).unwrap().remove(0);
        assert_eq!(next.deliveries, 15);
        assert_eq!(next.receipts.len(), 1);
        assert_eq!(next.receipts[0].ordinal, 15);
        store.cancel_recurring_briefing(bot, &next).unwrap();
        assert!(!store.tick_briefing(bot, next.next_due).unwrap());
        assert!(store.runs().unwrap().is_empty());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn indefinite_local_briefing_replaces_latest_snapshot_without_dispatch() {
        use crate::{app::State, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-recurring-briefing-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let now = 1_800_000_000;
        let p = Preview::prepare(
            0,
            chat,
            now,
            "2027-03-07 02:30\nweekly forever",
            "America/Chicago;earlier;skip",
            true,
            "",
        )
        .unwrap();
        store.save_calendar(&p, now).unwrap();
        let b = store.recurring_briefings(0).unwrap().remove(0);
        assert!(!store.tick_briefing(0, b.next_due - 1).unwrap());
        assert!(store.tick_briefing(0, b.next_due).unwrap());
        let next = store.recurring_briefings(0).unwrap().remove(0);
        assert_eq!(next.deliveries, 1);
        assert_eq!(next.next_due - b.next_due, 14 * 86400 - 3600);
        assert!(
            next.body
                .as_ref()
                .unwrap()
                .contains("Project prerequisites")
        );
        assert!(!store.tick_briefing(0, b.next_due).unwrap());
        assert!(store.recurring_briefings(1).unwrap().is_empty());
        drop(store);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        assert!(store.tick_briefing(0, next.next_due + 21 * 86400).unwrap());
        let last = store.recurring_briefings(0).unwrap().remove(0);
        assert_eq!(last.deliveries, 2);
        assert!(last.next_due > next.next_due + 21 * 86400);
        assert!(store.cancel_recurring_briefing(0, &next).is_err());
        store.cancel_recurring_briefing(0, &last).unwrap();
        assert!(!store.tick_briefing(0, last.next_due).unwrap());
        assert!(store.runs().unwrap().is_empty());
        assert_eq!(store.recurring_briefings(0).unwrap()[0].body, last.body);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn named_calendar_persists_finite_recurrence_and_reviewed_zone() {
        use crate::{app::State, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-zoned-calendar-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let p = Preview::prepare(
            0,
            chat,
            1_800_000_000,
            "2027-03-07 02:30\nweekly 3",
            "America/Chicago;earlier;skip",
            true,
            "",
        )
        .unwrap();
        assert_eq!(p.offsets, [-360, -300]);
        assert_eq!(p.skipped.len(), 1);
        store.save_calendar(&p, 1_800_000_000).unwrap();
        let b = store.briefings(0).unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].offset, -300);
        assert!(b[1].named_label.contains("America/Chicago"));
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn absolute_calendar_and_local_briefings_are_durable_and_reviewed() {
        use crate::{app::State, storage::Store};
        let path =
            std::env::temp_dir().join(format!("tara-calendar-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let now = 1_800_000_000;
        let local = from_epoch_seconds(now + 3600, -360).unwrap();
        let input = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            local.year, local.month, local.day, local.hour, local.minute
        );
        let p = Preview::prepare(0, chat, now, &input, "-360", false, "note: Synthetic").unwrap();
        store.save_calendar(&p, now).unwrap();
        assert_eq!(store.schedules().unwrap().valid[0].due, p.due[0] as u64);
        assert!(store.runs().unwrap().is_empty());
        let b = Preview::prepare(0, chat, now, &input, "-360", true, "").unwrap();
        store.save_calendar(&b, now).unwrap();
        assert!(store.save_calendar(&b, now).is_err());
        assert!(!store.tick_briefing(0, now).unwrap());
        assert!(store.tick_briefing(0, b.due[0]).unwrap());
        assert!(!store.tick_briefing(0, b.due[0]).unwrap());
        assert!(store.briefings(1).unwrap().is_empty());
        assert!(store.runs().unwrap().is_empty());
        drop(store);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = s.store.unwrap();
        let done = store.briefings(0).unwrap().remove(0);
        assert_eq!(done.status, "ready");
        assert!(done.body.unwrap().contains("No matching local records"));
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
