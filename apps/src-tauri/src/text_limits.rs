use crate::task_store::{ChatBinding, TaskStore};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    steps: Option<u32>,
    attempts: Option<u32>,
    seconds: Option<u32>,
}

#[tauri::command]
pub fn chat_text_limits(
    store: tauri::State<'_, TaskStore>,
    binding: ChatBinding,
    save: Option<Limits>,
) -> Result<Limits, String> {
    store
        .memory_path(&binding)
        .map_err(|_| "Неизвестный бот.")?;
    let db = store.open().map_err(|_| "Лимиты недоступны.")?;
    if let Some(limits) = save {
        db.execute("INSERT INTO bot_text_limits(bot,steps,attempts,seconds) VALUES(?,?,?,?) ON CONFLICT(bot) DO UPDATE SET steps=excluded.steps,attempts=excluded.attempts,seconds=excluded.seconds",
            params![binding.bot_id,limits.steps,limits.attempts,limits.seconds]).map_err(|_|"Проверьте диапазоны лимитов.")?;
        return Ok(limits);
    }
    db.query_row(
        "SELECT steps,attempts,seconds FROM bot_text_limits WHERE bot=?",
        [binding.bot_id],
        |r| {
            Ok(Limits {
                steps: r.get(0)?,
                attempts: r.get(1)?,
                seconds: r.get(2)?,
            })
        },
    )
    .optional()
    .map(|row| row.unwrap_or_default())
    .map_err(|_| "Лимиты недоступны.".into())
}
