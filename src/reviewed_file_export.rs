//! Explicit local Library export. No filesystem browsing, shell or model tool.
//! Exact source bytes and destination directory identity are rechecked at save.
use crate::{app::State, library, workspace::Section};
use rusqlite::{Connection, params};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    Original,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub bot: i64,
    pub id: i64,
    pub display: String,
    pub format: Format,
    pub name: String,
    pub size: usize,
    pub sha256: String,
}
pub fn source_for_entry(entry: &library::Entry, format: Format) -> Option<Source> {
    let (name, size, sha256) = match format {
        Format::Text => {
            let text = entry.text.as_ref()?;
            (
                format!("library-{}.txt", entry.id),
                text.len(),
                library::digest(text.as_bytes()),
            )
        }
        Format::Original => {
            let o = entry.original.as_ref()?;
            (o.name.clone(), o.size, o.sha256.clone())
        }
    };
    Some(Source {
        bot: entry.bot,
        id: entry.id,
        display: entry.name.clone(),
        format,
        name,
        size,
        sha256,
    })
}
fn checked_bytes(c: &Connection, expected: &Source) -> Result<Vec<u8>, String> {
    let (name, body): (String, Vec<u8>) = c
        .query_row(
            "SELECT name,body FROM local_library WHERE id=? AND bot_id=? AND kind='text'",
            params![expected.id, expected.bot],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| "Selected source unavailable.")?;
    if name != expected.display
        || body.is_empty()
        || body.len() > library::MAX_TEXT
        || std::str::from_utf8(&body).is_err()
    {
        return Err("Selected source changed or is unavailable.".into());
    }
    let bytes = match expected.format {
        Format::Text => {
            if expected.name != format!("library-{}.txt", expected.id) {
                return Err("Invalid text snapshot.".into());
            }
            body
        }
        Format::Original => {
            let (info, bytes) = library::original(c, expected.bot, expected.id)
                .map_err(|_| "Original integrity check failed.")?
                .ok_or("Original unavailable.")?;
            if info.name != expected.name
                || info.size != expected.size
                || info.sha256 != expected.sha256
            {
                return Err("Original changed.".into());
            }
            bytes
        }
    };
    if bytes.len() != expected.size
        || bytes.len() > crate::resume::MAX_DOCUMENT
        || library::digest(&bytes) != expected.sha256
    {
        return Err("Source bytes changed; review again.".into());
    }
    Ok(bytes)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub path: PathBuf,
    device: u64,
    inode: u64,
}
#[cfg(unix)]
fn directory(path: &Path) -> Result<(std::os::fd::OwnedFd, String, u64, u64), String> {
    use rustix::fs::{self, Mode, OFlags};
    let raw = path
        .to_str()
        .ok_or("Destination must be a UTF-8 absolute path.")?;
    if raw.len() > 4096 || !raw.starts_with('/') || raw.chars().any(char::is_control) {
        return Err("Invalid absolute destination.".into());
    }
    let mut parts = raw[1..].split('/').collect::<Vec<_>>();
    if parts
        .iter()
        .any(|s| s.is_empty() || matches!(*s, "." | "..") || s.len() > 255)
    {
        return Err("Choose an exact non-traversing destination path.".into());
    }
    let file = parts.pop().ok_or("Choose a filename.")?.to_owned();
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut fd =
        fs::open("/", flags, Mode::empty()).map_err(|_| "Cannot open destination root.")?;
    for p in parts {
        fd = fs::openat(&fd, p, flags, Mode::empty())
            .map_err(|_| "Destination folder unavailable or contains a symbolic link.")?;
    }
    let st = fs::fstat(&fd).map_err(|_| "Cannot verify destination folder.")?;
    if st.st_uid != rustix::process::geteuid().as_raw() || st.st_mode & 0o022 != 0 {
        return Err("Choose a folder owned by you and not writable by group or others.".into());
    }
    Ok((fd, file, st.st_dev as u64, st.st_ino as u64))
}
#[cfg(unix)]
fn absent(fd: &std::os::fd::OwnedFd, name: &str) -> Result<(), String> {
    match rustix::fs::statat(fd, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
        Err(rustix::io::Errno::NOENT) => Ok(()),
        _ => Err("Destination exists or cannot be verified. No overwrite.".into()),
    }
}
#[cfg(unix)]
pub fn preview_destination(path: &Path) -> Result<Destination, String> {
    let (fd, name, device, inode) = directory(path)?;
    absent(&fd, &name)?;
    Ok(Destination {
        path: path.to_owned(),
        device,
        inode,
    })
}
#[cfg(not(unix))]
pub fn preview_destination(_: &Path) -> Result<Destination, String> {
    Err("Reviewed directory verification is unavailable on this platform.".into())
}
#[cfg(unix)]
fn create_new(d: &Destination, bytes: &[u8]) -> Result<(), String> {
    use rustix::fs::{self, Mode, OFlags};
    use std::io::Write;
    if bytes.is_empty() || bytes.len() > crate::resume::MAX_DOCUMENT {
        return Err("Export exceeds bounds.".into());
    }
    let (fd, name, device, inode) = directory(&d.path)?;
    if (device, inode) != (d.device, d.inode) {
        return Err("Destination folder changed; review again.".into());
    }
    absent(&fd, &name)?;
    let file = fs::openat(
        &fd,
        name.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(|_| "Cannot create new file; existing files are never overwritten.")?;
    let mut file = std::fs::File::from(file);
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Export failed; the newly created file may be incomplete.".into())
}
#[cfg(not(unix))]
fn create_new(_: &Destination, _: &[u8]) -> Result<(), String> {
    Err("Reviewed local export unavailable.".into())
}
#[derive(Clone, Debug)]
pub struct Review {
    pub source: Source,
    pub destination: Destination,
    pub chat: i64,
    until: Instant,
}
#[derive(Default)]
pub struct Panel {
    pending: Option<(String, Source, i64, Instant)>,
    pub review: Option<Review>,
}
impl State {
    fn export_scope(&self, source: &Source, chat: i64) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Library)
            && !self.library_media
            && !self.current().archived
            && self.active_bot_id() == source.bot
            && self.current().id == chat
            && self.library_selected == Some(source.id)
    }
    pub fn begin_reviewed_file_export(&mut self, source: &Source) -> Option<String> {
        self.file_export = Panel::default();
        let chat = self.current().id;
        if !self.export_scope(source, chat) {
            return None;
        }
        if let Err(e) = checked_bytes(self.store.as_ref()?.connection(), source) {
            self.library_error = Some(e);
            return None;
        }
        let token = crate::native_session_auth::nonce().ok()?;
        self.file_export.pending = Some((
            token.clone(),
            source.clone(),
            chat,
            Instant::now() + Duration::from_secs(300),
        ));
        Some(token)
    }
    pub fn cancel_export_picker(&mut self, token: &str) {
        if self
            .file_export
            .pending
            .as_ref()
            .is_some_and(|(t, _, _, _)| t == token)
        {
            self.file_export.pending = None;
        }
    }
    pub fn review_export_destination(&mut self, token: &str, path: &Path) {
        if !self
            .file_export
            .pending
            .as_ref()
            .is_some_and(|(t, _, _, _)| t == token)
        {
            return;
        }
        let Some((_, source, chat, until)) = self.file_export.pending.take() else {
            return;
        };
        if !self.export_scope(&source, chat) || Instant::now() >= until {
            return;
        }
        let result = checked_bytes(self.store.as_ref().unwrap().connection(), &source)
            .and_then(|_| preview_destination(path));
        match result {
            Ok(destination) => {
                self.file_export.review = Some(Review {
                    source,
                    destination,
                    chat,
                    until: Instant::now() + Duration::from_secs(300),
                });
                self.library_error = None;
            }
            Err(e) => self.library_error = Some(e),
        }
    }
    pub fn confirm_reviewed_file_export(&mut self) {
        let Some(r) = self.file_export.review.take() else {
            return;
        };
        if !self.export_scope(&r.source, r.chat) || Instant::now() >= r.until {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = checked_bytes(self.store.as_ref().unwrap().connection(), &r.source)
            .and_then(|bytes| create_new(&r.destination, &bytes));
        match result {
            Ok(()) => {
                self.library_error = None;
                self.job_notice =
                    Some("Exact reviewed file exported locally. Source unchanged.".into());
            }
            Err(e) => self.library_error = Some(e),
        }
    }
}
pub fn button(source: Source, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant};
    let id = source.id;
    let format = source.format;
    Button::new(match format {
        Format::Text => "Review text export",
        Format::Original => "Review original document export",
    })
    .variant(ButtonVariant::Outline)
    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
        let Some(token) = s.begin_reviewed_file_export(&source) else {
            return;
        };
        tx.save_file(
            rune::file_dialog::FileDialogOptions {
                title: "Choose new local export destination".into(),
                file_name: Some(source.name.clone()),
                ..Default::default()
            },
            move |s: &mut State, result, _| match result {
                Ok(Some(path)) => s.review_export_destination(&token, &path),
                Ok(None) => s.cancel_export_picker(&token),
                Err(_) => {
                    s.cancel_export_picker(&token);
                    s.library_error = Some("Save dialog unavailable.".into());
                }
            },
        );
    })
    .build(k)
    .key(match format {
        Format::Text => format!("library-text-export-{id}"),
        Format::Original => format!("library-original-{id}"),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::storage::Store;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
    fn root() -> PathBuf {
        let p = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-reviewed-export-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&p).unwrap();
        p
    }
    #[test]
    fn reviewed_export_destination_collision_symlink_and_parent_replacement() {
        let p = root();
        let dest = p.join("new.txt");
        let r = preview_destination(&dest).unwrap();
        assert!(!dest.exists());
        create_new(&r, b"synthetic exact export").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"synthetic exact export");
        assert_eq!(
            std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(create_new(&r, b"overwrite").is_err());
        assert!(preview_destination(&dest).is_err());
        let link = p.join("link.txt");
        symlink(&dest, &link).unwrap();
        assert!(preview_destination(&link).is_err());
        let dangling = p.join("dangling.txt");
        symlink(p.join("absent.txt"), &dangling).unwrap();
        assert!(preview_destination(&dangling).is_err());
        let folder = p.join("folder");
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .unwrap();
        let shortcut = p.join("shortcut");
        symlink(&folder, &shortcut).unwrap();
        assert!(preview_destination(&shortcut.join("new.txt")).is_err());
        assert!(preview_destination(&folder.join("../bad.txt")).is_err());
        let review = preview_destination(&folder.join("new.txt")).unwrap();
        let old = p.join("old");
        std::fs::rename(&folder, &old).unwrap();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .unwrap();
        assert!(create_new(&review, b"wrong directory").is_err());
        assert!(!folder.join("new.txt").exists() && !old.join("new.txt").exists());
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o770)).unwrap();
        assert!(preview_destination(&folder.join("new.txt")).is_err());
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        let raced = preview_destination(&folder.join("new.txt")).unwrap();
        symlink(&dest, folder.join("new.txt")).unwrap();
        assert!(create_new(&raced, b"not allowed").is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"synthetic exact export");
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn reviewed_export_state_exact_selection_text_and_original() {
        let p = root();
        let db = p.join("fixture.sqlite");
        let mut s = State::from_store(Store::open(&db).unwrap()).unwrap();
        let text = p.join("import.txt");
        std::fs::write(&text, b"Synthetic text only").unwrap();
        s.open_library();
        let bot = s.active_bot_id();
        s.import_library(bot, &text, false);
        let entry = &s.library_entries[0];
        let source = source_for_entry(entry, Format::Text).unwrap();
        let dest = p.join("export.txt");
        assert!(s.begin_reviewed_file_export(&source).is_none());
        s.library_selected = Some(source.id);
        let first = s.begin_reviewed_file_export(&source).unwrap();
        let next = s.begin_reviewed_file_export(&source).unwrap();
        s.review_export_destination(&first, &dest);
        assert!(s.file_export.review.is_none());
        s.review_export_destination(&next, &dest);
        assert!(s.file_export.review.is_some());
        assert!(!dest.exists());
        s.file_export.review.as_mut().unwrap().until = Instant::now();
        s.confirm_reviewed_file_export();
        assert!(!dest.exists());
        let token = s.begin_reviewed_file_export(&source).unwrap();
        s.review_export_destination(&token, &dest);
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE local_library SET body=? WHERE id=?",
                    params![b"Changed bytes".as_slice(), source.id],
                )?;
                Ok(())
            })
            .unwrap();
        s.confirm_reviewed_file_export();
        assert!(!dest.exists());
        s.refresh_library();
        let source = source_for_entry(&s.library_entries[0], Format::Text).unwrap();
        let token = s.begin_reviewed_file_export(&source).unwrap();
        s.review_export_destination(&token, &dest);
        s.confirm_reviewed_file_export();
        assert_eq!(std::fs::read(&dest).unwrap(), b"Changed bytes");
        s.confirm_reviewed_file_export();
        let orig = p.join("resume.pdf");
        let raw = include_bytes!("../assets/tools/resume-fixture.pdf");
        std::fs::write(&orig, raw).unwrap();
        s.import_library(bot, &orig, false);
        let entry = s
            .library_entries
            .iter()
            .find(|e| e.original.is_some())
            .unwrap();
        let source = source_for_entry(entry, Format::Original).unwrap();
        s.library_selected = Some(source.id);
        let dest = p.join("copy.pdf");
        let token = s.begin_reviewed_file_export(&source).unwrap();
        s.review_export_destination(&token, &dest);
        assert!(!dest.exists());
        s.confirm_reviewed_file_export();
        assert_eq!(std::fs::read(&dest).unwrap(), raw);
        let mut foreign = source.clone();
        foreign.bot += 1;
        assert!(checked_bytes(s.store.as_ref().unwrap().connection(), &foreign).is_err());
        let token = s.begin_reviewed_file_export(&source).unwrap();
        s.show_chat();
        s.open_library();
        s.library_selected = Some(source.id);
        s.review_export_destination(&token, &p.join("stale.pdf"));
        assert!(s.file_export.review.is_none());
        assert!(!p.join("stale.pdf").exists());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
}
