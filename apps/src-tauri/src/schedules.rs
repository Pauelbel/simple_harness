use crate::models::{request_with_messages, server::Server, ChatMessage, ModelAction};
use crate::task_store::{ChatBinding, Snapshot, TaskStore};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

type Error = Box<dyn std::error::Error + Send + Sync>;
const DAY: i64 = 86400;
fn now() -> Result<i64, Error> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64)
}
fn latest(now: i64, minute: i64) -> i64 {
    (now - minute * 60).div_euclid(DAY) * DAY + minute * 60
}

#[derive(Serialize)]
pub struct Schedule {
    minute: i64,
    text: String,
    next: i64,
    revision: String,
    server: String,
    model: String,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Read,
    Save {
        minute: i64,
        text: String,
        server: String,
        model: String,
    },
    Disable {
        revision: String,
    },
    Skip {
        revision: String,
        occurrence: i64,
    },
    Confirm {
        revision: String,
        occurrence: i64,
    },
}
fn read(db: &rusqlite::Connection, binding: &ChatBinding) -> Result<Option<Schedule>, Error> {
    let row = db.query_row(
        "SELECT minute,message,next,revision,server,model FROM text_schedules WHERE bot=? AND chat=?",
        params![binding.bot_id, binding.chat_id],
        |r| Ok(Schedule {
            minute: r.get(0)?, text: r.get(1)?, next: r.get(2)?,
            revision: r.get(3)?, server: r.get(4)?, model: r.get(5)?,
        }),
    ).optional()?;
    Ok(row)
}

#[tauri::command]
pub async fn chat_schedule(
    app: AppHandle,
    binding: ChatBinding,
    operation: Action,
) -> Result<Option<Schedule>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        change(
            &app.state::<TaskStore>(),
            &binding,
            operation,
            now()?,
            reply,
        )
    })
    .await
    .map_err(|_| "Расписание недоступно.")?
    .map_err(|e| e.to_string())
}
fn reply(
    server: &Server,
    model: &str,
    messages: &[ChatMessage],
) -> Result<crate::models::ModelReply, String> {
    tauri::async_runtime::block_on(request_with_messages(
        ModelAction::Reply,
        server,
        Some(model),
        Some(messages),
        &[],
        None,
    ))
}

