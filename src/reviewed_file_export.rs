//! Explicit local Library and generated Spaces export. No filesystem browsing, shell or model tool.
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
    generated_pending: Option<GeneratedPending>,
    generated_review: Option<GeneratedReview>,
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

/// Saved source identity includes the full revision, content and table formulas.
#[derive(Clone, Debug, PartialEq)]
pub enum GeneratedSource {
    Structured(crate::structured_store::Record),
    Table(crate::table_store::Table),
    Grocery(crate::native_grocery_cart::Saved),
    RecipePlan(crate::native_recipe_plan::Saved),
    Fitness(crate::native_fitness_goal::Saved),
    DashboardReport(crate::native_dashboard_report::Saved),
    Itinerary(crate::native_itinerary::Saved),
    LearningPlan(crate::native_learning_plan::Saved),
    LivingReport(crate::native_living_report::Saved),
    Arrangement(crate::native_dashboard_arrangement::Saved),
    InventoryDashboard(crate::native_inventory_dashboard::Saved),
    TravelResearch(crate::native_travel_research::Saved),
}
impl GeneratedSource {
    fn bot(&self) -> i64 {
        match self {
            Self::Structured(r) => r.bot,
            Self::Table(t) => t.bot,
            Self::Grocery(r) => r.record.bot,
            Self::RecipePlan(r) => r.record.bot,
            Self::Fitness(r) => r.bot,
            Self::DashboardReport(r) => r.bot,
            Self::Itinerary(r) => r.record.bot,
            Self::LearningPlan(r) => r.record.bot,
            Self::LivingReport(r) => r.record.bot,
            Self::Arrangement(r) => r.bot,
            Self::InventoryDashboard(r) => r.record.bot,
            Self::TravelResearch(r) => r.record.bot,
        }
    }
    fn title(&self) -> &str {
        match self {
            Self::Structured(r) => r.content.title(),
            Self::Table(t) => &t.title,
            Self::Grocery(r) => &r.title,
            Self::RecipePlan(r) => &r.title,
            Self::Fitness(r) => r.title(),
            Self::DashboardReport(r) => &r.projection.widget.config.title,
            Self::Itinerary(r) => &r.title,
            Self::LearningPlan(r) => &r.title,
            Self::LivingReport(r) => &r.opened.inspection.page.draft.title,
            Self::Arrangement(_) => "Personalized dashboard",
            Self::InventoryDashboard(r) => &r.record.key,
            Self::TravelResearch(r) => &r.receipt.draft.title,
        }
    }
    fn description(&self) -> String {
        match self {
            Self::Structured(r) => format!(
                "{} #{} · revision {} · {}",
                match &r.content {
                    crate::structured_store::Content::Document(_) => "Document",
                    crate::structured_store::Content::Presentation(_) => "Presentation",
                },
                r.id,
                r.revision,
                self.title()
            ),
            Self::Table(t) => format!("Table #{} · revision {} · {}", t.id, t.revision, t.title),
            Self::Itinerary(r) => {
                format!("Local itinerary #{} r{}", r.record.key, r.record.revision)
            }
            Self::LivingReport(r) => {
                format!("Local living page {} r{}", r.record.key, r.record.revision)
            }
            Self::Arrangement(r) => format!("Personalized dashboard layout r{}", r.layout.revision),
            Self::TravelResearch(r) => {
                format!("Travel research {} r{}", r.record.key, r.record.revision)
            }
            Self::InventoryDashboard(r) => format!(
                "Inventory dashboard {} r{}",
                r.record.key, r.record.revision
            ),
            Self::LearningPlan(r) => format!(
                "Local learning plan #{} r{}",
                r.record.key, r.record.revision
            ),
            Self::DashboardReport(r) => format!(
                "Selected dashboard report #{} r{}",
                r.projection.widget.id, r.projection.widget.revision
            ),
            Self::Fitness(r) => format!(
                "Private fitness goal #{} r{} · plan r{}",
                r.goal.id, r.goal.revision, r.value.revision
            ),
            Self::RecipePlan(r) => format!(
                "Local {} #{} r{} · {}",
                r.record.kind, r.record.key, r.record.revision, r.title
            ),
            Self::Grocery(r) => format!(
                "Local grocery list/cart {} · revision {} · {}",
                r.record.key, r.record.revision, r.title
            ),
        }
    }
    fn check(&self, c: &Connection) -> Result<(), String> {
        // Read the complete bounded inventory; any malformed row denies export.
        let matches = match self {
            Self::Structured(r) => crate::structured_store::list(c, r.bot).map(|v| v.contains(r)),
            Self::Table(t) => crate::table_store::list(c, t.bot).map(|v| v.contains(t)),
            Self::Grocery(r) => Ok(crate::native_grocery_cart::exact_saved(c, r)),
            Self::RecipePlan(r) => Ok(crate::native_recipe_plan::exact_saved(c, r)),
            Self::Fitness(r) => Ok(crate::native_fitness_goal::exact_saved(c, r)),
            Self::DashboardReport(r) => Ok(crate::native_dashboard_report::exact_saved(c, r)),
            Self::Itinerary(r) => Ok(crate::native_itinerary::exact_saved(c, r)),
            Self::LearningPlan(r) => Ok(crate::native_learning_plan::exact_saved(c, r)),
            Self::LivingReport(r) => Ok(crate::native_living_report::exact_saved(c, r)),
            Self::Arrangement(r) => Ok(crate::native_dashboard_arrangement::exact_saved(c, r)),
            Self::InventoryDashboard(r) => Ok(crate::native_inventory_dashboard::exact_saved(c, r)),
            Self::TravelResearch(r) => Ok(crate::native_travel_research::exact_saved(c, r)),
        };
        if matches.unwrap_or(false) {
            Ok(())
        } else {
            Err("Source revision changed or inventory unavailable; review again.".into())
        }
    }
    fn serialize(&self, format: &str) -> Result<Vec<u8>, String> {
        use crate::structured_store::Content;
        let bytes = match (self, format) {
            (Self::Structured(r), f) => match (f, &r.content) {
                ("docx", Content::Document(d)) => crate::office_export::docx(d),
                ("pptx", Content::Presentation(d)) => crate::office_export::pptx(d),
                ("pdf", c) => crate::local_pdf::render(c),
                ("basic-pdf", c) => crate::artifact_pdf::render(c),
                ("odp", Content::Presentation(d)) => crate::presentation_export::render(d),
                ("txt", Content::Document(d)) => crate::document_plain_export::render_plain_text(d)
                    .map(String::into_bytes)
                    .map_err(str::to_owned),
                _ => Err("Unsupported export format.".into()),
            },
            (Self::Table(t), "csv") => t.data.to_csv().map(String::into_bytes),
            (Self::Grocery(r), "json") => Ok(r.export.as_bytes().to_vec()),
            (Self::RecipePlan(r), "json") => Ok(r.export.as_bytes().to_vec()),
            (Self::Fitness(r), f) => r.export(f),
            (Self::DashboardReport(r), "json") => Ok(r.bytes.clone()),
            (Self::Itinerary(r), "json") => Ok(r.export.as_bytes().to_vec()),
            (Self::LearningPlan(r), "json") => Ok(r.export.as_bytes().to_vec()),
            (Self::LivingReport(r), "json") => Ok(r.bytes.clone()),
            (Self::Arrangement(r), "json") => Ok(r.bytes.clone()),
            (Self::InventoryDashboard(r), "json") => Ok(r.bytes.clone()),
            (Self::TravelResearch(r), "json") => Ok(r.bytes.clone()),
            (Self::Table(t), "xlsx") => crate::office_export::xlsx(t),
            (Self::Table(t), "docx") => crate::office_export::table_report(t),
            (Self::Table(t), "pdf") => crate::local_pdf::table(t),
            _ => Err("Unsupported export format.".into()),
        }?;
        bounded_generated(&bytes)?;
        Ok(bytes)
    }
    fn filename(&self, format: &str) -> String {
        let extension = if format == "basic-pdf" { "pdf" } else { format };
        crate::artifact_export_name::suggest_export_name(self.title(), extension).unwrap_or_else(
            |_| {
                format!(
                    "{}.{}",
                    match self {
                        Self::Structured(_) => "artifact",
                        Self::Table(_) => "table",
                        Self::Grocery(_) => "grocery",
                        Self::RecipePlan(_) => "recipe-plan",
                        Self::Fitness(_) => "fitness",
                        Self::DashboardReport(_) => "dashboard-report",
                        Self::Itinerary(_) => "itinerary",
                        Self::LearningPlan(_) => "learning-plan",
                        Self::LivingReport(_) => "living-report",
                        Self::Arrangement(_) => "dashboard-arrangement",
                        Self::InventoryDashboard(_) => "inventory-dashboard",
                        Self::TravelResearch(_) => "travel-research",
                    },
                    extension
                )
            },
        )
    }
}
const MAX_GENERATED: usize = 2 * 1024 * 1024;
fn bounded_generated(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() || bytes.len() > MAX_GENERATED {
        Err("Export must contain bytes and fit the local 2 MiB limit.".into())
    } else {
        Ok(())
    }
}
struct GeneratedPending {
    token: String,
    source: GeneratedSource,
    format: String,
    bytes: Vec<u8>,
    sha256: String,
    size: usize,
    chat: i64,
    filter: usize,
    until: Instant,
}
impl GeneratedPending {
    fn check(&self, s: &State) -> Result<(), String> {
        if Instant::now() >= self.until
            || !s.generated_export_scope(&self.source, self.chat, self.filter)
        {
            return Err("Export expired or scope changed; review again.".into());
        }
        self.source.check(
            s.store
                .as_ref()
                .ok_or("Saved workspace unavailable.")?
                .connection(),
        )?;
        bounded_generated(&self.bytes)?;
        if self.bytes.len() != self.size || library::digest(&self.bytes) != self.sha256 {
            return Err("Serialized snapshot changed; review again.".into());
        }
        Ok(())
    }
}
struct GeneratedReview {
    snapshot: GeneratedPending,
    destination: Destination,
}
impl State {
    fn generated_export_scope(&self, source: &GeneratedSource, chat: i64, filter: usize) -> bool {
        if let GeneratedSource::Fitness(r) = source {
            return self.live_allowed()
                && self.section == Some(Section::Goals)
                && !self.current().archived
                && r.bot == self.active_bot_id()
                && r.chat == chat
                && chat == self.current().id
                && self.personal.contains(&r.goal)
                && self.fitness_goal.rows.contains(r);
        }

        self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.active_bot_id() == source.bot()
            && self.current().id == chat
            && !matches!(source,GeneratedSource::Grocery(r) if r.record.chat!=chat)
            && !matches!(source,GeneratedSource::RecipePlan(r) if r.record.chat!=chat)
            && !matches!(source,GeneratedSource::DashboardReport(r) if r.chat!=chat)
            && !matches!(source,GeneratedSource::Itinerary(r) if r.record.chat!=chat)
            && !matches!(source,GeneratedSource::LearningPlan(r) if r.record.chat!=chat)
            && !matches!(source,GeneratedSource::LivingReport(r) if r.record.chat!=chat)
            && !matches!(source,GeneratedSource::Arrangement(r) if r.chat!=chat)
            && !matches!(source,GeneratedSource::InventoryDashboard(r) if r.record.chat!=chat)
            && !matches!(source,GeneratedSource::TravelResearch(r) if r.record.chat!=chat)
            && !self.current().archived
            && self.space_filter == filter
            && filter < 2
            && !self.space_select
            && self.table_edit.is_none()
            && self.structured_edit.is_none()
            && self.document_edit.is_none()
            && self.dashboard_edit.is_none()
    }
    pub fn begin_generated_export(
        &mut self,
        source: GeneratedSource,
        format: &str,
    ) -> Option<String> {
        self.file_export = Panel::default();
        let result = (|| {
            let chat = self.current().id;
            let filter = self.space_filter;
            if !self.generated_export_scope(&source, chat, filter) {
                return Err("Open saved Spaces content outside an editor to review export.".into());
            }
            source.check(
                self.store
                    .as_ref()
                    .ok_or("Saved workspace unavailable.")?
                    .connection(),
            )?;
            let bytes = source.serialize(format)?;
            let token =
                crate::native_session_auth::nonce().map_err(|_| "Export nonce unavailable.")?;
            let pending = GeneratedPending {
                token: token.clone(),
                source,
                format: format.into(),
                sha256: library::digest(&bytes),
                size: bytes.len(),
                bytes,
                chat,
                filter,
                until: Instant::now() + Duration::from_secs(300),
            };
            pending.check(self)?;
            Ok::<_, String>(pending)
        })();
        match result {
            Ok(pending) => {
                let token = pending.token.clone();
                self.file_export.generated_pending = Some(pending);
                self.table_notice = None;
                Some(token)
            }
            Err(e) => {
                self.table_notice = Some(e);
                None
            }
        }
    }
    fn cancel_generated_picker(&mut self, token: &str) -> bool {
        if self
            .file_export
            .generated_pending
            .as_ref()
            .is_some_and(|p| p.token == token)
        {
            self.file_export.generated_pending = None;
            true
        } else {
            false
        }
    }
    pub fn review_generated_destination(&mut self, token: &str, path: &Path) {
        if !self
            .file_export
            .generated_pending
            .as_ref()
            .is_some_and(|p| p.token == token)
        {
            return;
        }
        let mut snapshot = self.file_export.generated_pending.take().unwrap();
        match snapshot.check(self).and_then(|_| preview_destination(path)) {
            Ok(destination) => {
                snapshot.until = Instant::now() + Duration::from_secs(300);
                self.file_export.generated_review = Some(GeneratedReview {
                    snapshot,
                    destination,
                });
                self.table_notice = None;
            }
            Err(e) => self.table_notice = Some(e),
        }
    }
    pub fn confirm_generated_export(&mut self, token: &str) {
        if !self
            .file_export
            .generated_review
            .as_ref()
            .is_some_and(|r| r.snapshot.token == token)
        {
            return;
        }
        // Consume before any I/O, including failures; never automatically replay.
        let r = self.file_export.generated_review.take().unwrap();
        if let Err(e) = r.snapshot.check(self) {
            self.table_notice = Some(e);
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = r
            .snapshot
            .check(self)
            .and_then(|_| create_new(&r.destination, &r.snapshot.bytes));
        self.table_notice = Some(match result {
            Ok(()) => "Exact reviewed bytes exported as a new private local file.".into(),
            Err(e) => e,
        });
    }
    pub fn pick_generated_export(
        &mut self,
        source: GeneratedSource,
        format: &str,
        tx: &mut rune::Tx,
    ) {
        let name = source.filename(format);
        let Some(token) = self.begin_generated_export(source, format) else {
            return;
        };
        tx.save_file(
            rune::file_dialog::FileDialogOptions {
                title: "Choose new local export destination for review".into(),
                file_name: Some(name),
                ..Default::default()
            },
            move |s: &mut State, result, _| match result {
                Ok(Some(path)) => s.review_generated_destination(&token, &path),
                Ok(None) => {
                    s.cancel_generated_picker(&token);
                }
                Err(_) => {
                    if s.cancel_generated_picker(&token) {
                        s.table_notice = Some("Save dialog unavailable.".into());
                    }
                }
            },
        );
    }
}
pub fn generated_review(s: &State, k: &rune_kit::Kit) -> Option<rune::El> {
    use rune_kit::{Button, ButtonVariant};
    let r = s.file_export.generated_review.as_ref()?;
    if !s.generated_export_scope(&r.snapshot.source, r.snapshot.chat, r.snapshot.filter) {
        return None;
    }
    let p = &r.snapshot;
    let token = p.token.clone();
    Some(rune::col().w_full().gap(8.0)
        .child(rune::text(format!("Review exact local export: {} · agent #{} · chat #{} · format {} · filename {} · {} bytes · SHA-256 {} → {}. Confirmation expires in five minutes. New private file only; no overwrite or upload.", p.source.description(), p.source.bot(), p.chat, p.format, p.source.filename(&p.format), p.size, p.sha256, r.destination.path.display()))
            .font(k.ty.small).color(k.c.text_base).wrap_anywhere())
        .child(Button::new("Confirm exact Spaces export").variant(ButtonVariant::Submit)
            .on_press(move |s: &mut State| s.confirm_generated_export(&token)).build(k).key("spaces-export-confirm"))
        .child(Button::new("Discard export review").on_press(|s: &mut State| s.file_export = Panel::default())
            .build(k).key("spaces-export-discard")))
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
    fn generated_fixture() -> (PathBuf, State, Vec<GeneratedSource>) {
        let p = root();
        let mut s = State::from_store(Store::open(&p.join("fixture.sqlite")).unwrap()).unwrap();
        s.checkpoint();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        for deck in [false, true] {
            s.store
                .as_mut()
                .unwrap()
                .save_structured(
                    bot,
                    chat,
                    None,
                    &crate::structured_store::Content::starter(deck),
                )
                .unwrap();
        }
        let data = crate::artifact_table::ArtifactTable::new(
            vec!["Synthetic".into()],
            vec![vec!["=1+1".into()], vec!["ordinary".into()]],
        )
        .unwrap();
        s.store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, None, "Synthetic table", &data, None)
            .unwrap();
        let mut sources = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .into_iter()
            .map(GeneratedSource::Structured)
            .collect::<Vec<_>>();
        sources.extend(
            s.store
                .as_ref()
                .unwrap()
                .tables(bot)
                .unwrap()
                .into_iter()
                .map(GeneratedSource::Table),
        );
        s.open_section(Section::Spaces);
        (p, s, sources)
    }
    fn reviewed(s: &mut State, source: &GeneratedSource, path: &Path) -> String {
        let format = match source {
            GeneratedSource::Structured(_) => "txt",
            GeneratedSource::Table(_) => "csv",
            GeneratedSource::Grocery(_)
            | GeneratedSource::RecipePlan(_)
            | GeneratedSource::Fitness(_)
            | GeneratedSource::DashboardReport(_)
            | GeneratedSource::Itinerary(_)
            | GeneratedSource::LearningPlan(_)
            | GeneratedSource::LivingReport(_)
            | GeneratedSource::Arrangement(_)
            | GeneratedSource::InventoryDashboard(_)
            | GeneratedSource::TravelResearch(_) => "json",
        };
        let token = s.begin_generated_export(source.clone(), format).unwrap();
        s.review_generated_destination(&token, path);
        assert!(s.file_export.generated_review.is_some());
        assert!(!path.exists());
        token
    }
    #[test]
    fn generated_formats_write_only_exact_reviewed_snapshot_once() {
        let (p, mut s, sources) = generated_fixture();
        for source in &sources {
            let formats = match source {
                GeneratedSource::Structured(r) => match &r.content {
                    crate::structured_store::Content::Document(_) => {
                        &["txt", "docx", "basic-pdf"][..]
                    }
                    crate::structured_store::Content::Presentation(_) => {
                        &["odp", "pptx", "basic-pdf"][..]
                    }
                },
                GeneratedSource::Table(_) => &["csv", "xlsx", "docx"][..],
                GeneratedSource::Grocery(_)
                | GeneratedSource::RecipePlan(_)
                | GeneratedSource::DashboardReport(_)
                | GeneratedSource::Itinerary(_)
                | GeneratedSource::LearningPlan(_)
                | GeneratedSource::LivingReport(_)
                | GeneratedSource::Arrangement(_)
                | GeneratedSource::InventoryDashboard(_)
                | GeneratedSource::TravelResearch(_) => &["json"][..],
                GeneratedSource::Fitness(_) => &["json", "csv"][..],
            };
            for format in formats {
                let token = s.begin_generated_export(source.clone(), format).unwrap();
                let pending = s.file_export.generated_pending.as_ref().unwrap();
                let exact = pending.bytes.clone();
                assert_eq!(pending.sha256, library::digest(&exact));
                assert_eq!(pending.size, exact.len());
                assert_eq!(pending.source, *source);
                assert_eq!(pending.format, *format);
                if *format == "csv" {
                    assert_eq!(exact, b"Synthetic\r\n'=1+1\r\nordinary\r\n");
                }
                let path = p.join(format!(
                    "{}-{}",
                    match source {
                        GeneratedSource::Structured(r) => r.id,
                        GeneratedSource::Table(t) => t.id + 100,
                        GeneratedSource::Grocery(r) => r.record.revision + 200,
                        GeneratedSource::RecipePlan(r) => r.record.revision + 300,
                        GeneratedSource::Fitness(r) => r.value.revision + 400,
                        GeneratedSource::DashboardReport(r) => r.projection.widget.revision + 500,
                        GeneratedSource::Itinerary(r) => r.record.revision + 600,
                        GeneratedSource::LearningPlan(r) => r.record.revision + 700,
                        GeneratedSource::LivingReport(r) => r.record.revision + 800,
                        GeneratedSource::Arrangement(r) => r.layout.revision + 900,
                        GeneratedSource::InventoryDashboard(r) => r.record.revision + 1000,
                        GeneratedSource::TravelResearch(r) => r.record.revision + 1100,
                    },
                    format
                ));
                s.review_generated_destination(&token, &path);
                assert!(!path.exists());
                s.confirm_generated_export("wrong token");
                assert!(!path.exists());
                s.confirm_generated_export(&token);
                assert_eq!(std::fs::read(&path).unwrap(), exact);
                assert_eq!(
                    std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                    0o600
                );
                assert!(s.file_export.generated_review.is_none());
                s.confirm_generated_export(&token);
                assert_eq!(std::fs::read(&path).unwrap(), exact);
            }
            assert!(
                s.begin_generated_export(source.clone(), "unsupported")
                    .is_none()
            );
        }
        assert!(bounded_generated(b"").is_err());
        assert!(bounded_generated(&vec![0; MAX_GENERATED + 1]).is_err());
        assert!(bounded_generated(&vec![0; MAX_GENERATED]).is_ok());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn generated_picker_cancellation_supersession_expiry_and_scope() {
        let (p, mut s, sources) = generated_fixture();
        let source = sources
            .iter()
            .find(|v| matches!(v, GeneratedSource::Table(_)))
            .unwrap();
        let path = p.join("cancelled.csv");
        let first = s.begin_generated_export(source.clone(), "csv").unwrap();
        let second = s.begin_generated_export(source.clone(), "csv").unwrap();
        assert_ne!(first, second);
        assert!(!s.cancel_generated_picker(&first));
        s.review_generated_destination(&first, &path);
        assert!(s.file_export.generated_review.is_none());
        assert!(s.cancel_generated_picker(&second));
        s.review_generated_destination(&second, &path);
        assert!(s.file_export.generated_review.is_none());
        let token = s.begin_generated_export(source.clone(), "csv").unwrap();
        s.file_export.generated_pending.as_mut().unwrap().until = Instant::now();
        s.review_generated_destination(&token, &path);
        assert!(s.file_export.generated_review.is_none());
        let old_review = reviewed(&mut s, source, &path);
        let new_review = reviewed(&mut s, source, &path);
        s.confirm_generated_export(&old_review);
        assert!(!path.exists());
        assert_eq!(
            s.file_export
                .generated_review
                .as_ref()
                .unwrap()
                .snapshot
                .token,
            new_review
        );
        s.file_export = Panel::default(); // Explicit discard writes nothing.
        s.confirm_generated_export(&new_review);
        assert!(!path.exists());
        for scope in 0..7 {
            s.open_section(Section::Spaces);
            let token = reviewed(&mut s, source, &path);
            match scope {
                0 => {
                    s.file_export
                        .generated_review
                        .as_mut()
                        .unwrap()
                        .snapshot
                        .until = Instant::now()
                }
                1 => s.conversations[s.active].archived = true,
                2 => s.space_filter = 2,
                3 => s.section = Some(Section::Library),
                4 => {
                    s.file_export
                        .generated_review
                        .as_mut()
                        .unwrap()
                        .snapshot
                        .chat += 1
                }
                5 => {
                    s.file_export
                        .generated_review
                        .as_mut()
                        .unwrap()
                        .snapshot
                        .source = {
                        let GeneratedSource::Table(t) = source else {
                            unreachable!()
                        };
                        let mut t = t.clone();
                        t.bot += 1;
                        GeneratedSource::Table(t)
                    }
                }
                _ => s.space_select = true,
            }
            s.confirm_generated_export(&token);
            assert!(!path.exists());
            assert!(s.file_export.generated_review.is_none());
            s.conversations[s.active].archived = false;
            s.space_select = false;
        }
        s.open_section(Section::Spaces);
        let token = s.begin_generated_export(source.clone(), "csv").unwrap();
        s.show_chat();
        s.open_section(Section::Spaces);
        s.review_generated_destination(&token, &path);
        assert!(s.file_export.generated_review.is_none());
        let token = reviewed(&mut s, source, &path);
        let GeneratedSource::Table(t) = source else {
            unreachable!()
        };
        s.begin_table(Some(t));
        s.table_edit = None; // Closing an editor must not revive its old review.
        s.confirm_generated_export(&token);
        assert!(!path.exists());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn generated_source_snapshot_inventory_and_revision_fail_closed() {
        let (p, mut s, sources) = generated_fixture();
        let source = sources
            .iter()
            .find(|v| matches!(v, GeneratedSource::Table(_)))
            .unwrap();
        let path = p.join("stale.csv");
        let GeneratedSource::Table(t) = source else {
            unreachable!()
        };
        // Exact content is checked even if an illicit writer leaves revision unchanged.
        let token = reviewed(&mut s, source, &path);
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE local_table_artifacts SET title='Changed' WHERE id=?",
                    [t.id],
                )?;
                Ok(())
            })
            .unwrap();
        s.confirm_generated_export(&token);
        assert!(!path.exists());
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE local_table_artifacts SET title=?, revision=revision+1 WHERE id=?",
                    params![t.title, t.id],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(s.begin_generated_export(source.clone(), "csv").is_none());
        let current =
            GeneratedSource::Table(s.store.as_ref().unwrap().tables(t.bot).unwrap().remove(0));
        let token = reviewed(&mut s, &current, &path);
        s.file_export
            .generated_review
            .as_mut()
            .unwrap()
            .snapshot
            .bytes
            .push(0);
        s.confirm_generated_export(&token);
        assert!(!path.exists());
        let token = reviewed(&mut s, &current, &path);
        s.store.as_mut().unwrap().intelligence_write(|tx| {
            tx.execute("INSERT INTO local_table_artifacts(bot_id,revision,title,data) VALUES(?,1,'Malformed','{}')", [t.bot])?; Ok(())
        }).unwrap();
        s.confirm_generated_export(&token);
        assert!(!path.exists());
        assert!(s.begin_generated_export(current, "csv").is_none());
        // Unsupported source/format combinations never obtain a picker token.
        for v in sources
            .iter()
            .filter(|v| matches!(v, GeneratedSource::Structured(_)))
        {
            let bad = match v {
                GeneratedSource::Structured(r)
                    if matches!(&r.content, crate::structured_store::Content::Document(_)) =>
                {
                    "pptx"
                }
                _ => "txt",
            };
            assert!(s.begin_generated_export(v.clone(), bad).is_none());
        }
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn generated_picker_rechecks_structured_revision_and_snapshot_bounds() {
        let (p, mut s, sources) = generated_fixture();
        let source = sources
            .iter()
            .find(|v| {
                matches!(v, GeneratedSource::Structured(r)
            if matches!(&r.content, crate::structured_store::Content::Document(_)))
            })
            .unwrap();
        let GeneratedSource::Structured(r) = source else {
            unreachable!()
        };
        let path = p.join("changed.txt");
        let token = s.begin_generated_export(source.clone(), "txt").unwrap();
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE local_structured_artifacts SET revision=revision+1 WHERE id=?",
                    [r.id],
                )?;
                Ok(())
            })
            .unwrap();
        s.review_generated_destination(&token, &path);
        assert!(s.file_export.generated_review.is_none());
        let current = GeneratedSource::Structured(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(r.bot)
                .unwrap()
                .into_iter()
                .find(|v| v.id == r.id)
                .unwrap(),
        );
        for bytes in [vec![], vec![0; MAX_GENERATED + 1]] {
            let token = reviewed(&mut s, &current, &path);
            let snapshot = &mut s.file_export.generated_review.as_mut().unwrap().snapshot;
            snapshot.size = bytes.len();
            snapshot.sha256 = library::digest(&bytes);
            snapshot.bytes = bytes;
            s.confirm_generated_export(&token);
            assert!(!path.exists());
        }
        let token = reviewed(&mut s, &current, &path);
        let GeneratedSource::Structured(current) = &current else {
            unreachable!()
        };
        s.begin_structured(false, Some(current));
        s.structured_edit = None;
        s.confirm_generated_export(&token);
        assert!(!path.exists());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn generated_and_library_reviews_do_not_authorize_each_other() {
        let (p, mut s, sources) = generated_fixture();
        let source = sources
            .iter()
            .find(|v| matches!(v, GeneratedSource::Table(_)))
            .unwrap();
        let spaces_path = p.join("spaces.csv");
        let spaces_token = reviewed(&mut s, source, &spaces_path);
        let input = p.join("input.txt");
        std::fs::write(&input, b"Synthetic Library bytes").unwrap();
        s.open_library();
        let bot = s.active_bot_id();
        s.import_library(bot, &input, false);
        let library = source_for_entry(&s.library_entries[0], Format::Text).unwrap();
        s.library_selected = Some(library.id);
        let library_token = s.begin_reviewed_file_export(&library).unwrap();
        let library_path = p.join("library.txt");
        s.review_export_destination(&library_token, &library_path);
        s.confirm_generated_export(&spaces_token);
        assert!(!spaces_path.exists() && !library_path.exists());
        assert!(s.file_export.review.is_some());
        s.confirm_reviewed_file_export();
        assert_eq!(
            std::fs::read(&library_path).unwrap(),
            b"Synthetic Library bytes"
        );
        s.open_section(Section::Spaces);
        let spaces_token = reviewed(&mut s, source, &spaces_path);
        s.review_export_destination(&library_token, &p.join("late.txt"));
        s.confirm_reviewed_file_export();
        assert!(!spaces_path.exists() && !p.join("late.txt").exists());
        s.confirm_generated_export(&spaces_token);
        assert!(spaces_path.exists());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn generated_pdf_snapshot_is_retained_without_rerender_at_confirmation() {
        let (p, mut s, sources) = generated_fixture();
        for (i, source) in sources.iter().enumerate() {
            let format = match source {
                GeneratedSource::Structured(r)
                    if matches!(&r.content, crate::structured_store::Content::Document(_)) =>
                {
                    "txt"
                }
                GeneratedSource::Structured(_) => "odp",
                GeneratedSource::Table(_) => "csv",
                GeneratedSource::Grocery(_)
                | GeneratedSource::RecipePlan(_)
                | GeneratedSource::Fitness(_)
                | GeneratedSource::DashboardReport(_)
                | GeneratedSource::Itinerary(_)
                | GeneratedSource::LearningPlan(_)
                | GeneratedSource::LivingReport(_)
                | GeneratedSource::Arrangement(_)
                | GeneratedSource::InventoryDashboard(_)
                | GeneratedSource::TravelResearch(_) => "json",
            };
            let token = s.begin_generated_export(source.clone(), format).unwrap();
            // Synthetic renderer result: no subprocess or installed PDF dependencies.
            // A rerender at confirmation could never reproduce these exact bytes.
            let exact = format!("%PDF-1.7\nsynthetic serialization {i}\n%%EOF\n").into_bytes();
            let pending = s.file_export.generated_pending.as_mut().unwrap();
            pending.format = "pdf".into();
            pending.size = exact.len();
            pending.sha256 = library::digest(&exact);
            pending.bytes = exact.clone();
            let path = p.join(format!("snapshot-{i}.pdf"));
            s.review_generated_destination(&token, &path);
            assert!(!path.exists());
            s.confirm_generated_export(&token);
            assert_eq!(std::fs::read(&path).unwrap(), exact);
        }
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn generated_confirmation_denies_replaced_directory_collision_and_symlink() {
        let (p, mut s, sources) = generated_fixture();
        let source = sources
            .iter()
            .find(|v| matches!(v, GeneratedSource::Table(_)))
            .unwrap();
        let folder = p.join("folder");
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .unwrap();
        let path = folder.join("new.csv");
        let token = reviewed(&mut s, source, &path);
        let old = p.join("old");
        std::fs::rename(&folder, &old).unwrap();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .unwrap();
        s.confirm_generated_export(&token);
        assert!(!path.exists() && !old.join("new.csv").exists());
        let token = reviewed(&mut s, source, &path);
        std::fs::write(&path, b"collision").unwrap();
        s.confirm_generated_export(&token);
        assert_eq!(std::fs::read(&path).unwrap(), b"collision");
        let link = folder.join("link.csv");
        let token = reviewed(&mut s, source, &link);
        symlink(&path, &link).unwrap();
        s.confirm_generated_export(&token);
        assert_eq!(std::fs::read(&path).unwrap(), b"collision");
        assert!(s.file_export.generated_review.is_none());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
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
