//! Local, explicitly imported agent library. No remote storage or automatic upload.
use rusqlite::{Connection, Transaction, params};
use std::{io::Read, path::Path};

pub const MAX_TEXT: usize = 64 * 1024;
const MAX_IMAGE: usize = 12 * 1024 * 1024;
const MAX_EDGE: u32 = 384;
const MAX_ITEMS: i64 = 48;

pub struct Entry {
    pub id: i64,
    pub bot: i64,
    pub name: String,
    pub text: Option<String>,
    pub pixels: Option<rune::Pixels>,
    pub original: Option<OriginalInfo>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalInfo {
    pub name: String,
    pub sha256: String,
    pub size: usize,
}
struct Original {
    name: String,
    bytes: Vec<u8>,
}
pub struct Import {
    name: String,
    kind: &'static str,
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    original: Option<Original>,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_library(
    id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('text','image')),body BLOB NOT NULL,
    width INTEGER NOT NULL,height INTEGER NOT NULL,created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CHECK((kind='text' AND width=0 AND height=0 AND length(body)<=65536) OR
    (kind='image' AND width BETWEEN 1 AND 384 AND height BETWEEN 1 AND 384 AND length(body)=width*height*4))
    );
    CREATE TABLE IF NOT EXISTS library_original_documents(
        library_id INTEGER PRIMARY KEY REFERENCES local_library(id) ON DELETE CASCADE,
        name TEXT NOT NULL, body BLOB NOT NULL CHECK(length(body) BETWEEN 1 AND 8388608),
        sha256 TEXT NOT NULL CHECK(length(sha256)=64),
        text_sha256 TEXT NOT NULL CHECK(length(text_sha256)=64)
    );")
}
pub(crate) fn bytes(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    #[cfg(unix)]
    let file = std::fs::File::from(
        rustix::fs::open(
            path,
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::NONBLOCK
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|_| "Choose a regular local file, not a link.")?,
    );
    #[cfg(not(unix))]
    let file = std::fs::File::open(path).map_err(|_| "Could not open file.")?;
    let meta = file.metadata().map_err(|_| "Could not read metadata.")?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err("File is not regular or exceeds the size limit.".into());
    }
    let mut data = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "Could not read file.")?;
    if data.len() > limit {
        return Err("File exceeds the size limit.".into());
    }
    Ok(data)
}
pub fn read(path: &Path, media: bool) -> Result<Import, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Untitled")
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect::<String>();
    if media {
        let raw = bytes(path, MAX_IMAGE)?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(raw))
            .with_guessed_format()
            .map_err(|_| "Unrecognized image.")?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|_| "Choose a PNG, JPEG or WebP image up to 4096 pixels per edge.")?
            .thumbnail(MAX_EDGE, MAX_EDGE)
            .to_rgba8();
        let (width, height) = image.dimensions();
        Ok(Import {
            name,
            kind: "image",
            bytes: image.into_raw(),
            width,
            height,
            original: None,
        })
    } else {
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let document = matches!(ext.as_str(), "pdf" | "docx");
        let (name, data, original) = if document {
            let raw = bytes(path, crate::resume::MAX_DOCUMENT)?;
            let data = crate::resume::extract(&ext, raw.clone())?;
            (
                format!(
                    "{}.extracted.txt",
                    name.chars().take(100).collect::<String>()
                ),
                data,
                Some(Original { name, bytes: raw }),
            )
        } else {
            (name, bytes(path, MAX_TEXT)?, None)
        };
        let text =
            std::str::from_utf8(&data).map_err(|_| "Only UTF-8 text, PDF or DOCX is supported.")?;
        if text.contains('\0') || text.trim().is_empty() {
            return Err("Choose a nonempty plain text file.".into());
        }
        Ok(Import {
            name,
            kind: "text",
            bytes: data,
            width: 0,
            height: 0,
            original,
        })
    }
}
pub fn insert(tx: &Transaction<'_>, bot: i64, item: Import) -> rusqlite::Result<()> {
    let exists: bool =
        tx.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)", [bot], |r| {
            r.get(0)
        })?;
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM local_library WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if !exists || count >= MAX_ITEMS {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if let Some(o) = &item.original {
        let (owned,total):(i64,i64)=tx.query_row("SELECT coalesce(sum(CASE WHEN l.bot_id=? THEN length(o.body) ELSE 0 END),0),coalesce(sum(length(o.body)),0) FROM library_original_documents o JOIN local_library l ON l.id=o.library_id",[bot],|r|Ok((r.get(0)?,r.get(1)?)))?;
        if owned + o.bytes.len() as i64 > 32 * 1024 * 1024
            || total + o.bytes.len() as i64 > 128 * 1024 * 1024
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
    }
    let text_hash = digest(&item.bytes);
    tx.execute(
        "INSERT INTO local_library(bot_id,name,kind,body,width,height) VALUES(?,?,?,?,?,?)",
        params![
            bot,
            item.name,
            item.kind,
            item.bytes,
            item.width,
            item.height
        ],
    )?;
    if let Some(o) = item.original {
        let hash = digest(&o.bytes);
        tx.execute("INSERT INTO library_original_documents(library_id,name,body,sha256,text_sha256) VALUES(?,?,?,?,?)",params![tx.last_insert_rowid(),o.name,o.bytes,hash,text_hash])?;
    }
    Ok(())
}
pub fn digest(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub fn original(
    conn: &Connection,
    bot: i64,
    id: i64,
) -> rusqlite::Result<Option<(OriginalInfo, Vec<u8>)>> {
    use rusqlite::OptionalExtension;
    let row=conn.query_row("SELECT o.name,o.body,o.sha256,o.text_sha256,l.body FROM library_original_documents o JOIN local_library l ON l.id=o.library_id WHERE l.bot_id=? AND l.id=? AND l.kind='text'",params![bot,id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Vec<u8>>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Vec<u8>>(4)?))).optional()?;
    row.map(|(name, body, sha256, text_hash, text)| {
        if body.is_empty()
            || body.len() > crate::resume::MAX_DOCUMENT
            || digest(&body) != sha256
            || digest(&text) != text_hash
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok((
            OriginalInfo {
                name,
                sha256,
                size: body.len(),
            },
            body,
        ))
    })
    .transpose()
}
/// Explicit local export, never replace an existing file or symlink.
#[cfg(test)]
pub fn export_original(path: &Path, body: &[u8]) -> Result<(), String> {
    use std::io::Write;
    if body.is_empty() || body.len() > crate::resume::MAX_DOCUMENT {
        return Err("Original file exceeds the document limit.".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Could not create a new file; existing files are never overwritten.")?;
    file.write_all(body)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Export failed; the newly created file may be incomplete.".into())
}
pub fn list(conn: &Connection, bot: i64) -> rusqlite::Result<Vec<Entry>> {
    let mut q=conn.prepare("SELECT id,name,kind,body,width,height FROM local_library WHERE bot_id=? ORDER BY id DESC LIMIT 48")?;
    q.query_map([bot], |r| {
        let id = r.get(0)?;
        let name = r.get(1)?;
        let kind: String = r.get(2)?;
        let bytes: Vec<u8> = r.get(3)?;
        let (text, pixels) = if kind == "text" && bytes.len() <= MAX_TEXT {
            (
                Some(String::from_utf8(bytes).map_err(|_| rusqlite::Error::InvalidQuery)?),
                None,
            )
        } else if kind == "image" {
            let w: u32 = r.get(4)?;
            let h: u32 = r.get(5)?;
            if w == 0
                || h == 0
                || w > MAX_EDGE
                || h > MAX_EDGE
                || bytes.len() != w as usize * h as usize * 4
            {
                return Err(rusqlite::Error::InvalidQuery);
            }
            (None, Some(rune::Pixels::from_rgba(w, h, bytes)))
        } else {
            return Err(rusqlite::Error::InvalidQuery);
        };
        Ok(Entry {
            id,
            bot,
            name,
            text,
            pixels,
            original: original(conn, bot, id)?.map(|(info, _)| info),
        })
    })?
    .collect()
}
/// Rename only the current display name of an unpinned, agent-owned Library entry.
pub fn rename(
    tx: &Transaction<'_>,
    bot: i64,
    id: i64,
    expected_name: &str,
    new_name: &str,
) -> rusqlite::Result<()> {
    let name = new_name.trim();
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.len() > 480
        || name.chars().count() > 120
        || new_name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        return Err(rusqlite::Error::InvalidQuery);
    }

    // Check the edit snapshot and all historical resume pins in the same write.
    if tx.execute(
        "UPDATE local_library SET name=?
         WHERE id=? AND bot_id=? AND name=?
           AND NOT EXISTS (SELECT 1 FROM job_resume_versions WHERE library_id=local_library.id)",
        params![name, id, bot, expected_name],
    )? != 1
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}

pub fn remove(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM library_original_documents WHERE library_id=? AND EXISTS(SELECT 1 FROM local_library WHERE id=? AND bot_id=?)",params![id,id,bot])?;
    if tx.execute(
        "DELETE FROM local_library WHERE id=? AND bot_id=?",
        params![id, bot],
    )? != 1
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_is_bounded_and_owner_scoped() {
        let root = std::env::temp_dir().join(format!("tara-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let file = root.join("fixture.txt");
        std::fs::write(&file, "Synthetic document").unwrap();
        let mut db = Connection::open(root.join("fixture.sqlite3")).unwrap();
        db.execute_batch(
            "CREATE TABLE bots(id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0),(1);",
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        migrate(&tx).unwrap();
        insert(&tx, 0, read(&file, false).unwrap()).unwrap();
        tx.commit().unwrap();
        drop(db);
        let mut db = Connection::open(root.join("fixture.sqlite3")).unwrap();
        let entries = list(&db, 0).unwrap();
        assert_eq!(entries[0].text.as_deref(), Some("Synthetic document"));
        assert!(list(&db, 1).unwrap().is_empty());
        let tx = db.transaction().unwrap();
        assert!(remove(&tx, 1, entries[0].id).is_err());
        remove(&tx, 0, entries[0].id).unwrap();
        tx.commit().unwrap();
        let img = root.join("fixture.png");
        image::RgbaImage::from_pixel(800, 400, image::Rgba([70, 90, 110, 255]))
            .save(&img)
            .unwrap();
        let item = read(&img, true).unwrap();
        assert_eq!((item.width, item.height), (384, 192));
        let tx = db.transaction().unwrap();
        insert(&tx, 1, item).unwrap();
        tx.commit().unwrap();
        assert!(list(&db, 0).unwrap().is_empty());
        assert!(list(&db, 1).unwrap()[0].pixels.is_some());
        std::fs::write(&file, vec![b'x'; MAX_TEXT + 1]).unwrap();
        assert!(read(&file, false).is_err());
        #[cfg(unix)]
        {
            let link = root.join("link");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(read(&link, false).is_err());
        }
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn rename_fixture() -> (Connection, i64) {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE bots(id INTEGER PRIMARY KEY);
             INSERT INTO bots VALUES(0),(1);
             CREATE TABLE job_resume_versions(
                 id INTEGER PRIMARY KEY, library_id INTEGER NOT NULL
             );",
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        migrate(&tx).unwrap();
        insert(
            &tx,
            0,
            Import {
                name: "source.pdf.extracted.txt".into(),
                kind: "text",
                bytes: b"Synthetic text".to_vec(),
                width: 0,
                height: 0,
                original: Some(Original {
                    name: "source.pdf".into(),
                    bytes: b"Synthetic original".to_vec(),
                }),
            },
        )
        .unwrap();
        let id = tx.last_insert_rowid();
        tx.commit().unwrap();
        (db, id)
    }

    #[test]
    fn rename_preserves_identity_content_and_original() {
        let (mut db, id) = rename_fixture();
        let original_before = original(&db, 0, id).unwrap().unwrap();
        let metadata = |conn: &Connection| -> (String, u32, u32, String) {
            conn.query_row(
                "SELECT kind,width,height,created_at FROM local_library WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
        };
        let metadata_before = metadata(&db);
        let name = "🗂".repeat(120);
        assert_eq!(name.len(), 480);
        let tx = db.transaction().unwrap();
        rename(
            &tx,
            0,
            id,
            "source.pdf.extracted.txt",
            &format!("  {name}  "),
        )
        .unwrap();
        rename(&tx, 0, id, &name, &name).unwrap();
        tx.commit().unwrap();

        let entries = list(&db, 0).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!((entries[0].id, entries[0].bot), (id, 0));
        assert_eq!(entries[0].name, name);
        assert_eq!(entries[0].text.as_deref(), Some("Synthetic text"));
        assert_eq!(metadata(&db), metadata_before);
        // Reading the original checks both stored hashes against their contents.
        assert_eq!(original(&db, 0, id).unwrap().unwrap(), original_before);
    }

    #[test]
    fn rename_rejects_wrong_owner_and_stale_snapshot() {
        let (mut db, id) = rename_fixture();
        let initial = "source.pdf.extracted.txt";
        let tx = db.transaction().unwrap();
        assert!(rename(&tx, 1, id, initial, initial).is_err());
        rename(&tx, 0, id, initial, "Current.txt").unwrap();
        assert!(rename(&tx, 0, id, initial, "Old edit.txt").is_err());
        tx.commit().unwrap();
        assert_eq!(list(&db, 0).unwrap()[0].name, "Current.txt");
        assert!(list(&db, 1).unwrap().is_empty());
    }

    #[test]
    fn rename_rejects_invalid_filenames() {
        let (mut db, id) = rename_fixture();
        let initial = "source.pdf.extracted.txt";
        let tx = db.transaction().unwrap();
        let too_many_chars = "a".repeat(121);
        let too_many_bytes = "🗂".repeat(121);
        for name in [
            "",
            " \u{a0} ",
            " . ",
            "..",
            "a/b",
            r"a\b",
            "a\nb",
            "\tvalid.txt",
            "a\0b",
            &too_many_chars,
            &too_many_bytes,
        ] {
            assert!(rename(&tx, 0, id, initial, name).is_err(), "{name:?}");
        }
        tx.commit().unwrap();
        assert_eq!(list(&db, 0).unwrap()[0].name, initial);
    }

    #[test]
    fn rename_rejects_historical_resume_pin_even_if_name_matches() {
        let (mut db, id) = rename_fixture();
        let initial = "source.pdf.extracted.txt";
        let tx = db.transaction().unwrap();
        tx.execute(
            "INSERT INTO local_library(bot_id,name,kind,body,width,height)
             SELECT bot_id,'newer.txt',kind,body,width,height FROM local_library WHERE id=?",
            [id],
        )
        .unwrap();
        let newer_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO job_resume_versions(library_id) VALUES(?),(?)",
            params![id, newer_id],
        )
        .unwrap();
        assert!(rename(&tx, 0, id, initial, "Renamed.txt").is_err());
        assert!(rename(&tx, 0, id, initial, initial).is_err());
        tx.commit().unwrap();

        let entries = list(&db, 0).unwrap();
        let older = entries.iter().find(|entry| entry.id == id).unwrap();
        assert_eq!(older.name, initial);
        let historical_id: i64 = db
            .query_row(
                "SELECT library_id FROM job_resume_versions ORDER BY id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(historical_id, id);
    }
}