fn change(
    store: &TaskStore,
    binding: &ChatBinding,
    operation: Action,
    time: i64,
    mut execute: impl FnMut(&Server, &str, &[ChatMessage]) -> Result<crate::models::ModelReply, String>,
) -> Result<Option<Schedule>, Error> {
    let mut db = store.open()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let folder:String = tx.query_row(
        "SELECT primary_folder FROM registered_bots JOIN registered_chats USING(bot_id) WHERE bot_id=? AND chat_id=?",
        params![binding.bot_id,binding.chat_id], |r|r.get(0),
    )?;
    if matches!(&operation, Action::Save { .. } | Action::Disable { .. }) {
        tx.execute(
            "UPDATE tasks SET status='cancelled' WHERE bot_id=?1 AND chat_id=?2 AND status='queued'
             AND request_id GLOB (SELECT 'schedule-'||revision||'-*' FROM text_schedules WHERE bot=?1 AND chat=?2)",
            params![binding.bot_id,binding.chat_id],
        )?;
    }
    match operation {
        Action::Read => return read(&tx, binding),
        Action::Save {
            minute,
            text,
            server,
            model,
        } => {
            let server = Server::local(&server)?;
            if !(0..1440).contains(&minute)
                || text.trim().is_empty()
                || text.len() > 2048
                || model.trim().is_empty()
                || model.len() > 200
            {
                return Err("Проверьте время, модель и текст (до 2048 байт).".into());
            }
            tx.execute(
                "INSERT INTO text_schedules(bot,chat,minute,message,server,model,next) VALUES(?,?,?,?,?,?,?)
                 ON CONFLICT(bot) DO UPDATE SET chat=excluded.chat,minute=excluded.minute,message=excluded.message,
                 server=excluded.server,model=excluded.model,next=excluded.next,revision=lower(hex(randomblob(16)))",
                params![binding.bot_id,binding.chat_id,minute,text,server.endpoint(),model,latest(time,minute)+DAY],
            )?;
        }
        Action::Disable { revision } => {
            let changed = tx.execute(
                "DELETE FROM text_schedules WHERE bot=? AND chat=? AND revision=?",
                params![binding.bot_id, binding.chat_id, revision],
            )?;
            if changed != 1 {
                return Err("Расписание уже изменилось.".into());
            }
        }
        decision => {
            let (revision, occurrence, confirm) = match decision {
                Action::Confirm {
                    revision,
                    occurrence,
                } => (revision, occurrence, true),
                Action::Skip {
                    revision,
                    occurrence,
                } => (revision, occurrence, false),
                _ => unreachable!(),
            };
            let schedule = read(&tx, binding)?.ok_or("Расписание отключено.")?;
            if schedule.revision != revision
                || schedule.next > occurrence
                || latest(time, schedule.minute) != occurrence
            {
                return Err("Предложение устарело.".into());
            }
            tx.execute(
                "UPDATE text_schedules SET next=? WHERE bot=?",
                params![occurrence + DAY, binding.bot_id],
            )?;
            if confirm {
                let server = Server::local(&schedule.server)?;
                let profile = serde_json::to_string(&(server.endpoint(), &schedule.model))?;
                let snapshot = Snapshot {
                    model_id: profile,
                    credential_target: None,
                    system_prompt: String::new(),
                    primary_folder: Some(folder.into()),
                    grants: vec![],
                    ask_permission: true,
                    context_window: 8192,
                    output_limit: 4096,
                };
                let mut messages = vec![ChatMessage {
                    role: "user".into(),
                    content: schedule.text,
                }];
                let request = format!("schedule-{revision}-{occurrence}");
                let id:String = tx.query_row(
                    "INSERT INTO tasks(bot_id,chat_id,request_id,message,snapshot) VALUES(?,?,?,?,?) RETURNING task_id",
                    params![binding.bot_id,binding.chat_id,request,serde_json::to_string(&messages)?,serde_json::to_string(&snapshot)?],
                    |r|r.get(0),
                )?;
                tx.execute("INSERT INTO text_progress(task_id) VALUES(?)", [&id])?;
                tx.commit()?;
                store.dispatch_text(
                    db,
                    binding,
                    id,
                    || false,
                    |updates| {
                        messages.extend(updates.iter().map(|s| ChatMessage {
                            role: "user".into(),
                            content: s.clone(),
                        }));
                        execute(&server, &schedule.model, &messages)
                    },
                )?;
                return read(&store.open()?, binding);
            }
        }
    }
    tx.commit()?;
    read(&db, binding)
}
// Only occurrences crossed by this running process are eligible for automatic dispatch.
// A long sleep, restart or an older missed occurrence leaves one offer for the owner.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut previous = now().unwrap_or(i64::MAX);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(15));
            let Ok(current) = now() else { continue };
            if current >= previous && current - previous <= 60 {
                let handles = due(&app, previous, current).unwrap_or_default();
                for (binding, revision, occurrence) in handles {
                    let handle = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        let _ = change(
                            &handle.state::<TaskStore>(),
                            &binding,
                            Action::Confirm {
                                revision,
                                occurrence,
                            },
                            current,
                            reply,
                        );
                    });
                }
            }
            previous = current;
        }
    });
}
fn due(
    app: &AppHandle,
    previous: i64,
    current: i64,
) -> Result<Vec<(ChatBinding, String, i64)>, Error> {
    let path = app.path().app_data_dir()?.join("bot-tasks.sqlite3");
    if !path.is_file() {
        return Ok(vec![]);
    }
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt =
        db.prepare("SELECT bot,chat,revision,next FROM text_schedules WHERE next>? AND next<=?")?;
    let rows = stmt.query_map(params![previous, current], |r| {
        Ok((
            ChatBinding {
                bot_id: r.get(0)?,
                chat_id: r.get(1)?,
            },
            r.get(2)?,
            r.get(3)?,
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_clock_reopen_coalesces_and_requires_a_current_decision() {
        let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let store = TaskStore::in_app_data(temp.clone());
        let b = store
            .register_new_bot(|| Ok(Some(temp.clone())))
            .unwrap()
            .unwrap();
        let start = DAY * 20;
        let save = || Action::Save {
            minute: 60,
            text: "fixture".into(),
            server: "http://127.0.0.1:1234".into(),
            model: "fixture".into(),
        };
        let model = |_: &Server, _: &str, msg: &[ChatMessage]| {
            assert_eq!(msg.len(), 1);
            assert_eq!(msg[0].content, "fixture");
            Ok(crate::models::ModelReply::Answer {
                content: "done".into(),
                reasoning: None,
            })
        };
        let first = change(&store, &b, save(), start, model).unwrap().unwrap();
        assert_eq!(first.next, start + 3600);
        let edited = change(&store, &b, save(), start, model).unwrap().unwrap();
        assert_ne!(first.revision, edited.revision);
        let due = start + 3 * DAY + 3600;
        let confirm = |rev: &str, occurrence| Action::Confirm {
            revision: rev.into(),
            occurrence,
        };
        let reopened = TaskStore::in_app_data(temp.clone());
        assert!(change(&reopened, &b, confirm(&first.revision, due), due, model).is_err());
        assert!(change(
            &reopened,
            &b,
            confirm(&edited.revision, due - DAY),
            due,
            model
        )
        .is_err());
        change(
            &reopened,
            &b,
            Action::Skip {
                revision: edited.revision.clone(),
                occurrence: due,
            },
            due,
            model,
        )
        .unwrap();
        assert!(change(&reopened, &b, confirm(&edited.revision, due), due, model).is_err());
        let next = due + DAY;
        change(&reopened, &b, confirm(&edited.revision, next), next, model).unwrap();
        assert!(change(&store, &b, confirm(&edited.revision, next), next, model).is_err());
        change(
            &store,
            &b,
            Action::Disable {
                revision: edited.revision,
            },
            next,
            model,
        )
        .unwrap();
        assert!(change(&store, &b, Action::Read, next, model)
            .unwrap()
            .is_none());
        assert_eq!(
            store
                .open()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM tasks WHERE status='completed'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        std::fs::remove_dir_all(temp).unwrap();
    }
}
