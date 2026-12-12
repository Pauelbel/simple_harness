//! Host-side enqueue boundary. The caller supplies the bot's known chat membership
//! and effective settings separately from the message. No WebView command is exposed.
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{error::Error, fs, path::PathBuf};

pub(crate) const TEXT_DEADLINE: &str = "Истекло время запроса. Исход у модели неизвестен.";
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub struct TaskStore(PathBuf);
#[cfg(all(windows, feature = "extensions"))]
#[path = "catalog_adapter.rs"]
pub(crate) mod catalog_adapter;

pub(crate) struct CatalogCheckpoint {
    call_id: String,
    query: String,
    metadata: String,
}

#[derive(Clone, Copy)]
enum TextClaim {
    Queued,
    ApprovedCatalog,
}

enum TextStep<T> {
    Final(T),
    CatalogSearch { call_id: String, query: String },
}

fn catalog_checkpoint(db: &Connection, task: &str) -> Result<Option<CatalogCheckpoint>> {
    Ok(db
        .query_row(
            "SELECT call_id,query,metadata FROM catalog_checkpoints WHERE task_id=?",
            [task],
            |r| {
                Ok(CatalogCheckpoint {
                    call_id: r.get(0)?,
                    query: r.get(1)?,
                    metadata: r.get(2)?,
                })
            },
        )
        .optional()?)
}

pub struct BotContext<'a> {
    pub bot_id: &'a str,
    pub chat_ids: &'a [String],
    pub snapshot: &'a Snapshot,
}

pub struct Message<'a> {
    pub request_id: &'a str,
    pub chat_id: &'a str,
    pub text: &'a str,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FolderGrant {
    pub directory: PathBuf,
    pub writable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub model_id: String,
    // SHA-256 suffix identifying the endpoint in the host's credential vault.
    pub credential_target: Option<[u8; 32]>,
    pub system_prompt: String,
    pub primary_folder: Option<PathBuf>,
    pub grants: Vec<FolderGrant>,
    pub ask_permission: bool,
    pub context_window: u32,
    pub output_limit: u32,
}

#[derive(Debug, PartialEq)]
pub enum PermissionDecision {
    Approved { checkpoint: String },
    Denied { checkpoint: String, reason: String },
}

