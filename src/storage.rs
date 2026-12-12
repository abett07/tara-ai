use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::{
    app::Conversation,
    services::{Message, Role, provider::ProviderConfig},
    theme::Appearance,
    workspace::{Item, Section},
};

pub struct Store(Connection, Option<i64>, bool);

#[derive(Debug, PartialEq, Eq)]
pub enum SaveError {
    Busy,
    Conflict,
    Other,
}
impl From<rusqlite::Error> for SaveError {
    fn from(error: rusqlite::Error) -> Self {
        if matches!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
        ) {
            Self::Busy
        } else {
            Self::Other
        }
    }
}

pub struct Saved {
    pub chats: Vec<Conversation>,
    pub active: i64,
    pub appearance: Appearance,
    pub presentation: crate::theme::Presentation,
    pub provider: ProviderConfig,
    pub items: Vec<Item>,
    pub profile: crate::profile::Profile,
    pub bots: Vec<crate::profile::Bot>,
    pub feed_prompt: String,
    pub feed_liked: Vec<usize>,
    pub feed_generation: u32,
}

pub fn local_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("STILLROOM_DB_PATH") {
        return Ok(path.into());
    }
    directories::ProjectDirs::from("org", "Stillroom", "Stillroom")
        .map(|dirs| dirs.data_local_dir().join("stillroom.sqlite3"))
        .ok_or("Could not locate the local application data directory.".into())
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(path)
                .map_err(|e| e.to_string())?;
        }
        let connection = Connection::open(path).map_err(|e| e.to_string())?;
        let mut store = Self(connection, None, true);
        store.migrate().map_err(|e| e.to_string())?;
        Ok(store)
    }

    fn migrate(&mut self) -> rusqlite::Result<()> {
        self.0.busy_timeout(Duration::from_millis(250))?;
        self.0.pragma_update(None, "foreign_keys", "ON")?;
        let version: u32 = self
            .0
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let components:bool=self.0.query_row("SELECT count(*)=16 FROM sqlite_master WHERE (type='table' AND name IN ('agent_run_approvals','local_library','presentation_preferences','archived_conversations','core_reliability_migrations','agent_souls','soul_versions','memories','memory_versions','memory_fingerprints','memory_sources','memory_suppressed_sources','context_preparations','intelligence_migrations','context_read_grants')) OR (type='trigger' AND name='agent_run_approvals_immutable')",[],|r|r.get(0))?;
        if version == 10 && components {
            return Ok(());
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: u32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match version {
            0 => {
                tx.execute_batch(
                    "CREATE TABLE IF NOT EXISTS chats (
                        id INTEGER PRIMARY KEY, title TEXT NOT NULL, draft TEXT NOT NULL,
                        named INTEGER NOT NULL DEFAULT 0
                     );
                     CREATE TABLE IF NOT EXISTS messages (
                        chat_id INTEGER NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
                        position INTEGER NOT NULL, role TEXT NOT NULL CHECK(role IN ('user','assistant')),
                        body TEXT NOT NULL, PRIMARY KEY(chat_id, position)
                     );
                     CREATE TABLE IF NOT EXISTS settings (
                        id INTEGER PRIMARY KEY CHECK(id = 1), active INTEGER NOT NULL,
                        appearance TEXT NOT NULL, live INTEGER NOT NULL, base_url TEXT NOT NULL, model TEXT NOT NULL,
                        revision INTEGER NOT NULL
                     );
                     PRAGMA user_version = 2;",
                )?;
                Ok(())
            }
            1 => {
                tx.execute_batch(
                    "ALTER TABLE settings ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;
                    PRAGMA user_version = 2;",
                )?;
                Ok(())
            }
            2..=10 => Ok(()),
            _ => Err(rusqlite::Error::InvalidQuery),
        }?;
        if version < 3 {
            tx.execute_batch("CREATE TABLE IF NOT EXISTS workspace_items (id INTEGER PRIMARY KEY, section TEXT NOT NULL, body TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0); PRAGMA user_version=3;")?;
        }
        if version < 4 {
            tx.execute_batch("ALTER TABLE messages ADD COLUMN reacted INTEGER NOT NULL DEFAULT 0; PRAGMA user_version=4;")?;
        }
        if version < 5 {
            tx.execute_batch("CREATE TABLE IF NOT EXISTS profile (id INTEGER PRIMARY KEY CHECK(id=1), name TEXT NOT NULL, avatar BLOB NOT NULL); PRAGMA user_version=5;")?;
        }
        if version < 6 {
            tx.execute_batch("ALTER TABLE messages ADD COLUMN reply_to INTEGER; ALTER TABLE chats ADD COLUMN reply_to INTEGER; PRAGMA user_version=6;")?;
        }
        if version < 7 {
            tx.execute_batch("ALTER TABLE chats ADD COLUMN bot_id INTEGER NOT NULL DEFAULT 0; CREATE TABLE bots (id INTEGER PRIMARY KEY, name TEXT NOT NULL, avatar BLOB NOT NULL, instructions TEXT NOT NULL, notifications INTEGER NOT NULL DEFAULT 0, routine TEXT NOT NULL DEFAULT ''); INSERT INTO bots(id,name,avatar,instructions) SELECT 0,name,avatar,'' FROM profile WHERE id=1; PRAGMA user_version=7;")?;
        }
        if version < 8 {
            tx.execute_batch("CREATE TABLE feed_preferences(id INTEGER PRIMARY KEY CHECK(id=1), prompt TEXT NOT NULL, liked TEXT NOT NULL, generation INTEGER NOT NULL); PRAGMA user_version=8;")?;
        }
        if version < 9 {
            crate::runs::migrate(&tx)?;
        }
        if version < 10 {
            tx.execute_batch(
                "ALTER TABLE settings ADD COLUMN chatgpt_client TEXT; PRAGMA user_version=10;",
            )?;
        }
        crate::runs::migrate_receipts(&tx)?;
        crate::library::migrate(&tx)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS presentation_preferences(id INTEGER PRIMARY KEY CHECK(id=1),palette TEXT NOT NULL,avatar_scale TEXT NOT NULL,avatar_backdrop TEXT NOT NULL); CREATE TABLE IF NOT EXISTS archived_conversations(chat_id INTEGER PRIMARY KEY);")?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS core_reliability_migrations(version INTEGER PRIMARY KEY);",
        )?;
        let migrated: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM core_reliability_migrations WHERE version=1)",
            [],
            |r| r.get(0),
        )?;
        if !migrated {
            crate::runs::cancel_orphans(&tx)?;
            tx.execute("INSERT INTO core_reliability_migrations VALUES(1)", [])?;
        }
        crate::intelligence::migrate(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn persistent(&self) -> bool {
        self.2
    }
    pub(crate) fn connection(&self) -> &Connection {
        &self.0
    }
    pub(crate) fn memory() -> Result<Self, String> {
        let mut s = Self(
            Connection::open_in_memory().map_err(|e| e.to_string())?,
            None,
            false,
        );
        s.migrate().map_err(|e| e.to_string())?;
        Ok(s)
    }
    pub(crate) fn intelligence_write<T>(
        &mut self,
        write: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: Option<i64> = tx
            .query_row("SELECT revision FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()?;
        if revision != self.1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let next = revision
            .ok_or(rusqlite::Error::InvalidQuery)?
            .checked_add(1)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        let result = write(&tx)?;
        tx.execute("UPDATE settings SET revision=? WHERE id=1", [next])?;
        tx.commit()?;
        self.1 = Some(next);
        Ok(result)
    }
    pub fn library(&self, bot: i64) -> rusqlite::Result<Vec<crate::library::Entry>> {
        crate::library::list(&self.0, bot)
    }
    pub fn import_library(
        &mut self,
        bot: i64,
        item: crate::library::Import,
    ) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::library::insert(&tx, bot, item)?;
        tx.commit()
    }
    pub fn remove_library(&mut self, bot: i64, id: i64) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::library::remove(&tx, bot, id)?;
        tx.commit()
    }
    pub fn runs_checked(&self) -> rusqlite::Result<crate::runs::RunList> {
        crate::runs::list_checked(&self.0)
    }
    #[cfg(test)]
    pub fn runs(&self) -> rusqlite::Result<Vec<crate::runs::Run>> {
        crate::runs::list(&self.0)
    }
    pub fn propose_run(
        &mut self,
        bot: i64,
        chat: i64,
        operation: crate::runs::Operation,
        payload: &str,
        command: &str,
    ) -> rusqlite::Result<crate::runs::Run> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: Option<i64> = tx
            .query_row("SELECT revision FROM settings WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if revision != self.1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let revision = revision.ok_or(rusqlite::Error::InvalidQuery)?;
        let draft: String = tx.query_row(
            "SELECT draft FROM chats WHERE id=? AND bot_id=?",
            params![chat, bot],
            |row| row.get(0),
        )?;
        if draft.trim() != command {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let run = crate::runs::insert_proposal(&tx, bot, chat, operation, payload, Some(revision))?;
        tx.execute(
            "UPDATE chats SET draft='' WHERE id=? AND bot_id=?",
            params![chat, bot],
        )?;
        let next_revision = revision
            .checked_add(1)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        tx.execute("UPDATE settings SET revision=? WHERE id=1", [next_revision])?;
        tx.commit()?;
        self.1 = Some(next_revision);
        Ok(run)
    }
    pub fn decide_run(
        &mut self,
        bot: i64,
        run: &crate::runs::Run,
        decision: crate::runs::Decision,
    ) -> rusqlite::Result<()> {
        crate::runs::decide(&mut self.0, bot, run, decision)
    }
    pub fn execute_run(&mut self) -> rusqlite::Result<crate::runs::Execution> {
        crate::runs::execute_one(&mut self.0, crate::runs::unix_now())
    }
    pub fn finish_run(
        &mut self,
        id: i64,
        claim: &str,
        outcome: &Result<String, String>,
        uncertain: bool,
    ) -> rusqlite::Result<bool> {
        crate::runs::finish_reason(
            &mut self.0,
            id,
            claim,
            outcome,
            crate::runs::unix_now(),
            uncertain,
        )
    }

    pub fn load(&mut self) -> rusqlite::Result<Option<Saved>> {
        let settings = self
            .0
            .query_row(
                "SELECT active, appearance, live, base_url, model, revision, chatgpt_client FROM settings WHERE id=1",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        ProviderConfig {
                            live: row.get(2)?,
                            base_url: row.get(3)?,
                            model: row.get(4)?,
                            chatgpt_client: row.get(6)?,
                        },
                        row.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((active, appearance, provider, revision)) = settings else {
            return Ok(None);
        };
        self.1 = Some(revision);
        let mut query = self
            .0
            .prepare("SELECT id, title, draft, named, reply_to, bot_id, EXISTS(SELECT 1 FROM archived_conversations a WHERE a.chat_id=chats.id) FROM chats ORDER BY id")?;
        let mut messages = self.0.prepare(
            "SELECT role, body, reacted, reply_to FROM messages WHERE chat_id=? ORDER BY position",
        )?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, bool>(6)?,
            ))
        })?;
        let mut chats = Vec::new();
        for row in rows {
            let (id, title, draft, named, reply_to, bot_id, archived) = row?;
            let history = messages
                .query_map([id], |row| {
                    let role = if row.get::<_, String>(0)? == "user" {
                        Role::User
                    } else {
                        Role::Assistant
                    };
                    let mut entry = Message::new(role, row.get::<_, String>(1)?);
                    entry.reacted = row.get(2)?;
                    entry.reply_to = row
                        .get::<_, Option<i64>>(3)?
                        .and_then(|v| usize::try_from(v).ok());
                    Ok(entry)
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut chat = Conversation::new(id, title, history);
            chat.named = named;
            chat.bot_id = bot_id;
            chat.archived = archived;
            chat.reply_to = reply_to
                .and_then(|v| usize::try_from(v).ok())
                .filter(|i| *i < chat.messages.len());
            chat.draft.replace_text(draft);
            chats.push(chat);
        }
        let mut workspace = self
            .0
            .prepare("SELECT id,section,body,done FROM workspace_items ORDER BY id")?;
        let items = workspace
            .query_map([], |row| {
                let section = Section::from_key(&row.get::<_, String>(1)?)
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                Ok(Item {
                    id: row.get(0)?,
                    section,
                    body: row.get(2)?,
                    done: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let profile = self
            .0
            .query_row("SELECT name,avatar FROM profile WHERE id=1", [], |row| {
                Ok(crate::profile::Profile::from_parts(
                    row.get(0)?,
                    row.get(1)?,
                ))
            })
            .optional()?
            .unwrap_or_default();
        let mut bot_query = self.0.prepare(
            "SELECT id,name,avatar,instructions,notifications,routine FROM bots ORDER BY id",
        )?;
        let bots = bot_query
            .query_map([], |row| {
                Ok(crate::profile::Bot {
                    id: row.get(0)?,
                    profile: crate::profile::Profile::from_parts(row.get(1)?, row.get(2)?),
                    instructions: row.get(3)?,
                    notifications: row.get(4)?,
                    routine: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (feed_prompt,feed_liked,feed_generation)=self.0.query_row("SELECT prompt,liked,generation FROM feed_preferences WHERE id=1",[],|r| {
            let raw:String=r.get(1)?;
            Ok((r.get(0)?,serde_json::from_str::<Vec<usize>>(&raw).unwrap_or_default(),r.get(2)?))
        }).optional()?.unwrap_or_else(||("Make me a feed about my interests. Keep the tone clear and direct, ensure it is quick to skim, and avoid clickbait.".into(),Vec::new(),0));
        let presentation=self.0.query_row("SELECT palette,avatar_scale,avatar_backdrop FROM presentation_preferences WHERE id=1",[],|r|Ok(crate::theme::Presentation{
            palette:crate::theme::ChatPalette::from_label(&r.get::<_,String>(0)?),
            avatar_scale:crate::theme::AvatarScale::from_label(&r.get::<_,String>(1)?),
            avatar_backdrop:crate::theme::AvatarBackdrop::from_label(&r.get::<_,String>(2)?),
        })).optional()?.unwrap_or_default();
        Ok(Some(Saved {
            presentation,
            feed_prompt,
            feed_liked,
            feed_generation,
            bots,
            profile,
            items,
            chats,
            active,
            appearance: Appearance::from_label(&appearance),
            provider,
        }))
    }

    // All values are saved atomically in one transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &mut self,
        chats: &[Conversation],
        active: i64,
        appearance: Appearance,
        presentation: crate::theme::Presentation,
        provider: &ProviderConfig,
        items: &[Item],
        bots: &[crate::profile::Bot],
        feed_prompt: &str,
        feed_liked: &[usize],
        feed_generation: u32,
    ) -> Result<(), SaveError> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: Option<i64> = tx
            .query_row("SELECT revision FROM settings WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if revision != self.1 {
            return Err(SaveError::Conflict);
        }
        let next_revision = revision.map_or(0, |revision| revision + 1);
        tx.execute("DELETE FROM archived_conversations", [])?;
        tx.execute("DELETE FROM chats", [])?;
        {
            let mut chat = tx.prepare(
                "INSERT INTO chats(id,title,draft,named,reply_to,bot_id) VALUES (?,?,?,?,?,?)",
            )?;
            let mut message = tx.prepare(
                "INSERT INTO messages(chat_id,position,role,body,reacted,reply_to) VALUES (?,?,?,?,?,?)",
            )?;
            for item in chats {
                if item.archived {
                    tx.execute(
                        "INSERT INTO archived_conversations(chat_id) VALUES(?)",
                        [item.id],
                    )?;
                }
                chat.execute(params![
                    item.id,
                    item.title,
                    item.draft.text,
                    item.named,
                    item.reply_to.map(|v| v as i64),
                    item.bot_id
                ])?;
                for (position, entry) in item.messages.iter().enumerate() {
                    let role = match entry.role {
                        Role::User => "user",
                        Role::Assistant => "assistant",
                    };
                    message.execute(params![
                        item.id,
                        position,
                        role,
                        entry.body,
                        entry.reacted,
                        entry.reply_to.map(|v| v as i64)
                    ])?;
                }
            }
        }
        tx.execute("DELETE FROM workspace_items", [])?;
        {
            let mut insert =
                tx.prepare("INSERT INTO workspace_items(id,section,body,done) VALUES (?,?,?,?)")?;
            for item in items {
                insert.execute(params![item.id, item.section.key(), item.body, item.done])?;
            }
        }
        tx.execute(
            "INSERT INTO settings(id,active,appearance,live,base_url,model,revision,chatgpt_client) VALUES (1,?,?,?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET active=excluded.active, appearance=excluded.appearance,
               live=excluded.live, base_url=excluded.base_url, model=excluded.model, revision=excluded.revision, chatgpt_client=excluded.chatgpt_client",
            params![
                active,
                appearance.label(),
                provider.live,
                provider.base_url,
                provider.model,
                next_revision,
                provider.chatgpt_client,
            ],
        )?;
        tx.execute("INSERT INTO feed_preferences(id,prompt,liked,generation) VALUES(1,?,?,?) ON CONFLICT(id) DO UPDATE SET prompt=excluded.prompt,liked=excluded.liked,generation=excluded.generation",params![feed_prompt,serde_json::to_string(feed_liked).unwrap_or_else(|_|"[]".into()),feed_generation])?;
        tx.execute("INSERT INTO presentation_preferences VALUES(1,?,?,?) ON CONFLICT(id) DO UPDATE SET palette=excluded.palette,avatar_scale=excluded.avatar_scale,avatar_backdrop=excluded.avatar_backdrop",params![presentation.palette.label(),presentation.avatar_scale.label(),presentation.avatar_backdrop.label()])?;
        tx.execute("DELETE FROM bots", [])?;
        for bot in bots {
            tx.execute("INSERT INTO bots(id,name,avatar,instructions,notifications,routine) VALUES(?,?,?,?,?,?)",params![bot.id,bot.profile.name,bot.profile.bytes,bot.instructions,bot.notifications,bot.routine])?;
            if bot.id == 0 {
                tx.execute("INSERT INTO profile(id,name,avatar) VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name, avatar=excluded.avatar",params![bot.profile.name,bot.profile.bytes])?;
            }
        }
        crate::runs::cancel_orphans(&tx)?;
        crate::intelligence::sync_souls(&tx, bots)?;
        tx.commit()?;
        self.1 = Some(next_revision);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::State;

    #[test]
    fn chats_drafts_and_nonsecret_settings_survive_restart() {
        let directory = std::env::temp_dir().join(format!(
            "stillroom-sqlite-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let path = directory.join("workspace.sqlite3");
        let deleted;
        let chat;
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            deleted = state.current().id;
            state.request_delete();
            state.confirm_delete();
            state.new_conversation();
            chat = state.current().id;
            state.start_rename();
            state.rename.replace_text("A working draft");
            state.commit_rename();
            assert!(state.send("Plan a garden article"));
            state.toggle_message_reaction(1);
            state
                .draft_for(chat)
                .replace_text("Keep this draft between launches");
            state.cycle_theme();
            state.provider.model = "sample-model".into();
            state.profile.name = "My companion".into();
            state
                .profile
                .set_avatar(vec![127; crate::profile::AVATAR_BYTES]);
            state.save_workspace_item(Section::Tasks, "Water the plants".into());
            state.toggle_workspace_item(1);
            state.mark_dirty();
            state.checkpoint();
            assert!(state.storage_error.is_none());
        }
        let reopened = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(reopened.current().id, chat);
        assert_eq!(reopened.current().title, "A working draft");
        assert_eq!(
            reopened.current().draft.text,
            "Keep this draft between launches"
        );
        assert_eq!(reopened.current().messages.len(), 2);
        assert!(reopened.current().messages[1].reacted);
        assert_eq!(reopened.current().messages[0].role, Role::User);
        assert_eq!(reopened.appearance, Appearance::Dark);
        assert_eq!(reopened.provider.model, "sample-model");
        assert_eq!(reopened.profile.name, "My companion");
        assert_eq!(reopened.profile.bytes.len(), crate::profile::AVATAR_BYTES);
        assert_eq!(reopened.workspace_items.len(), 1);
        assert_eq!(reopened.workspace_items[0].body, "Water the plants");
        assert!(reopened.workspace_items[0].done);
        assert!(!reopened.provider.live);
        assert!(!reopened.conversations.iter().any(|item| item.id == deleted));
        drop(reopened);
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn provider_settings_save_model_and_reject_invalid_configuration() {
        let path = std::env::temp_dir().join(format!(
            "tara-provider-settings-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.open_settings();
            s.settings.model.replace_text("  fixture-model  ");
            s.settings
                .base_url
                .replace_text("https://example.invalid/v1");
            s.settings.live = false;
            s.save_settings();
            assert_eq!(s.provider.model, "fixture-model");
            assert_eq!(s.provider.base_url, "https://example.invalid/v1");
            s.open_settings();
            s.settings.live = true;
            s.settings.model.replace_text("");
            s.save_settings();
            assert!(s.settings_error.is_some());
            assert_eq!(s.provider.model, "fixture-model");
            assert!(!s.provider.live);
            s.checkpoint();
        }
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.provider.model, "fixture-model");
        assert!(!s.provider.live);
        s.open_settings();
        s.settings.model.replace_text("");
        s.save_settings();
        assert!(s.provider.model.is_empty());
        s.checkpoint();
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(s.provider.model.is_empty());
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn message_reply_and_pending_reply_survive_restart() {
        let path =
            std::env::temp_dir().join(format!("stillroom-reply-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            assert!(state.send("First fixture"));
            assert!(state.send("Second fixture"));
            state.reply_to_message(3);
            state.draft_for(state.current().id).replace_text("Thanks!");
            assert!(state.send_draft());
            state.reply_to_message(1);
            state.checkpoint();
        }
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.current().messages[4].reply_to, Some(3));
        assert_eq!(state.current().reply_to, Some(1));
        drop(state);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn multiple_bots_profiles_and_chat_ownership_survive_restart() {
        let path =
            std::env::temp_dir().join(format!("stillroom-bots-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.profile.name = "Primary".into();
            s.bot_name.replace_text("Research bot");
            s.bot_instructions.replace_text("Collect notes");
            s.create_bot();
            s.profile.name = "My research bot".into();
            s.bot_notifications();
            s.bot_routine.replace_text("Read news");
            s.save_bot_routine();
            assert!(s.send("Find a topic"));
            s.checkpoint();
        }
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.bots.len(), 2);
        assert_eq!(s.active_bot_id(), 1);
        assert_eq!(s.profile.name, "My research bot");
        assert!(s.bots[1].notifications);
        assert_eq!(s.bots[1].routine, "Read news");
        assert_eq!(s.bots[1].instructions, "Collect notes");
        assert_eq!(s.current().messages[0].body, "Find a topic");
        s.choose_bot(0);
        assert_eq!(s.profile.name, "Primary");
        assert_eq!(s.current().bot_id, 0);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn feed_preferences_persist() {
        let path =
            std::env::temp_dir().join(format!("stillroom-feed-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.feed_draft.replace_text("A useful reading feed");
            s.save_feed_prompt();
            s.toggle_feed_like(2);
            s.feed_generation = 3;
            s.mark_dirty();
            s.checkpoint();
        }
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.feed_prompt.text, "A useful reading feed");
        assert_eq!(s.feed_liked, vec![2]);
        assert_eq!(s.feed_generation, 3);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn imported_agent_preserves_provenance_and_independent_edits() {
        let path =
            std::env::temp_dir().join(format!("stillroom-catalog-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let original = crate::catalog::catalog().templates[0].imported_instructions();
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.open_bots();
            s.open_marketplace();
            s.review_template(0);
            s.import_template(0);
            assert_eq!(s.bots[1].instructions, original.trim());
            assert!(!s.bots[1].notifications);
            assert!(s.bots[1].routine.is_empty());
            s.edit_bot();
            s.bot_instructions.replace_text("My customized specialist");
            s.save_bot_edit();
            s.checkpoint();
        }
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.bots.len(), 2);
        assert_eq!(s.bots[1].instructions, "My customized specialist");
        assert_eq!(
            crate::catalog::catalog().templates[0].imported_instructions(),
            original
        );
        s.open_marketplace();
        s.review_template(0);
        s.import_template(0);
        assert_eq!(s.bots.len(), 3);
        assert_eq!(s.bots[2].instructions, original.trim());
        assert_eq!(s.bots[1].instructions, "My customized specialist");
        assert_ne!(s.bots[1].id, s.bots[2].id);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn fresh_workspace_is_empty_and_demo_remains_synthetic() {
        let path = std::env::temp_dir().join(format!("tara-fresh-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.conversations.len(), 1);
        assert!(state.current().messages.is_empty());
        assert!(!state.is_demo());
        assert!(State::default().is_demo());
        assert!(State::default().conversations.len() > 1);
        state.send("actual user content");
        state.checkpoint();
        drop(state);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.conversations.len(), 1);
        assert_eq!(state.current().messages[0].body, "actual user content");
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn command_submission_and_draft_clear_are_atomic_across_restart() {
        use crate::runs::{Decision, Status};
        let path =
            std::env::temp_dir().join(format!("tara-command-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id;
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            let chat = state.current().id;
            state
                .draft_for(chat)
                .replace_text("/checklist first; second");
            assert!(state.send_draft());
            assert!(state.current().draft.text.is_empty());
            assert!(!state.send_draft());
            assert_eq!(state.runs.len(), 1);
            id = state.runs[0].id;
            assert_eq!(state.runs[0].status, Status::AwaitingApproval);
        }
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            assert!(state.current().draft.text.is_empty());
            assert!(!state.send_draft());
            let proposal = state.runs[0].clone();
            assert_eq!(proposal.id, id);
            state.decide_run(&proposal, Decision::Approve);
            assert_eq!(state.runs[0].status, Status::Approved);
        }
        let mut store = Store::open(&path).unwrap();
        assert!(matches!(
            store.execute_run().unwrap(),
            crate::runs::Execution::Changed
        ));
        assert!(matches!(
            store.execute_run().unwrap(),
            crate::runs::Execution::Idle
        ));
        let runs = store.runs().unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, Status::Completed);
        assert!(runs[0].result.as_ref().unwrap().contains("first"));
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn unreadable_run_does_not_hide_saved_chats() {
        let path = std::env::temp_dir().join(format!(
            "tara-unreadable-run-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(state.send("Keep this fixture transcript"));
        state.checkpoint();
        let chat = state.current().id;
        state
            .draft_for(chat)
            .replace_text("/reason malformed fixture");
        assert!(state.send_draft());
        let run = state.runs[0].clone();
        drop(state);
        let db = Connection::open(&path).unwrap();
        db.execute(
            "UPDATE agent_runs SET context='not json' WHERE id=?",
            [run.id],
        )
        .unwrap();
        drop(db);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.unreadable_runs, 1);
        assert!(state.runs.is_empty());
        assert_eq!(
            state.current().messages[0].body,
            "Keep this fixture transcript"
        );
        assert!(state.live_allowed());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn presentation_preferences_survive_restart_and_reset() {
        use crate::theme::{AvatarBackdrop, AvatarScale, ChatPalette, Presentation};
        let path =
            std::env::temp_dir().join(format!("tara-presentation-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.presentation, Presentation::default());
        state.presentation = Presentation {
            palette: ChatPalette::Violet,
            avatar_scale: AvatarScale::Large,
            avatar_backdrop: AvatarBackdrop::Warm,
        };
        state.mark_dirty();
        state.checkpoint();
        drop(state);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.presentation.palette, ChatPalette::Violet);
        assert_eq!(state.presentation.avatar_scale, AvatarScale::Large);
        assert_eq!(state.presentation.avatar_backdrop, AvatarBackdrop::Warm);
        state.reset_presentation();
        state.checkpoint();
        drop(state);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.presentation, Presentation::default());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn archive_retains_transcript_owner_and_draft_after_restart() {
        let path =
            std::env::temp_dir().join(format!("tara-archive-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let id = s.current().id;
        assert!(s.send("Preserved synthetic conversation"));
        s.draft_for(id).replace_text("unsent fixture");
        s.archive_current();
        assert_ne!(s.current().id, id);
        assert_eq!(s.conversations.iter().filter(|c| c.archived).count(), 1);
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(!s.current().archived);
        let index = s.conversations.iter().position(|c| c.id == id).unwrap();
        s.open_conversation(index);
        assert_ne!(s.current().id, id);
        s.open_archived_chats();
        s.restore_archived(id);
        assert_eq!(s.current().id, id);
        assert_eq!(s.current().bot_id, 0);
        assert_eq!(
            s.current().messages[0].body,
            "Preserved synthetic conversation"
        );
        assert_eq!(s.current().draft.text, "unsent fixture");
        assert!(!s.current().archived);
        s.checkpoint();
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, id);
        assert!(!s.current().archived);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn library_import_attach_remove_and_restart_are_local_and_scoped() {
        let root = std::env::temp_dir().join(format!("tara-library-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let path = root.join("state.sqlite3");
        let file = root.join("example.txt");
        std::fs::write(&file, "Synthetic library attachment").unwrap();
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        s.open_library();
        s.import_library(0, &file, false);
        assert_eq!(s.library_entries.len(), 1);
        let id = s.library_entries[0].id;
        s.attach_library(id);
        assert!(
            s.current()
                .draft
                .text
                .contains("Synthetic library attachment")
        );
        assert!(s.current().messages.is_empty());
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, chat);
        assert!(
            s.current()
                .draft
                .text
                .contains("Synthetic library attachment")
        );
        s.open_library();
        assert_eq!(s.library_entries.len(), 1);
        s.remove_library(id);
        assert_eq!(s.library_entries.len(), 1);
        s.library_remove_confirm = Some(id);
        s.remove_library(id);
        assert!(s.library_entries.is_empty());
        assert!(
            s.current()
                .draft
                .text
                .contains("Synthetic library attachment")
        );
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn current_schema_opens_during_a_short_writer_lock_and_deleted_chat_cancels_pending() {
        use crate::runs::{Decision, Execution, Status};
        let path =
            std::env::temp_dir().join(format!("tara-core-lock-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        s.draft_for(chat).replace_text("/note fixture");
        assert!(s.send_draft());
        let run = s.runs[0].clone();
        s.decide_run(&run, Decision::Approve);
        drop(s);
        let lock = Connection::open(&path).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE;").unwrap();
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, chat);
        assert!(s.live_allowed());
        lock.execute_batch("ROLLBACK").unwrap();
        s.request_delete();
        s.confirm_delete();
        s.checkpoint();
        assert_ne!(s.current().id, chat);
        assert_eq!(s.runs[0].status, Status::Cancelled);
        drop(s);
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        drop(store);
        drop(lock);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod intelligence_tests {
    use super::*;
    use crate::{app::State, context_access::Owner, intelligence};
    fn path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tara-memory-{label}-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    #[test]
    fn v10_upgrade_restart_preserves_user_data_soul_memory_and_grants() {
        let path = path("upgrade");
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        state.send("existing user transcript");
        state.checkpoint();
        drop(state);
        // Simulate a v10 workspace with the other component's permission table already installed.
        let db = Connection::open(&path).unwrap();
        db.execute_batch("DROP TABLE intelligence_migrations;DROP TABLE agent_souls;DROP TABLE soul_versions;DROP TABLE memories;DROP TABLE memory_versions;DROP TABLE memory_fingerprints;DROP TABLE memory_sources;DROP TABLE memory_suppressed_sources; CREATE TABLE personal_context_migrations(version INTEGER PRIMARY KEY);INSERT INTO personal_context_migrations VALUES(1); PRAGMA user_version=10;").unwrap();
        drop(db);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.current().messages[0].body, "existing user transcript");
        state.open_soul();
        state.intelligence.fields[3].replace_text("Calm and analytical");
        state.save_soul_draft();
        let store = state.store.as_mut().unwrap();
        let id = store
            .intelligence_write(|tx| {
                let id =
                    intelligence::create(tx, Owner::User, "garden", "Personal garden basil", None)?;
                intelligence::set_share(tx, id, 1, 0, true)?;
                Ok(id)
            })
            .unwrap();
        drop(state);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let db = state.store.as_ref().unwrap().connection();
        assert_eq!(
            intelligence::soul(db, 0).unwrap().personality,
            "Calm and analytical"
        );
        assert_eq!(intelligence::get(db, id).unwrap().revision, 1);
        assert!(
            intelligence::retrieve(db, 0, "garden", 2048)
                .unwrap()
                .0
                .contains("Personal garden basil")
        );
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            10
        );
        drop(state);
        let mut store = Store::open(&path).unwrap();
        store.load().unwrap();
        store
            .intelligence_write(|tx| intelligence::forget(tx, id, 1))
            .unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert!(
            intelligence::retrieve(store.connection(), 0, "garden", 2048)
                .unwrap()
                .0
                .is_empty()
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn migration_seeds_original_identity_before_legacy_first_edit() {
        let path = path("soul-history");
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.edit_bot();
        s.bot_instructions
            .replace_text("Original legacy instructions");
        s.save_bot_edit();
        s.checkpoint();
        drop(s);
        let c = Connection::open(&path).unwrap();
        c.execute_batch("DROP TABLE agent_souls;DROP TABLE soul_versions;")
            .unwrap();
        drop(c);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.edit_bot();
        s.bot_instructions.replace_text("First post-upgrade edit");
        s.save_bot_edit();
        s.checkpoint();
        let c = s.store.as_ref().unwrap().connection();
        let original: String = c
            .query_row(
                "SELECT snapshot FROM soul_versions WHERE bot=0 AND revision=0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(original.contains("Original legacy instructions"));
        assert!(!original.contains("First post-upgrade edit"));
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn future_component_schema_is_rejected_without_downgrading_it() {
        let path = path("future");
        let store = Store::open(&path).unwrap();
        store
            .connection()
            .execute("INSERT INTO intelligence_migrations VALUES(2)", [])
            .unwrap();
        drop(store);
        assert!(Store::open(&path).is_err());
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT max(version) FROM intelligence_migrations",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}
