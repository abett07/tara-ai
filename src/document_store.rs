//! Local editable text artifacts. No markup execution or external document service.
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Report,
    SlideOutline,
}
impl Kind {
    pub const ALL: [Self; 3] = [Self::Document, Self::Report, Self::SlideOutline];
    pub fn label(self) -> &'static str {
        match self {
            Self::Document => "Document",
            Self::Report => "Report",
            Self::SlideOutline => "Presentation outline",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Report => "report",
            Self::SlideOutline => "outline",
        }
    }
    pub fn starter(self) -> &'static str {
        match self {
            Self::Document => "",
            Self::Report => "Summary\n\nFindings\n\nSources\n\nNext steps\n",
            Self::SlideOutline => {
                "Slide 1: Title\n\nSlide 2: Objective\n\nSlide 3: Key points\n\nSlide 4: Next steps\n"
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub kind: Kind,
    pub title: String,
    pub body: String,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_documents(
        id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),
        kind TEXT NOT NULL CHECK(kind IN('document','report','outline')),
        title TEXT NOT NULL CHECK(length(title)<=160),body TEXT NOT NULL CHECK(length(body)<=65536));")
}
pub fn validate(title: &str, body: &str) -> Result<(), String> {
    if title.trim() != title
        || title.is_empty()
        || title.len() > 160
        || title.chars().any(char::is_control)
    {
        return Err("Title must be nonempty, printable, at most 160 UTF-8 bytes.".into());
    }
    if body.len() > 65536
        || body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        return Err("Body must be plain text, at most 64 KiB.".into());
    }
    Ok(())
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Document>> {
    let mut q=c.prepare("SELECT id,revision,kind,title,body FROM local_documents WHERE bot_id=? ORDER BY id DESC LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            let d = Document {
                id: r.get(0)?,
                bot,
                revision: r.get(1)?,
                kind: match r.get::<_, String>(2)?.as_str() {
                    "document" => Kind::Document,
                    "report" => Kind::Report,
                    "outline" => Kind::SlideOutline,
                    _ => return Err(invalid()),
                },
                title: r.get(3)?,
                body: r.get(4)?,
            };
            if d.id <= 0 || d.revision <= 0 || validate(&d.title, &d.body).is_err() {
                return Err(invalid());
            }
            Ok(d)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    Ok(rows)
}
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Document>,
    kind: Kind,
    title: &str,
    body: &str,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)? || validate(title, body).is_err() {
        return Err(invalid());
    }
    let rows = list(tx, bot)?;
    if let Some(old) = expected {
        if old.bot != bot || old.kind != kind || !rows.contains(old) {
            return Err(invalid());
        }
        let next = old.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute("UPDATE local_documents SET revision=?,title=?,body=? WHERE id=? AND bot_id=? AND revision=?",params![next,title,body,old.id,bot,old.revision])?!=1{return Err(invalid());}
    } else {
        if rows.len() >= 32 {
            return Err(invalid());
        }
        let count: i64 = tx.query_row("SELECT count(*) FROM local_documents", [], |r| r.get(0))?;
        if count >= 256 {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_documents(bot_id,revision,kind,title,body) VALUES(?,1,?,?,?)",
            params![bot, kind.key(), title, body],
        )?;
    }
    Ok(())
}
pub fn remove(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Document,
) -> rusqlite::Result<()> {
    if expected.bot != bot
        || !crate::runs::owner_exists(tx, bot, chat)?
        || !list(tx, bot)?.contains(expected)
    {
        return Err(invalid());
    }
    if tx.execute(
        "DELETE FROM local_documents WHERE id=? AND bot_id=? AND revision=?",
        params![expected.id, bot, expected.revision],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn export(d: &Document) -> Result<String, String> {
    validate(&d.title, &d.body)?;
    Ok(format!("{}\n\n{}", d.title, d.body))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_scope_and_stale_document_rejection() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        save(
            &tx,
            0,
            10,
            None,
            Kind::Report,
            "Synthetic",
            "Findings\nNone recorded.",
        )
        .unwrap();
        let d = list(&tx, 0).unwrap().remove(0);
        assert!(list(&tx, 1).unwrap().is_empty());
        assert!(save(&tx, 1, 11, Some(&d), d.kind, "Copy", "Other").is_err());
        assert!(save(&tx, 0, 10, Some(&d), Kind::Document, "Changed kind", "").is_err());
        save(&tx, 0, 10, Some(&d), d.kind, "Updated", "Reviewed.").unwrap();
        assert!(remove(&tx, 0, 10, &d).is_err());
        let next = list(&tx, 0).unwrap().remove(0);
        assert_eq!(next.revision, 2);
        assert_eq!(export(&next).unwrap(), "Updated\n\nReviewed.");
        assert!(save(&tx, 0, 10, Some(&next), next.kind, "Invalid", "\0").is_err());
        remove(&tx, 0, 10, &next).unwrap();
        assert!(list(&tx, 0).unwrap().is_empty());
    }
}