#[derive(Debug, PartialEq)]
pub struct QueuedTask {
    pub position: i64,
    pub last_permission: Option<PermissionDecision>,
    pub task_id: String,
    pub bot_id: String,
    pub chat_id: String,
    pub request_id: String,
    pub text: String,
    pub snapshot: Snapshot,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChatBinding {
    pub bot_id: String,
    pub chat_id: String,
}

#[derive(Serialize)]
pub struct RecoveryDetail {
    limit_reason: Option<String>,
    request: String,
    message: String,
    result: Option<String>,
    updates: Vec<String>,
    completed: bool,
}

#[derive(Serialize)]
pub struct DisplayedTurn {
    request: String,
    prompt: String,
    content: String,
    reasoning: Option<String>,
    model: String,
    updates: Vec<String>,
}

pub enum Outcome {
    Completed,
    Failed,
    Cancelled,
}

fn read_task(row: &rusqlite::Row<'_>) -> Result<QueuedTask> {
    Ok(QueuedTask {
        position: row.get(0)?,
        last_permission: None,
        task_id: row.get(1)?,
        bot_id: row.get(2)?,
        chat_id: row.get(3)?,
        request_id: row.get(4)?,
        text: row.get(5)?,
        snapshot: serde_json::from_str(&row.get::<_, String>(6)?)?,
    })
}

#[path = "skill_draft.rs"]
pub(crate) mod skill_draft;
#[path = "task_save.rs"]
mod task_save;
pub use task_save::SaveCall;

impl TaskStore {
    pub(crate) fn extraction_source(
        &self,
        binding: &ChatBinding,
        request: &str,
        checkpoint: bool,
    ) -> Result<(String, String)> {
        let db = self.open()?;
        let source = db.query_row(
            include_str!("memory_source.sql"),
            params![binding.bot_id, binding.chat_id, request, checkpoint],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(source)
    }
    pub(crate) fn memory_path(&self, binding: &ChatBinding) -> Result<PathBuf> {
        let owner: String = self.open()?.query_row(
            "SELECT bot_id FROM registered_chats JOIN registered_bots USING(bot_id) WHERE chat_id=?1 AND bot_id=?2",
            params![binding.chat_id, binding.bot_id],
            |row| row.get(0),
        )?;
        let owner = uuid::Uuid::parse_str(&owner)?;
        Ok(self.0.with_file_name(format!("memory-{owner}.sqlite3")))
    }

    pub fn in_app_data(directory: PathBuf) -> Self {
        Self(directory.join("bot-tasks.sqlite3"))
    }

    pub(crate) fn open(&self) -> Result<Connection> {
        fs::create_dir_all(self.0.parent().ok_or("Missing app data directory")?)?;
        let mut db = Connection::open(&self.0)?;
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            let legacy: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='tasks')",
                [],
                |r| r.get(0),
            )?;
            if legacy {
                tx.execute_batch("ALTER TABLE tasks RENAME TO tasks_p11")?;
            }
            tx.execute_batch(
                "CREATE TABLE tasks (
                    position INTEGER PRIMARY KEY AUTOINCREMENT,
                    task_id TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
                    bot_id TEXT NOT NULL, chat_id TEXT NOT NULL, request_id TEXT NOT NULL UNIQUE,
                    message TEXT NOT NULL, snapshot TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'queued'
                        CHECK(status IN ('queued','running','completed','failed','cancelled'))
                );
                CREATE UNIQUE INDEX one_running_per_bot ON tasks(bot_id) WHERE status='running';
                CREATE INDEX queued_by_bot ON tasks(bot_id,position) WHERE status='queued';",
            )?;
            if legacy {
                tx.execute_batch(
                    "INSERT INTO tasks(position,task_id,bot_id,chat_id,request_id,message,snapshot,status)
                     SELECT position,task_id,bot_id,chat_id,request_id,message,snapshot,status FROM tasks_p11;
                     DROP TABLE tasks_p11;",
                )?;
            }
            tx.execute_batch("PRAGMA user_version=1")?;
        } else if !(1..=4).contains(&version) {
            return Err("Unsupported task database version".into());
        }
        if version < 2 {
            tx.execute_batch(
                "CREATE TABLE registered_bots (
                    bot_id TEXT PRIMARY KEY NOT NULL, primary_folder TEXT NOT NULL
                 );
                 CREATE TABLE registered_chats (
                    chat_id TEXT PRIMARY KEY NOT NULL,
                    bot_id TEXT NOT NULL REFERENCES registered_bots(bot_id)
                 );
                 PRAGMA user_version=2;",
            )?;
        }
        if version < 3 {
            tx.execute_batch(include_str!("task_store_v3.sql"))?;
        }
        if version < 4 {
            tx.execute_batch(
                "CREATE TABLE text_progress(
                task_id TEXT PRIMARY KEY REFERENCES tasks(task_id),
                paused INTEGER NOT NULL DEFAULT 0, acknowledged INTEGER NOT NULL DEFAULT 0, result TEXT
            ); CREATE TABLE host_effects(
                    effect_id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
                    task_id TEXT NOT NULL REFERENCES tasks(task_id), step TEXT NOT NULL,
                    owner_run INTEGER NOT NULL REFERENCES task_runs(id), status TEXT NOT NULL
                    CHECK(status IN ('intent','confirmed','effect_unknown')), result TEXT,
                    UNIQUE(task_id,step)
                ); PRAGMA user_version=4;",
            )?;
        }
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS dependency_settings (
                bot_id TEXT PRIMARY KEY REFERENCES registered_bots(bot_id),
                mode TEXT NOT NULL CHECK(mode IN ('confirm','automatic'))
            )",
        )?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS text_schedules(
            bot TEXT PRIMARY KEY REFERENCES registered_bots(bot_id),
            chat TEXT NOT NULL REFERENCES registered_chats(chat_id), minute INTEGER NOT NULL,
            message TEXT NOT NULL, server TEXT NOT NULL, model TEXT NOT NULL,
            next INTEGER NOT NULL, revision TEXT NOT NULL DEFAULT(lower(hex(randomblob(16))))
        )",
        )?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS schedule_context(bot TEXT PRIMARY KEY REFERENCES text_schedules(bot) ON DELETE CASCADE, context TEXT NOT NULL)")?;
        tx.execute_batch(include_str!("task_timing.sql"))?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS consultation_links(
            source_task TEXT PRIMARY KEY REFERENCES tasks(task_id),
            advice_task TEXT UNIQUE NOT NULL REFERENCES tasks(task_id),
            consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN (0,1)))",
        )?;
        tx.execute_batch(include_str!("text_limits.sql"))?;
        tx.execute_batch(include_str!("token_usage.sql"))?;
        tx.execute_batch(include_str!("script_draft.sql"))?;
        tx.execute_batch(include_str!("catalog_checkpoint.sql"))?;
        tx.execute_batch(include_str!("consultation_intent.sql"))?;
        skill_draft::ensure_catalog(&tx)?;
        tx.commit()?;
        Ok(db)
    }

    /// Existing chat entry points must not execute a registered bot outside the queue.
    pub(crate) fn registered_bot(&self, bot_id: &str) -> Result<bool> {
        if !self.0.try_exists()? {
            return Ok(false);
        }
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 | 1 => Ok(false),
            2..=4 => Ok(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM registered_bots WHERE bot_id=?1)",
                [bot_id],
                |r| r.get(0),
            )?),
            _ => Err("Unsupported task database version".into()),
        }
    }

    // Read the immutable enqueue snapshot and current registrations in one DB view.
    #[cfg(all(windows, feature = "extensions"))]
    pub(crate) fn folder_inputs(
        &self,
        binding: &ChatBinding,
        task: &str,
    ) -> Result<(Snapshot, Vec<(String, String)>)> {
        let mut db =
            Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let tx = db.transaction()?;
        let raw: String = tx.query_row(
            "SELECT snapshot FROM tasks JOIN registered_chats USING(bot_id,chat_id)
             WHERE task_id=?1 AND bot_id=?2 AND chat_id=?3 AND status IN ('queued','running')",
            params![task, binding.bot_id, binding.chat_id],
            |row| row.get(0),
        )?;
        let mut stmt = tx.prepare("SELECT bot_id,primary_folder FROM registered_bots")?;
        let folders = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((serde_json::from_str(&raw)?, folders))
    }

    #[cfg(all(windows, feature = "extensions"))]
    pub(crate) fn record_dependency_folder(
        &self,
        binding: &ChatBinding,
        task: &str,
        folder: &std::path::Path,
    ) -> Result<()> {
        let mut db =
            Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 4 {
            return Err("Unsupported task database version".into());
        }
        tx.execute_batch(include_str!("task_dependency.sql"))?;
        let folder = folder.to_str().ok_or("Invalid project directory")?;
        let changed = tx.execute(
            "INSERT INTO dependency_proposals(task_id,folder)
             SELECT task_id,primary_folder FROM tasks JOIN registered_chats USING(bot_id,chat_id)
             JOIN registered_bots USING(bot_id)
             WHERE task_id=?1 AND bot_id=?2 AND chat_id=?3 AND primary_folder=?4
             AND json_extract(snapshot,'$.primary_folder')=?4 AND status IN ('queued','running')
             ON CONFLICT(task_id) DO UPDATE SET folder=excluded.folder
             WHERE folder=excluded.folder",
            params![task, binding.bot_id, binding.chat_id, folder],
        )?;
        if changed != 1 {
            return Err("Missing bound dependency folder".into());
        }
        tx.commit()?;
        Ok(())
    }

    #[cfg(all(windows, feature = "extensions"))]
    pub(crate) fn dependency_record_matches(
        &self,
        binding: &ChatBinding,
        task: &str,
        record: &str,
    ) -> Result<bool> {
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM dependency_proposals JOIN tasks USING(task_id)
             JOIN registered_chats USING(bot_id,chat_id) JOIN registered_bots USING(bot_id)
             WHERE task_id=?1 AND bot_id=?2 AND chat_id=?3 AND record=?4
             AND status IN ('queued','running') AND folder=primary_folder
             AND folder=json_extract(snapshot,'$.primary_folder')
             AND json_extract(record,'$.settings.mode')=CASE
             WHEN json_type(snapshot,'$.dependency_mode') IS NULL THEN 'confirm'
             ELSE json_extract(snapshot,'$.dependency_mode') END)",
            params![task, binding.bot_id, binding.chat_id, record],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn dependency_mode(&self, bot: &str) -> Result<String> {
        Ok(self.open()?.query_row(
            "SELECT coalesce(mode,'confirm') FROM registered_bots
             LEFT JOIN dependency_settings USING(bot_id) WHERE bot_id=?1",
            [bot],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn set_dependency_mode(&self, bot: &str, mode: &str) -> Result<()> {
        self.open()?.execute(
            "INSERT INTO dependency_settings(bot_id,mode) VALUES (?1,?2)
             ON CONFLICT(bot_id) DO UPDATE SET mode=excluded.mode",
            params![bot, mode],
        )?;
        Ok(())
    }

    // Called only by the native folder-picker handler. A binding grants no file access.
    pub(crate) fn register_new_bot(
        &self,
        pick: impl FnOnce() -> Result<Option<PathBuf>>,
    ) -> Result<Option<ChatBinding>> {
        let Some(folder) = pick()? else {
            return Ok(None);
        };
        let folder = folder.to_str().ok_or("Invalid primary folder")?;
        let binding = ChatBinding {
            bot_id: uuid::Uuid::new_v4().to_string(),
            chat_id: uuid::Uuid::new_v4().to_string(),
        };
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO registered_bots VALUES (?1,?2)",
            params![binding.bot_id, folder],
        )?;
        tx.execute(
            "INSERT INTO registered_chats VALUES (?1,?2)",
            params![binding.chat_id, binding.bot_id],
        )?;
        tx.commit()?;
        Ok(Some(binding))
    }

    pub(crate) fn register_sibling_chat(&self, existing: &ChatBinding) -> Result<ChatBinding> {
        let db = self.open()?;
        let chat_id = uuid::Uuid::new_v4().to_string();
        let count = db.execute(
            "INSERT INTO registered_chats(chat_id,bot_id)
             SELECT ?1,bot_id FROM registered_chats WHERE chat_id=?2 AND bot_id=?3",
            params![chat_id, existing.chat_id, existing.bot_id],
        )?;
        if count != 1 {
            return Err("Unknown bot/chat binding".into());
        }
        Ok(ChatBinding {
            chat_id,
            bot_id: existing.bot_id.clone(),
        })
    }

    fn pin_snapshot(db: &Connection, snapshot: &str, bot: &str) -> Result<String> {
        Ok(db.query_row(
            "SELECT json_set(?1,'$.dependency_mode',coalesce(
            (SELECT mode FROM dependency_settings WHERE bot_id=?2),'confirm'),
            '$.text_skill_versions',(SELECT json_group_array(id) FROM
                (SELECT id FROM text_skill_heads WHERE owner=?2 ORDER BY name)))",
            params![snapshot, bot],
            |r| r.get(0),
        )?)
    }

    pub fn enqueue(&self, owner: &BotContext, message: &Message) -> Result<String> {
        if [
            owner.bot_id,
            message.chat_id,
            message.request_id,
            message.text,
        ]
        .iter()
        .any(|s| s.trim().is_empty())
            || !owner.chat_ids.iter().any(|id| id == message.chat_id)
        {
            return Err("Invalid message or chat owner".into());
        }
        let snapshot = serde_json::to_string(owner.snapshot)?;
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let prior = tx
            .query_row(
                "SELECT task_id, bot_id=?2 AND chat_id=?3 AND message=?4 AND json_remove(snapshot,'$.dependency_mode','$.text_skill_versions')=json(?5)
             FROM tasks WHERE request_id=?1",
                params![
                    message.request_id,
                    owner.bot_id,
                    message.chat_id,
                    message.text,
                    snapshot
                ],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .optional()?;
        if let Some((id, matches)) = prior {
            return if matches {
                Ok(id)
            } else {
                Err("Conflicting request ID".into())
            };
        }
        let prior_update = tx
            .query_row(
                "SELECT p.task_id,t.bot_id=?2 AND t.chat_id=?3 AND p.message=?4 AND json_remove(p.snapshot,'$.dependency_mode','$.text_skill_versions')=json(?5)
             FROM pending_updates p JOIN tasks t USING(task_id) WHERE p.request_id=?1",
                params![
                    message.request_id,
                    owner.bot_id,
                    message.chat_id,
                    message.text,
                    snapshot
                ],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .optional()?;
        if let Some((id, matches)) = prior_update {
            return if matches {
                Ok(id)
            } else {
                Err("Conflicting request ID".into())
            };
        }
        let folder = owner
            .snapshot
            .primary_folder
            .as_ref()
            .ok_or("Select a primary folder")?;
        if !folder.is_absolute()
            || !folder.is_dir()
            || !owner
                .snapshot
                .grants
                .iter()
                .any(|grant| grant.directory == *folder)
        {
            return Err("Primary folder is unavailable or ungranted".into());
        }
        let snapshot = Self::pin_snapshot(&tx, &snapshot, owner.bot_id)?;
        let attached: Option<String> = tx
            .query_row(
                "INSERT INTO pending_updates(task_id,request_id,message,snapshot)
             SELECT task_id,?3,?4,CASE WHEN json_type(snapshot,'$.text_skill_versions') IS NULL
                 THEN json_remove(?5,'$.text_skill_versions')
                 ELSE json_set(?5,'$.text_skill_versions',json_extract(snapshot,'$.text_skill_versions')) END
             FROM tasks WHERE bot_id=?1 AND chat_id=?2
             AND status IN ('running','waiting_permission','approved')
             ORDER BY (status='running') DESC,position LIMIT 1 RETURNING task_id",
                params![
                    owner.bot_id,
                    message.chat_id,
                    message.request_id,
                    message.text,
                    snapshot
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = attached {
            tx.commit()?;
            return Ok(id);
        }
        let id = tx.query_row(
            "INSERT INTO tasks(bot_id,chat_id,request_id,message,snapshot)
             VALUES (?1,?2,?3,?4,?5) RETURNING task_id",
            params![
                owner.bot_id,
                message.chat_id,
                message.request_id,
                message.text,
                snapshot
            ],
            |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(id)
    }

    // Only this live sender can claim its own row. Reopening a database never drains it.
    pub(crate) fn run_text_attempt<T: Serialize>(
        &self,
        binding: &ChatBinding,
        request_id: &str,
        text: &str,
        model: &str,
        system: &str,
        selected_version: Option<&str>,
        stopped: impl Fn() -> bool,
        execute: impl FnMut(&[String], Option<std::time::Instant>) -> std::result::Result<T, String>,
    ) -> Result<T> {
        let (db, id) =
            self.prepare_text_attempt(binding, request_id, text, model, system, selected_version)?;
        self.dispatch_text(db, binding, id, stopped, execute)
    }

    pub(crate) fn prepare_text_attempt(
        &self,
        binding: &ChatBinding,
        request_id: &str,
        text: &str,
        model: &str,
        system: &str,
        selected_version: Option<&str>,
    ) -> Result<(Connection, String)> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let active: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE bot_id=?1 AND chat_id=?2
            AND status IN ('running','waiting_permission','approved'))",
            params![binding.bot_id, binding.chat_id],
            |r| r.get(0),
        )?;
        if active {
            return Err("В этом чате уже есть активная задача. Добавьте к ней сообщение.".into());
        }
        let id = Self::enqueue_text(
            &tx,
            binding,
            request_id,
            text,
            model,
            system,
            selected_version,
        )?;
        tx.commit()?;
        Ok((db, id))
    }

    pub(crate) fn enqueue_text(
        tx: &rusqlite::Transaction<'_>,
        binding: &ChatBinding,
        request_id: &str,
        text: &str,
        model: &str,
        system: &str,
        selected_version: Option<&str>,
    ) -> Result<String> {
        let folder: String = tx
            .query_row(
                "SELECT primary_folder FROM registered_chats JOIN registered_bots USING(bot_id)
             WHERE bot_id=?1 AND chat_id=?2",
                params![binding.bot_id, binding.chat_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or("Чат не зарегистрирован для этого бота.")?;
        let snapshot = Snapshot {
            model_id: model.into(),
            credential_target: None,
            system_prompt: system.into(),
            primary_folder: Some(folder.into()),
            grants: vec![],
            ask_permission: true,
            context_window: 8192,
            output_limit: 4096,
        };
        let mut pinned =
            Self::pin_snapshot(&tx, &serde_json::to_string(&snapshot)?, &binding.bot_id)?;
        if let Some(version) = selected_version {
            pinned=tx.query_row("SELECT json_set(?1,'$.selected_text_version',?2) WHERE EXISTS(
                SELECT 1 FROM json_each(?1,'$.text_skill_versions') p
                JOIN local_text_skill_versions v ON v.id=p.value
                WHERE v.id=?2 AND v.owner=?3 AND v.contract=1 AND length(CAST(v.body AS BLOB)) BETWEEN 1 AND 4096)",
                params![pinned,version,binding.bot_id], |r| r.get(0)).optional()?.ok_or("Выбранная версия недоступна, устарела или превышает 4096 байт.")?;
        }
        let id: Option<String> = tx
            .query_row(
                "INSERT INTO tasks(bot_id,chat_id,request_id,message,snapshot) VALUES (?1,?2,?3,?4,
             ?5)
             ON CONFLICT(request_id) DO NOTHING RETURNING task_id",
                params![binding.bot_id, binding.chat_id, request_id, text, pinned],
                |r| r.get(0),
            )
            .optional()?;
        let id = id.ok_or("Сообщение уже зарегистрировано. Повторная попытка не запущена.")?;
        tx.execute("INSERT INTO text_progress(task_id) VALUES (?1)", [&id])?;
        Ok(id)
    }

    pub(crate) fn pause_interrupted(&self) -> Result<bool> {
        if !self.0.try_exists()? {
            return Ok(false);
        }
        let existing =
            Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if existing.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? < 4 {
            return Ok(false);
        }
        drop(existing);
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let saves = tx.execute(
            "UPDATE tasks SET status='waiting_permission' WHERE status IN ('approved','queued')
            AND EXISTS(SELECT 1 FROM task_runs r JOIN task_checkpoints c ON c.run_id=r.id
              JOIN permission_requests p ON p.run_id=r.id WHERE r.task_id=tasks.task_id
              AND instr(c.detail,'save_task_result'||char(10))=1 AND p.decision IS NOT NULL)",
            [],
        )?;
        let cancelled_consultations=tx.execute("UPDATE tasks SET status='cancelled' WHERE status IN ('queued','running')
            AND task_id IN (SELECT advice_task FROM consultation_intents)", [])?;
        tx.execute("UPDATE text_progress SET paused=0 WHERE task_id IN (
            SELECT advice_task FROM consultation_intents JOIN tasks ON tasks.task_id=advice_task
            WHERE tasks.status='cancelled')", [])?;
        // An interrupted timed request has no acknowledged provider outcome.
        tx.execute("INSERT OR IGNORE INTO task_checkpoints(run_id,detail) SELECT run_id,'text_limit:time_unknown' FROM timed_text_call",[])?;
        tx.execute("UPDATE text_budget SET reason='time_unknown' WHERE task_id IN(SELECT task_id FROM timed_text_call)",[])?;
        tx.execute("DELETE FROM timed_text_call", [])?;
        let interrupted = tx.execute(
            "UPDATE text_progress SET paused=1 WHERE paused=0 AND task_id IN
            (SELECT task_id FROM tasks WHERE status IN ('queued','running'))",
            [],
        )?;
        tx.execute(
            "UPDATE tasks SET status='queued' WHERE status='running' AND task_id IN
            (SELECT task_id FROM text_progress WHERE paused=1)",
            [],
        )?;
        tx.commit()?;
        Ok(interrupted != 0 || saves != 0 || cancelled_consultations != 0)
    }

    pub(crate) fn recovery_detail(&self, binding: &ChatBinding) -> Result<Option<RecoveryDetail>> {
        if !self.0.try_exists()? {
            return Ok(None);
        }
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? != 4 {
            return Ok(None);
        }
        let row=db.query_row("SELECT t.task_id,message,result,request_id,status FROM tasks t JOIN text_progress USING(task_id)
            JOIN registered_chats USING(bot_id,chat_id) WHERE bot_id=?1 AND chat_id=?2
            AND (paused=1 OR acknowledged=0 AND status='completed') ORDER BY paused DESC,position LIMIT 1",
            params![binding.bot_id,binding.chat_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?))).optional()?;
        let Some((id, message, result, request, status)) = row else {
            return Ok(None);
        };
        let updates = db
            .prepare("SELECT message FROM pending_updates WHERE task_id=?1 ORDER BY id")?
            .query_map([&id], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // Existing v4 databases may be opened read-only before their next migration.
        let has_budget: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='text_budget')",
            [],
            |r| r.get(0),
        )?;
        let limit_reason = if has_budget {
            db.query_row(
                "SELECT reason FROM text_budget WHERE task_id=?",
                [&id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
        } else {
            None
        };
        Ok(Some(RecoveryDetail {
            limit_reason,
            message,
            result,
            updates,
            request,
            completed: status == "completed",
        }))
    }

    pub(crate) fn acknowledge_result(
        &self,
        binding: &ChatBinding,
        request: &str,
        displayed: bool,
    ) -> Result<()> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if displayed {
            tx.execute_batch("CREATE TABLE IF NOT EXISTS displayed_turns(task_id TEXT PRIMARY KEY REFERENCES tasks(task_id))")?;
            tx.execute("INSERT OR IGNORE INTO displayed_turns SELECT t.task_id FROM tasks t JOIN registered_chats USING(bot_id,chat_id) JOIN text_progress p USING(task_id) WHERE bot_id=?1 AND chat_id=?2 AND request_id=?3 AND t.status='completed' AND p.result IS NOT NULL",params![binding.bot_id,binding.chat_id,request])?;
        }
        tx.execute("UPDATE text_progress SET acknowledged=1 WHERE task_id IN
            (SELECT task_id FROM tasks JOIN registered_chats USING(bot_id,chat_id) WHERE status='completed'
            AND bot_id=?1 AND chat_id=?2 AND request_id=?3)",params![binding.bot_id,binding.chat_id,request])?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn displayed_turns(
        &self,
        b: &ChatBinding,
        after: Option<&str>,
    ) -> Result<Vec<DisplayedTurn>> {
        if !self.0.try_exists()? {
            return Ok(Vec::new());
        }
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='displayed_turns' AND type='table')",[],|r|r.get::<_,bool>(0))? {return Ok(Vec::new())}
        let mut stmt=db.prepare("SELECT request_id,json_extract(t.message,'$[#-1].content'),json_extract(p.result,'$.content'),json_extract(p.result,'$.reasoning'),json_extract(json_extract(snapshot,'$.model_id'),'$[1]'),(SELECT json_group_array(message) FROM (SELECT u.message FROM pending_updates u WHERE u.task_id=t.task_id AND delivered_run IS NOT NULL ORDER BY u.id)) FROM tasks t JOIN registered_chats USING(bot_id,chat_id) JOIN displayed_turns USING(task_id) JOIN text_progress p USING(task_id) WHERE bot_id=?1 AND chat_id=?2 AND position>coalesce((SELECT position FROM tasks WHERE bot_id=?1 AND chat_id=?2 AND request_id=?3),0) ORDER BY position LIMIT 32")?;
        let mut rows = stmt.query(params![b.bot_id, b.chat_id, after])?;
        let mut turns = Vec::new();
        while let Some(r) = rows.next()? {
            turns.push(DisplayedTurn {
                request: r.get(0)?,
                prompt: r.get(1)?,
                content: r.get(2)?,
                reasoning: r.get(3)?,
                model: r.get(4)?,
                updates: serde_json::from_str(&r.get::<_, String>(5)?)?,
            });
        }
        Ok(turns)
    }

    pub(crate) fn recover_text<T: Serialize>(
        &self,
        binding: &ChatBinding,
        request: &str,
        resume: bool,
        stopped: impl Fn() -> bool,
        mut execute: impl FnMut(
            &Snapshot,
            &str,
            &[String],
            Option<std::time::Instant>,
        ) -> std::result::Result<T, String>,
    ) -> Result<Option<T>> {
        self.recover_text_phase(
            binding,
            request,
            resume,
            stopped,
            |snapshot, envelope, updates, deadline, phase| {
                if phase.is_some() {
                    return Err("Для продолжения требуется адаптер каталога.".into());
                }
                execute(snapshot, envelope, updates, deadline)
            },
        )
    }

    pub(crate) fn recover_text_phase<T: Serialize>(
        &self,
        binding: &ChatBinding,
        request: &str,
        resume: bool,
        stopped: impl Fn() -> bool,
        mut execute: impl FnMut(
            &Snapshot,
            &str,
            &[String],
            Option<std::time::Instant>,
            Option<&CatalogCheckpoint>,
        ) -> std::result::Result<T, String>,
    ) -> Result<Option<T>> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = tx.query_row("SELECT position,t.task_id,bot_id,chat_id,request_id,message,snapshot
            FROM tasks t JOIN text_progress USING(task_id) JOIN registered_chats USING(bot_id,chat_id)
            WHERE paused=1 AND status='queued' AND bot_id=?1 AND chat_id=?2 AND request_id=?3",
            params![binding.bot_id,binding.chat_id,request], |r| Ok((r.get::<_,String>(1)?, r.get::<_,String>(5)?,r.get::<_,String>(6)?)))?;
        let (id, message, snapshot) = task;
        let snapshot: Snapshot = serde_json::from_str(&snapshot)?;
        if resume {
            let internal:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM consultation_intents WHERE advice_task=?)",[&id],|r|r.get(0))?;
            if internal {return Err("Повтор внутренней консультации недоступен.".into())}
            let unsettled:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM host_effects WHERE task_id=?1 AND status!='confirmed')",[&id],|r|r.get(0))?;
            if unsettled {
                return Err("Исход операции не подтверждён. Требуется проверка.".into());
            }
            let pause=tx.query_row("SELECT reason,final_result FROM text_budget WHERE task_id=? AND reason IS NOT NULL",[&id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?))).optional()?;
            if let Some((reason, finished)) = pause {
                if reason == "time_unknown" {
                    return Err(TEXT_DEADLINE.into());
                }
                if !finished {
                    let enabled: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM bot_token_limit WHERE bot=?)",
                        [&binding.bot_id],
                        |r| r.get(0),
                    )?;
                    if enabled {
                        return Err(
                            "Модель не гарантирует верхнюю границу расхода. Запрос не отправлен."
                                .into(),
                        );
                    }
                    tx.execute("DELETE FROM task_token_limit WHERE task_id=?", [&id])?;
                }
                if reason == "loop" {
                    return Err("Одинаковый запрос уже повторялся. Откажитесь от задачи и измените задание.".into());
                }
                // Only explicit recovery adopts the owner's revised limits.
                tx.execute("UPDATE text_budget SET (steps,attempts,seconds)=(SELECT steps,attempts,seconds FROM bot_text_limits WHERE bot=?2),reason=NULL WHERE task_id=?1",params![id,binding.bot_id])?;
                let still_limited:bool=tx.query_row("SELECT CASE WHEN final_result THEN seconds IS NOT NULL AND used_ms>=seconds*1000 ELSE (steps IS NOT NULL AND used_steps>=steps) OR (attempts IS NOT NULL AND used_attempts>=attempts) OR (seconds IS NOT NULL AND used_ms>=seconds*1000) END FROM text_budget WHERE task_id=?",[&id],|r|r.get(0))?;
                if still_limited {
                    return Err("Увеличьте исчерпанный лимит в настройках бота.".into());
                }
                if finished {
                    tx.execute("UPDATE text_progress SET paused=0 WHERE task_id=?", [&id])?;
                    tx.execute("UPDATE tasks SET status='completed' WHERE task_id=?", [&id])?;
                    tx.commit()?;
                    return Ok(None);
                }
            }
            let first: Option<String> = tx.query_row("SELECT task_id FROM ready_text_budget WHERE bot_id=?1 ORDER BY (status='approved') DESC,position LIMIT 1",[&binding.bot_id],|r|r.get(0)).optional()?;
            if first.as_ref() != Some(&id) {
                return Err("Сначала завершите предыдущую задачу бота.".into());
            }
        } else {
            tx.execute(
                "UPDATE tasks SET status='cancelled' WHERE task_id=?1",
                [&id],
            )?;
        }
        tx.execute("UPDATE text_progress SET paused=0 WHERE task_id=?1", [&id])?;
        let mut prior = tx.prepare("SELECT message FROM pending_updates WHERE task_id=?1 AND delivered_run IS NOT NULL ORDER BY id")?
            .query_map([&id],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.commit()?;
        if !resume {
            return Ok(None);
        }
        self.dispatch_text_steps(
            db,
            binding,
            id,
            TextClaim::Queued,
            stopped,
            |updates, deadline, phase| {
                prior.extend_from_slice(updates);
                execute(&snapshot, &message, &prior, deadline, phase).map(TextStep::Final)
            },
        )
        .map(Some)
    }

    pub(crate) fn dispatch_text<T: Serialize>(
        &self,
        db: Connection,
        binding: &ChatBinding,
        id: String,
        stopped: impl Fn() -> bool,
        mut execute: impl FnMut(&[String], Option<std::time::Instant>) -> std::result::Result<T, String>,
    ) -> Result<T> {
        self.dispatch_text_steps(
            db,
            binding,
            id,
            TextClaim::Queued,
            stopped,
            |updates, deadline, phase| {
                if phase.is_some() {
                    return Err("Продолжение поиска требует зарегистрированного адаптера.".into());
                }
                execute(updates, deadline).map(TextStep::Final)
            },
        )
    }

    fn catalog_scope(db: &Connection, binding: &ChatBinding, id: &str) -> Result<Option<String>> {
        Ok(db
            .query_row(
                include_str!("catalog_scope.sql"),
                params![id, binding.bot_id, binding.chat_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    fn claim_text(
        &self,
        db: &mut Connection,
        binding: &ChatBinding,
        id: &str,
        claim: TextClaim,
        stopped: &dyn Fn() -> bool,
    ) -> Result<i64> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        let initial = match claim {
            TextClaim::Queued => "queued",
            TextClaim::ApprovedCatalog => "approved",
        };
        loop {
            if stopped() || std::time::Instant::now() >= deadline {
                db.execute(
                    "UPDATE tasks SET status='cancelled' WHERE task_id=?1 AND bot_id=?2 AND chat_id=?3 AND status='queued' AND ?4='queued' AND task_id IN (SELECT task_id FROM text_progress WHERE paused=0)",
                    params![id,binding.bot_id,binding.chat_id,initial],
                )?;
                return Err("Ожидание слота завершено. Попытка не запущена.".into());
            }
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if tx.execute(
                "UPDATE tasks SET status='running' WHERE task_id=?1 AND bot_id=?2 AND chat_id=?3 AND status=?4
                AND task_id IN (SELECT task_id FROM text_progress WHERE paused=0)
                AND position=(SELECT position FROM ready_text_budget WHERE bot_id=?2 ORDER BY (status='approved') DESC,position LIMIT 1)
                AND NOT EXISTS(SELECT 1 FROM tasks WHERE bot_id=?2 AND status='running')",
                params![id, binding.bot_id,binding.chat_id,initial],
            )? == 1
            {
                if matches!(claim, TextClaim::ApprovedCatalog) && Self::catalog_scope(&tx, binding, id)?.is_none() {
                    return Err("Нет разрешения владельца на поиск.".into());
                }
                tx.commit()?;
                break;
            }
            drop(tx);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let run = self
            .current_run(&binding.bot_id, id)?
            .ok_or("Missing run")?;
        Ok(run)
    }

    fn dispatch_text_steps<T: Serialize>(
        &self,
        mut db: Connection,
        binding: &ChatBinding,
        id: String,
        claim: TextClaim,
        stopped: impl Fn() -> bool,
        mut execute: impl FnMut(
            &[String],
            Option<std::time::Instant>,
            Option<&CatalogCheckpoint>,
        ) -> std::result::Result<TextStep<T>, String>,
    ) -> Result<T> {
        let run = self.claim_text(&mut db, binding, &id, claim, &stopped)?;
        let mut updates = {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let updates = Self::deliver_updates(&tx, run)?;
            tx.commit()?;
            updates
        };
        loop {
            if stopped() {
                db.execute(
                    "UPDATE tasks SET status='cancelled' WHERE task_id=? AND status='running'",
                    [&id],
                )?;
                return Err("Запуск остановлен.".into());
            }
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // A legacy task starts accounting at its first supported dispatch.
            tx.execute(
                "INSERT OR IGNORE INTO text_budget(task_id) VALUES(?)",
                [&id],
            )?;
            // Identify effective input by the last delivered update (zero for the original).
            let input: i64 =
                tx.query_row(include_str!("text_budget_input.sql"), [&id], |r| r.get(0))?;
            let phase = catalog_checkpoint(&tx, &id)?;
            let input = if phase.is_some() { -1 - input } else { input };
            // These providers report usage only after completion. None exposes a
            // verified preflight input count or an atomic total-token ceiling.
            let capped: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM task_token_limit WHERE task_id=?)",
                [&id],
                |r| r.get(0),
            )?;
            if capped {
                Self::pause_for_limit(&tx, &id, run, "tokens", false)?;
                tx.commit()?;
                return Err("Верхняя граница токенов неизвестна. Запрос не отправлен.".into());
            }
            let reason: Option<String> = tx.query_row(
                include_str!("text_budget_check.sql"),
                params![id, run, input],
                |r| r.get(0),
            )?;
            if let Some(reason) = reason {
                Self::pause_for_limit(&tx, &id, run, &reason, false)?;
                tx.commit()?;
                return Err("Задача приостановлена. Проверьте причину в чате.".into());
            }
            tx.execute("UPDATE text_budget SET used_steps=used_steps+1,used_attempts=used_attempts+(last_run IS NOT ?2),last_run=?2,repeated=CASE WHEN last_input=?3 THEN repeated+1 ELSE 1 END,last_input=?3 WHERE task_id=?1",params![id,run,input])?;
            let remaining: Option<u64> = tx.query_row(
                "SELECT seconds*1000-used_ms FROM text_budget WHERE task_id=?",
                [&id],
                |r| r.get(0),
            )?;
            if remaining.is_some() {
                tx.execute("INSERT INTO timed_text_call VALUES(?,?)", params![id, run])?;
            }
            tx.commit()?;
            let start = std::time::Instant::now();
            let result = if stopped() {
                Err("Запуск остановлен.".into())
            } else {
                execute(
                    &updates,
                    remaining.map(|ms| start + std::time::Duration::from_millis(ms)),
                    phase.as_ref(),
                )
            };
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if remaining.is_some() {
                tx.execute(
                    "DELETE FROM timed_text_call WHERE task_id=? AND run_id=?",
                    params![id, run],
                )?;
            }
            let elapsed = start.elapsed().as_millis().min(i64::MAX as u128) as i64;
            tx.execute(
                "UPDATE text_budget SET used_ms=used_ms+? WHERE task_id=?",
                params![elapsed, id],
            )?;
            if !stopped() && result.as_ref().err().is_some_and(|e| e == TEXT_DEADLINE) {
                Self::pause_for_limit(&tx, &id, run, "time_unknown", false)?;
                tx.commit()?;
                return Err(TEXT_DEADLINE.into());
            }
            let result = match result {
                Ok(TextStep::Final(value)) => Ok(value),
                Ok(TextStep::CatalogSearch { call_id, query }) => {
                    if stopped() {
                        Err("Запуск остановлен.".into())
                    } else if Self::catalog_scope(&tx, binding, &id)?.as_deref()
                        != Some(query.as_str())
                    {
                        Err("Владелец не разрешил этот поиск.".into())
                    } else if phase.is_some()
                        || call_id.is_empty()
                        || call_id.len() > 120
                        || call_id.chars().any(char::is_control)
                        || query.chars().count() > 160
                    {
                        Err("Недопустимый или повторный поиск.".into())
                    } else {
                        let rows = Self::published_metadata(&tx, &query)?;
                        let mut metadata = Vec::new();
                        for row in rows {
                            metadata.push(row);
                            if serde_json::to_vec(&metadata)?.len() > 4096 {
                                metadata.pop();
                                break;
                            }
                        }
                        tx.execute("INSERT INTO catalog_checkpoints(task_id,call_id,query,metadata) VALUES(?,?,?,?)",
                            params![id,call_id,query,serde_json::to_string(&metadata)?])?;
                        tx.execute("INSERT INTO text_step_usage SELECT task_id,used_steps,NULL,NULL FROM text_budget WHERE task_id=?", [&id])?;
                        updates = Self::deliver_updates(&tx, run)?;
                        tx.commit()?;
                        continue;
                    }
                }
                Err(error) => Err(error),
            };
            if let Ok(value) = &result {
                let saved = serde_json::to_string(value)?;
                tx.execute("INSERT INTO text_step_usage SELECT task_id,used_steps,json_extract(?2,'$.usage.prompt_tokens'),json_extract(?2,'$.usage.completion_tokens') FROM text_budget WHERE task_id=?1",params![id,saved])?;
                tx.execute(
                    "UPDATE text_progress SET result=?2 WHERE task_id=?1",
                    params![id, saved],
                )?;
            }
            let status = if stopped() {
                "cancelled"
            } else if result.is_err() {
                "failed"
            } else {
                updates = Self::deliver_updates(&tx, run)?;
                if !updates.is_empty() {
                    tx.commit()?;
                    continue;
                }
                let over_time:bool=tx.query_row("SELECT seconds IS NOT NULL AND used_ms>=seconds*1000 FROM text_budget WHERE task_id=?",[&id],|r|r.get(0))?;
                if over_time {
                    Self::pause_for_limit(&tx, &id, run, "time", true)?;
                    tx.commit()?;
                    return Err(
                        "Лимит времени исчерпан. Ответ сохранён в контрольной точке.".into(),
                    );
                }
                "completed"
            };
            if tx.execute(
                "UPDATE tasks SET status=?2 WHERE task_id=?1 AND status='running'
                AND EXISTS(SELECT 1 FROM task_runs WHERE id=?3 AND status='running')",
                params![id, status, run],
            )? != 1
            {
                return Err("Text attempt is no longer current".into());
            }
            tx.commit()?;
            if status == "cancelled" {
                return Err("Запуск остановлен.".into());
            }
            return Ok(result?);
        }
    }

    fn pause_for_limit(
        tx: &rusqlite::Transaction<'_>,
        id: &str,
        run: i64,
        reason: &str,
        finished: bool,
    ) -> Result<()> {
        tx.execute(
            "INSERT INTO task_checkpoints(run_id,detail) VALUES(?,?)",
            params![run, format!("text_limit:{reason}")],
        )?;
        tx.execute(
            "UPDATE text_budget SET reason=?,final_result=? WHERE task_id=?",
            params![reason, finished, id],
        )?;
        tx.execute("UPDATE text_progress SET paused=1 WHERE task_id=?", [id])?;
        tx.execute(
            "UPDATE tasks SET status='queued' WHERE task_id=? AND status='running'",
            [id],
        )?;
        Ok(())
    }

    pub fn claim(&self, bot_id: &str) -> Result<Option<QueuedTask>> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut task = {
            let mut stmt = tx.prepare(
                "UPDATE tasks SET status='running' WHERE position=(
                    SELECT position FROM ready_text_budget WHERE bot_id=?1
                    ORDER BY (status='approved') DESC,position LIMIT 1
                 ) AND task_id NOT IN (SELECT task_id FROM text_progress) AND NOT EXISTS(SELECT 1 FROM tasks WHERE bot_id=?1 AND status='running')
                 RETURNING position,task_id,bot_id,chat_id,request_id,message,snapshot",
            )?;
            let mut rows = stmt.query([bot_id])?;
            rows.next()?.map(read_task).transpose()?
        };
        if let Some(task) = &mut task {
            task.last_permission = tx.query_row(
                "SELECT c.detail,p.reason FROM permission_requests p JOIN task_checkpoints c USING(run_id)
                 JOIN task_runs r ON r.id=c.run_id WHERE r.task_id=?1 AND p.decision IS NOT NULL
                 ORDER BY r.attempt DESC LIMIT 1", [&task.task_id], |row| {
                    let checkpoint = row.get(0)?;
                    Ok(match row.get::<_,Option<String>>(1)? {
                        Some(reason) => PermissionDecision::Denied {checkpoint,reason},
                        None => PermissionDecision::Approved {checkpoint},
                    })
                },
            ).optional()?;
        }
        tx.commit()?;
        Ok(task)
    }

    pub(crate) fn append_registered_update(
        &self,
        binding: &ChatBinding,
        parent: &str,
        request: &str,
        message: &str,
    ) -> Result<()> {
        if message.trim().is_empty()
            || message.chars().count() > 4000
            || uuid::Uuid::parse_str(request).is_err()
        {
            return Err("Некорректное дополнение.".into());
        }
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task, snapshot, status): (String, String, String) = tx.query_row(
            "SELECT task_id,snapshot,status FROM tasks JOIN registered_chats USING(bot_id,chat_id)
            WHERE bot_id=?1 AND chat_id=?2 AND request_id=?3 AND NOT EXISTS(
                SELECT 1 FROM task_runs r JOIN task_checkpoints c ON c.run_id=r.id
                WHERE r.task_id=tasks.task_id AND instr(c.detail,'save_task_result'||char(10))=1)",
            params![binding.bot_id, binding.chat_id, parent],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let prior: Option<bool> = tx
            .query_row(
                "SELECT task_id=?1 AND message=?2 FROM pending_updates WHERE request_id=?3",
                params![task, message, request],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(matches) = prior {
            return if matches {
                Ok(())
            } else {
                Err("Conflicting request ID".into())
            };
        }
        if !matches!(
            status.as_str(),
            "running" | "waiting_permission" | "approved"
        ) {
            return Err("Задача уже завершена или ещё не запущена.".into());
        }
        let size:i64 = tx.query_row("SELECT length(message)+COALESCE((SELECT SUM(length(p.message)) FROM pending_updates p WHERE p.task_id=t.task_id),0)
            FROM tasks t WHERE task_id=?1",[&task],|r|r.get(0))?;
        if size + message.chars().count() as i64 > 6000 {
            return Err("Контекст текстового профиля заполнен.".into());
        }
        tx.execute(
            "INSERT INTO pending_updates(task_id,request_id,message,snapshot) VALUES (?1,?2,?3,?4)",
            params![task, request, message, snapshot],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn registered_status(
        &self,
        binding: &ChatBinding,
    ) -> Result<Option<(String, String, i64)>> {
        if !self.0.try_exists()? {
            return Ok(None);
        }
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 3 {
            return Ok(None);
        }
        if version == 3 {
            return Ok(db.query_row("SELECT request_id,status,COALESCE((SELECT MAX(attempt) FROM task_runs r WHERE r.task_id=t.task_id),0)
                FROM tasks t JOIN registered_chats USING(bot_id,chat_id) WHERE bot_id=?1 AND chat_id=?2 AND status IN ('queued','running','waiting_permission','approved')
                ORDER BY (status='running') DESC,position LIMIT 1",params![binding.bot_id,binding.chat_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?);
        }
        if version > 4 {
            return Err("Unsupported task database version".into());
        }
        Ok(db.query_row(
            "SELECT request_id,CASE WHEN EXISTS(SELECT 1 FROM text_progress p WHERE p.task_id=t.task_id AND paused=1) THEN 'recovery' ELSE status END,COALESCE((SELECT MAX(attempt) FROM task_runs r WHERE r.task_id=t.task_id),0)
             FROM tasks t JOIN registered_chats USING(bot_id,chat_id) WHERE bot_id=?1 AND chat_id=?2 AND status IN ('queued','running','waiting_permission','approved')
             ORDER BY (status='running') DESC,position LIMIT 1",params![binding.bot_id,binding.chat_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?)
    }

    /// Host-only. A new attempt may execute a prior intent only after proving absence.
    /// The caller checks the current grant at the point of execution.
    pub(crate) fn host_effect(
        &self,
        run: i64,
        step: &str,
        authorize: impl FnOnce() -> Result<()>,
        observe: impl FnOnce(&str) -> Result<Option<String>>,
        perform: impl FnOnce(&str) -> Result<String>,
    ) -> Result<String> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task: String = tx.query_row(
            "SELECT task_id FROM task_runs WHERE id=?1 AND status='running'",
            [run],
            |r| r.get(0),
        )?;
        let fresh = tx.execute(
            "INSERT INTO host_effects(task_id,step,owner_run,status)
            VALUES(?1,?2,?3,'intent') ON CONFLICT(task_id,step) DO NOTHING",
            params![task, step, run],
        )? == 1;
        let (id,owner,status,result):(String,i64,String,Option<String>)=tx.query_row(
            "SELECT effect_id,owner_run,status,result FROM host_effects WHERE task_id=?1 AND step=?2",
            params![task,step],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        if status == "confirmed" {
            return result.ok_or_else(|| "Missing confirmed result".into());
        }
        if status == "effect_unknown" {
            return Err("effect_unknown".into());
        }
        if !fresh && owner == run {
            return Err("Effect already in progress".into());
        }
        authorize()?;
        tx.execute(
            "UPDATE host_effects SET owner_run=?2 WHERE effect_id=?1",
            params![id, run],
        )?;
        tx.commit()?;
        let outcome = if fresh {
            perform(&id)
        } else {
            match observe(&id) {
                Ok(Some(value)) => Ok(value),
                Ok(None) => perform(&id),
                Err(error) => Err(error),
            }
        };
        let (status, result) = match &outcome {
            Ok(value) => ("confirmed", Some(value)),
            Err(_) => ("effect_unknown", None),
        };
        if db.execute("UPDATE host_effects SET status=?3,result=?4 WHERE effect_id=?1 AND owner_run=?2 AND status='intent'",
            params![id,run,status,result])?!=1 {return Err("Effect ownership changed".into());}
        outcome
    }

    pub fn current_run(&self, bot: &str, task: &str) -> Result<Option<i64>> {
        Ok(self.open()?.query_row(
            "SELECT r.id FROM task_runs r JOIN tasks t USING(task_id) WHERE t.bot_id=?1 AND t.task_id=?2 AND r.status='running'",
            params![bot, task], |r| r.get(0),
        ).optional()?)
    }

    /// Only native callers holding the current run may yield its slot.
    pub fn wait_for_permission(&self, run_id: i64, checkpoint: &str) -> Result<i64> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let request = Self::record_permission_request(&tx, run_id, checkpoint)?;
        tx.commit()?;
        Ok(request)
    }

    fn record_permission_request(
        tx: &rusqlite::Transaction<'_>,
        run_id: i64,
        checkpoint: &str,
    ) -> Result<i64> {
        let task_id: String = tx.query_row(
            "SELECT task_id FROM task_runs WHERE id=?1 AND status='running'",
            [run_id],
            |r| r.get(0),
        )?;
        let denied: Option<String> = tx.query_row(
            "SELECT p.reason FROM permission_requests p JOIN task_checkpoints c USING(run_id)
             JOIN task_runs r ON r.id=c.run_id WHERE r.task_id=?1 AND c.detail=?2 AND p.decision='denied' LIMIT 1",
            params![task_id,checkpoint], |r|r.get(0),
        ).optional()?;
        if let Some(reason) = denied {
            return Err(reason.into());
        }
        tx.execute(
            "INSERT INTO task_checkpoints VALUES (?1,?2)",
            params![run_id, checkpoint],
        )?;
        tx.execute(
            "INSERT INTO permission_requests(run_id) VALUES (?1)",
            [run_id],
        )?;
        let request = tx.last_insert_rowid();
        tx.execute(
            "UPDATE tasks SET status='waiting_permission' WHERE task_id=?1 AND status='running'",
            [task_id],
        )?;
        Ok(request)
    }

    /// Approval is scheduling state only. It never writes a grant or restores a snapshot.
    pub fn decide(&self, request: i64, denial: Option<&str>) -> Result<()> {
        if denial.is_some_and(|s| s.trim().is_empty()) {
            return Err("A denial needs a reason".into());
        }
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::record_decision(&tx, request, denial)?;
        tx.commit()?;
        Ok(())
    }

    fn record_decision(
        tx: &rusqlite::Transaction<'_>,
        request: i64,
        denial: Option<&str>,
    ) -> Result<()> {
        let decision = if denial.is_some() {
            "denied"
        } else {
            "approved"
        };
        let (task, prior, reason): (String, Option<String>, Option<String>) = tx.query_row(
            "SELECT task_id,decision,reason FROM permission_requests p JOIN task_runs r ON r.id=p.run_id WHERE p.id=?1",
            [request], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        )?;
        if let Some(prior) = prior {
            return if prior == decision && reason.as_deref() == denial {
                Ok(())
            } else {
                Err("Decision already recorded".into())
            };
        }
        tx.execute(
            "UPDATE permission_requests SET decision=?2,reason=?3 WHERE id=?1",
            params![request, decision, denial],
        )?;
        let status = if denial.is_some() {
            "queued"
        } else {
            "approved"
        };
        if tx.execute(
            "UPDATE tasks SET status=?2 WHERE task_id=?1 AND status='waiting_permission'",
            params![task, status],
        )? != 1
        {
            return Err("Task is no longer waiting".into());
        }
        Ok(())
    }

    pub fn take_updates(&self, run_id: i64) -> Result<Vec<String>> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let messages = Self::deliver_updates(&tx, run_id)?;
        tx.commit()?;
        Ok(messages)
    }

    fn deliver_updates(tx: &rusqlite::Transaction<'_>, run_id: i64) -> Result<Vec<String>> {
        let task: String = tx.query_row(
            "SELECT task_id FROM task_runs WHERE id=?1 AND status='running'",
            [run_id],
            |r| r.get(0),
        )?;
        let messages = tx.prepare("SELECT message FROM pending_updates WHERE task_id=?1 AND delivered_run IS NULL ORDER BY id")?
            .query_map([&task], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute("UPDATE pending_updates SET delivered_run=?2 WHERE task_id=?1 AND delivered_run IS NULL", params![task,run_id])?;
        Ok(messages)
    }

    pub fn finish(&self, bot_id: &str, task_id: &str, outcome: Outcome) -> Result<()> {
        // The P1.2 API addresses only the original attempt.
        let db = self.open()?;
        let run: i64 = db.query_row(
            "SELECT r.id FROM task_runs r JOIN tasks t USING(task_id)
            WHERE bot_id=?1 AND task_id=?2 AND attempt=1",
            params![bot_id, task_id],
            |r| r.get(0),
        )?;
        self.finish_run(run, outcome)
    }

    pub fn finish_run(&self, run: i64, outcome: Outcome) -> Result<()> {
        let status = match outcome {
            Outcome::Completed => "completed",
            Outcome::Failed => "failed",
            Outcome::Cancelled => "cancelled",
        };
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE tasks SET status=?2 WHERE task_id=(SELECT task_id FROM task_runs WHERE id=?1 AND status='running') AND status='running'
             AND (?2 != 'completed' OR NOT EXISTS(SELECT 1 FROM pending_updates p WHERE p.task_id=tasks.task_id AND delivered_run IS NULL))",
            params![run,status],
        )? != 1
        {
            return Err("Task is not running for this bot".into());
        }
        tx.commit()?;
        Ok(())
    }

    pub fn queued(&self, bot_id: &str) -> Result<Vec<QueuedTask>> {
        let db = self.open()?;
        let mut stmt = db.prepare(
            "SELECT position,task_id,bot_id,chat_id,request_id,message,snapshot
             FROM tasks WHERE bot_id=?1 AND status='queued' ORDER BY position",
        )?;
        let mut rows = stmt.query([bot_id])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push(read_task(row)?);
        }
        Ok(result)
    }
}

#[cfg(test)]
#[path = "../../../tests/native-task-store.rs"]
mod tests;
