//! Structured local artifacts, separate from legacy text documents.
use crate::{document_block_model as blocks, presentation_slide_model as slides};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "content", deny_unknown_fields)]
pub enum Content {
    Document(blocks::Document),
    Presentation(slides::SlideDeck),
}
impl Content {
    pub fn title(&self) -> &str {
        match self {
            Self::Document(d) => &d.title,
            Self::Presentation(d) => &d.title,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Document(d) => blocks::validate_document(d),
            Self::Presentation(d) => slides::validate_deck(d),
        }
        .map_err(str::to_owned)
    }
    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.len() > 256 * 1024 {
            return Err("Structured artifact exceeds encoded input limit.".into());
        }
        let d: Self =
            serde_json::from_str(raw).map_err(|e| format!("Invalid structured artifact: {e}"))?;
        d.validate()?;
        Ok(d)
    }
    pub fn encode(&self) -> String {
        serde_json::to_string_pretty(self).expect("bounded typed content")
    }
    pub fn starter(deck: bool) -> Self {
        if deck {
            Self::Presentation(slides::SlideDeck {
                title: "New presentation".into(),
                slides: vec![slides::Slide {
                    id: 1,
                    title: "Title".into(),
                    bullets: vec![],
                    speaker_notes: None,
                }],
            })
        } else {
            Self::Document(blocks::Document {
                title: "New document".into(),
                blocks: vec![blocks::DocumentBlock {
                    id: 1,
                    kind: blocks::BlockKind::Heading,
                    text: "Summary".into(),
                }],
            })
        }
    }
    pub fn move_slide(
        &self,
        index: usize,
        expected: &slides::Slide,
        to: usize,
    ) -> Result<Self, String> {
        let Self::Presentation(d) = self else {
            return Err("Not a presentation.".into());
        };
        crate::presentation_slide_edit::edit_slide(
            d,
            index,
            expected,
            crate::presentation_slide_edit::SlideEdit::MoveTo(to),
        )
        .map(Self::Presentation)
        .map_err(str::to_owned)
    }
    pub fn replace_block(
        &self,
        expected: &blocks::DocumentBlock,
        text: &str,
    ) -> Result<Self, String> {
        let Self::Document(d) = self else {
            return Err("Not a document.".into());
        };
        crate::document_block_edit::replace_block(
            d,
            expected,
            blocks::DocumentBlock {
                text: text.into(),
                ..expected.clone()
            },
        )
        .map(Self::Document)
        .map_err(str::to_owned)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub content: Content,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_structured_artifacts(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),content TEXT NOT NULL CHECK(length(content)<=262144));")
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Record>> {
    let mut q=c.prepare("SELECT id,revision,content FROM local_structured_artifacts WHERE bot_id=? ORDER BY id DESC LIMIT 33")?;
    let records = q
        .query_map([bot], |r| {
            let raw: String = r.get(2)?;
            let a = Record {
                id: r.get(0)?,
                bot,
                revision: r.get(1)?,
                content: Content::parse(&raw).map_err(|_| invalid())?,
            };
            if a.id <= 0 || a.revision <= 0 {
                return Err(invalid());
            }
            Ok(a)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if records.len() > 32 {
        return Err(invalid());
    }
    Ok(records)
}
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    old: Option<&Record>,
    content: &Content,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)? || content.validate().is_err() {
        return Err(invalid());
    }
    let raw = serde_json::to_string(content).map_err(|_| invalid())?;
    if raw.len() > 262144 {
        return Err(invalid());
    }
    let current = list(tx, bot)?;
    if let Some(old) = old {
        if old.bot != bot
            || !current.contains(old)
            || std::mem::discriminant(&old.content) != std::mem::discriminant(content)
        {
            return Err(invalid());
        }
        let next = old.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute("UPDATE local_structured_artifacts SET revision=?,content=? WHERE id=? AND bot_id=? AND revision=?",params![next,raw,old.id,bot,old.revision])?!=1{return Err(invalid());}
    } else {
        if current.len() >= 32
            || tx.query_row("SELECT count(*) FROM local_structured_artifacts", [], |r| {
                r.get::<_, i64>(0)
            })? >= 256
        {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_structured_artifacts(bot_id,revision,content) VALUES(?,1,?)",
            params![bot, raw],
        )?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_revision_and_scope() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let d = Content::starter(false);
        assert_eq!(Content::parse(&d.encode()).unwrap(), d);
        save(&tx, 0, 10, None, &d).unwrap();
        let old = list(&tx, 0).unwrap().remove(0);
        assert!(list(&tx, 1).unwrap().is_empty());
        assert!(save(&tx, 1, 11, Some(&old), &d).is_err());
        let Content::Document(doc) = &d else { panic!() };
        let next = d.replace_block(&doc.blocks[0], "Revised").unwrap();
        save(&tx, 0, 10, Some(&old), &next).unwrap();
        assert!(save(&tx, 0, 10, Some(&old), &d).is_err());
        assert!(
            save(
                &tx,
                0,
                10,
                Some(&list(&tx, 0).unwrap()[0]),
                &Content::starter(true)
            )
            .is_err()
        );
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0].content, next);
    }
}
