//! One host operation with an app-owned SQLite destination. The WebView supplies
//! neither content nor a path. The immutable checkpoint holds the original reply.
use super::*;

const STEP: &str = "save_task_result";
const PREFIX: &str = "save_task_result\n";
const DENIED: &str = "Пользователь отклонил сохранение результата.";

#[derive(Serialize)]
pub struct SaveCall {
    pub request: i64,
    pub attempt: i64,
    pub decision: Option<String>,
    pub reason: Option<String>,
    pub status: String,
}

impl TaskStore {
    fn open_save_store(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 4 {
            return Err("Для сохранения требуется зарегистрированная текстовая задача.".into());
        }
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(db)
    }

    pub fn request_save(&self, binding: &ChatBinding, parent: &str) -> Result<()> {
        let mut db = self.open_save_store()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task, result): (String, String) = tx.query_row(
            "SELECT t.task_id,result FROM tasks t JOIN text_progress USING(task_id)
             JOIN registered_chats USING(bot_id,chat_id)
             WHERE bot_id=?1 AND chat_id=?2 AND request_id=?3 AND status='completed'
             AND NOT EXISTS(SELECT 1 FROM tasks q WHERE q.bot_id=t.bot_id AND
                 q.status IN ('queued','approved','running','waiting_permission') AND
                 (q.chat_id=t.chat_id OR q.status!='waiting_permission'))
             AND NOT EXISTS(SELECT 1 FROM task_checkpoints c JOIN task_runs r ON r.id=c.run_id
                 WHERE r.task_id=t.task_id AND instr(c.detail,?4)=1)",
            params![binding.bot_id, binding.chat_id, parent, PREFIX],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let reply: serde_json::Value = serde_json::from_str(&result)?;
        let content = reply["content"]
            .as_str()
            .ok_or("Отсутствует текст ответа.")?;
        tx.execute(
            "UPDATE tasks SET status='running' WHERE task_id=?1",
            [&task],
        )?;
        let run: i64 = tx.query_row(
            "SELECT id FROM task_runs WHERE task_id=?1 AND status='running'",
            [&task],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO task_checkpoints(run_id,detail) VALUES(?1,?2)",
            params![run, format!("{PREFIX}{content}")],
        )?;
        tx.execute("INSERT INTO permission_requests(run_id) VALUES(?1)", [run])?;
        tx.execute(
            "UPDATE tasks SET status='waiting_permission' WHERE task_id=?1",
            [&task],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_call(&self, binding: &ChatBinding, parent: &str) -> Result<Option<SaveCall>> {
        if !self.0.try_exists()? {
            return Ok(None);
        }
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 4 {
            return Ok(None);
        }
        Ok(db
            .query_row(
                "SELECT p.id,r.attempt,p.decision,p.reason,t.status
            FROM tasks t JOIN registered_chats USING(bot_id,chat_id)
            JOIN task_runs r USING(task_id) JOIN task_checkpoints c ON c.run_id=r.id
            JOIN permission_requests p ON p.run_id=r.id
            WHERE bot_id=?1 AND chat_id=?2 AND request_id=?3 AND instr(c.detail,?4)=1
            AND r.attempt=(SELECT MAX(attempt) FROM task_runs WHERE task_id=t.task_id)",
                params![binding.bot_id, binding.chat_id, parent, PREFIX],
                |r| {
                    Ok(SaveCall {
                        request: r.get(0)?,
                        attempt: r.get(1)?,
                        decision: r.get(2)?,
                        reason: r.get(3)?,
                        status: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn resolve_save(
        &self,
        binding: &ChatBinding,
        parent: &str,
        request: i64,
        attempt: i64,
        approve: Option<bool>,
    ) -> Result<()> {
        let mut db = self.open_save_store()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task, detail, decision, status): (String,String,Option<String>,String) = tx.query_row(
            "SELECT t.task_id,c.detail,p.decision,t.status FROM tasks t JOIN registered_chats USING(bot_id,chat_id)
             JOIN task_runs r USING(task_id) JOIN task_checkpoints c ON c.run_id=r.id JOIN permission_requests p ON p.run_id=r.id
             WHERE bot_id=?1 AND chat_id=?2 AND request_id=?3 AND p.id=?4 AND r.attempt=?5 AND instr(c.detail,?6)=1
             AND r.attempt=(SELECT MAX(attempt) FROM task_runs WHERE task_id=t.task_id)",
            params![binding.bot_id,binding.chat_id,parent,request,attempt,PREFIX], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        if status != "waiting_permission" {
            return Err("Запрос уже обработан.".into());
        }
        let approved = match (decision.as_deref(), approve) {
            (None, Some(value)) => {
                tx.execute(
                    "UPDATE permission_requests SET decision=?2,reason=?3 WHERE id=?1",
                    params![
                        request,
                        if value { "approved" } else { "denied" },
                        (!value).then_some(DENIED)
                    ],
                )?;
                value
            }
            (Some("approved"), None) => true,
            (Some("denied"), None) => false,
            _ => return Err("Запрос уже обработан.".into()),
        };
        tx.execute(
            "UPDATE tasks SET status=?2 WHERE task_id=?1",
            params![task, if approved { "approved" } else { "queued" }],
        )?;
        tx.commit()?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if tx.execute("UPDATE tasks SET status='running' WHERE task_id=?1 AND status IN ('approved','queued')
                AND position=(SELECT position FROM ready_text_budget WHERE bot_id=?2 ORDER BY (status='approved') DESC,position LIMIT 1)",
                params![task,binding.bot_id])? == 1 {
                if approved {
                    tx.execute("INSERT INTO host_effects(task_id,step,owner_run,status,result)
                        SELECT task_id,?2,id,'confirmed',?3 FROM task_runs WHERE task_id=?1 AND status='running'",
                        params![task,STEP,detail.strip_prefix(PREFIX).ok_or("Invalid save checkpoint")?])?;
                }
                tx.execute("UPDATE tasks SET status='completed' WHERE task_id=?1", [&task])?;
                tx.commit()?;
                return if approved { Ok(()) } else { Err(DENIED.into()) };
            }
            if std::time::Instant::now() >= deadline {
                tx.execute("UPDATE tasks SET status='waiting_permission' WHERE task_id=?1 AND status IN ('approved','queued')", [&task])?;
                tx.commit()?;
                return Err("Слот занят. Продолжите сохранённый вызов позже.".into());
            }
            drop(tx);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}
