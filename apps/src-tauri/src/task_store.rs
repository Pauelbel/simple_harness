//! Host-side enqueue boundary. The caller supplies the bot's known chat membership
//! and effective settings separately from the message. No WebView command is exposed.
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{error::Error, fs, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub struct TaskStore(PathBuf);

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
pub struct QueuedTask {
    pub position: i64,
    pub task_id: String,
    pub bot_id: String,
    pub chat_id: String,
    pub request_id: String,
    pub text: String,
    pub snapshot: Snapshot,
}

pub enum Outcome {
    Completed,
    Failed,
    Cancelled,
}

fn read_task(row: &rusqlite::Row<'_>) -> Result<QueuedTask> {
    Ok(QueuedTask {
        position: row.get(0)?,
        task_id: row.get(1)?,
        bot_id: row.get(2)?,
        chat_id: row.get(3)?,
        request_id: row.get(4)?,
        text: row.get(5)?,
        snapshot: serde_json::from_str(&row.get::<_, String>(6)?)?,
    })
}

impl TaskStore {
    pub fn in_app_data(directory: PathBuf) -> Self {
        Self(directory.join("bot-tasks.sqlite3"))
    }

    fn open(&self) -> Result<Connection> {
        fs::create_dir_all(self.0.parent().ok_or("Missing app data directory")?)?;
        let mut db = Connection::open(&self.0)?;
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
        } else if version != 1 {
            return Err("Unsupported task database version".into());
        }
        tx.commit()?;
        Ok(db)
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
                "SELECT task_id, bot_id=?2 AND chat_id=?3 AND message=?4 AND snapshot=?5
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

    pub fn claim(&self, bot_id: &str) -> Result<Option<QueuedTask>> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = {
            let mut stmt = tx.prepare(
                "UPDATE tasks SET status='running' WHERE position=(
                    SELECT position FROM tasks WHERE bot_id=?1 AND status='queued'
                    ORDER BY position LIMIT 1
                 ) AND NOT EXISTS(SELECT 1 FROM tasks WHERE bot_id=?1 AND status='running')
                 RETURNING position,task_id,bot_id,chat_id,request_id,message,snapshot",
            )?;
            let mut rows = stmt.query([bot_id])?;
            rows.next()?.map(read_task).transpose()?
        };
        tx.commit()?;
        Ok(task)
    }

    pub fn finish(&self, bot_id: &str, task_id: &str, outcome: Outcome) -> Result<()> {
        let status = match outcome {
            Outcome::Completed => "completed",
            Outcome::Failed => "failed",
            Outcome::Cancelled => "cancelled",
        };
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE tasks SET status=?3 WHERE bot_id=?1 AND task_id=?2 AND status='running'",
            params![bot_id, task_id, status],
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
