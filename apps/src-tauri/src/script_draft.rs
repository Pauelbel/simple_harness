// Main-window editor only. Draft data never enters the model tool registry.
use crate::task_store::{ChatBinding, TaskStore};
use rusqlite::params;

const READ: &str = "SELECT coalesce(d.body,'') FROM registered_chats c
    LEFT JOIN bot_script_drafts d USING(bot_id) WHERE c.bot_id=?1 AND c.chat_id=?2";
const SAVE: &str = "INSERT INTO bot_script_drafts(bot_id,body)
    SELECT bot_id,?3 FROM registered_chats WHERE bot_id=?1 AND chat_id=?2
    ON CONFLICT(bot_id) DO UPDATE SET body=excluded.body";

#[tauri::command]
pub fn chat_read_script_draft(
    store: tauri::State<'_, TaskStore>,
    binding: ChatBinding,
) -> Result<String, String> {
    let db = store.open().map_err(|_| "Хранилище недоступно.")?;
    db.query_row(READ, params![binding.bot_id, binding.chat_id], |r| {
        r.get(0)
    })
        .map_err(|_| "Черновик этого бота недоступен.".into())
}

#[tauri::command]
pub fn chat_save_script_draft(
    store: tauri::State<'_, TaskStore>,
    binding: ChatBinding,
    body: String,
) -> Result<(), String> {
    if body.len() > 16384 || body.contains('\0') {
        return Err("Нужен текст до 16 КиБ без нулевого символа.".into());
    }
    let db = store.open().map_err(|_| "Хранилище недоступно.")?;
    match db.execute(SAVE, params![binding.bot_id, binding.chat_id, body]) {
        Ok(1) => Ok(()),
        _ => Err("Не удалось сохранить черновик выбранного бота.".into()),
    }
}
