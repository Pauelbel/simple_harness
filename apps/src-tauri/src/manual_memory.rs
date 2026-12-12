use crate::task_store::{ChatBinding, TaskStore};
use regex::Regex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[path = "memory_embeddings.rs"]
pub(crate) mod embeddings;

#[path = "memory_extraction.rs"]
pub(crate) mod extraction;

#[path = "memory_delivery.rs"]
pub(crate) mod delivery;

static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)password|passphrase|api[ _-]?key|secret|access[ _-]?token|bearer\s|seed phrase|private key|cvv|credit card|account number|парол|токен|секрет|номер\s+(карт|сч[её]т)|паспорт|-----BEGIN |sk-[\w-]{8,}|gh[pousr]_[\w]{12,}|github_pat_|eyJ[\w=-]{10,}\.[\w=-]{10,}|(\d[ -]?){12,19}|[\w.%+-]+@[\w.-]+\.[\pL]{2,}|https?://[^/\s]+:[^/\s]+@|https?://\S+[?#]").unwrap()
});

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Operation {
    Search { query: String },
    Add { text: String },
    Edit { id: String, text: String },
    Delete { id: String },
}

#[derive(Serialize)]
pub struct Entry {
    id: String,
    text: String,
    chat: String,
    origin: Option<String>,
}

pub(crate) fn checked(text: &str) -> Result<(&str, String), &'static str> {
    let text = text.trim();
    if text.is_empty() || text.len() > 12000 || SENSITIVE.is_match(text) {
        return Err("Введите короткую запись без секретов и персональных данных.");
    }
    let key = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    Ok((text, key))
}

#[tauri::command]
pub fn chat_manual_bot_memory(
    store: tauri::State<'_, TaskStore>,
    binding: ChatBinding,
    operation: Operation,
) -> Result<Vec<Entry>, String> {
    operate(&store, &binding, operation)
}

fn operate(
    store: &TaskStore,
    binding: &ChatBinding,
    operation: Operation,
) -> Result<Vec<Entry>, String> {
    let path = store
        .memory_path(binding)
        .map_err(|_| "Привязка чата недоступна.")?;
    let failed = |_| "Не удалось выполнить операцию с памятью.";
    let mut db = Connection::open(path).map_err(failed)?;
    db.execute_batch(include_str!("manual_memory.sql"))
        .map_err(failed)?;
    match operation {
        Operation::Add { text } => {
            let (text, key) = checked(&text)?;
            let tx = db.transaction().map_err(failed)?;
            let id = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO facts(id,text,key,chat) VALUES(?1,?2,?3,?4)",
                params![id, text, key, binding.chat_id],
            )
            .map_err(failed)?;
            extraction::protect(&tx, &id, text).map_err(failed)?;
            tx.commit().map_err(failed)?;
        }
        Operation::Edit { id, text } => {
            let (text, key) = checked(&text)?;
            let tx = db.transaction().map_err(failed)?;
            let old: String = tx
                .query_row("SELECT text FROM facts WHERE id=?1", [&id], |r| r.get(0))
                .map_err(failed)?;
            extraction::protect(&tx, &id, &old).map_err(failed)?;
            let updated = tx
                .execute(
                    "UPDATE facts SET text=?1,key=?2 WHERE id=?3",
                    params![text, key, id],
                )
                .map_err(failed)?;
            if updated != 1 {
                return Err("Запись больше недоступна.".into());
            }
            extraction::protect(&tx, &id, text).map_err(failed)?;
            tx.commit().map_err(failed)?;
        }
        Operation::Delete { id } => {
            let tx = db.transaction().map_err(failed)?;
            let old: String = tx
                .query_row("SELECT text FROM facts WHERE id=?1", [&id], |r| r.get(0))
                .map_err(failed)?;
            extraction::protect(&tx, &id, &old).map_err(failed)?;
            let deleted = tx
                .execute("DELETE FROM facts WHERE id=?1", [&id])
                .map_err(failed)?;
            if deleted != 1 {
                return Err("Запись больше недоступна.".into());
            }
            tx.commit().map_err(failed)?;
        }
        Operation::Search { query } => {
            let query = query.trim();
            if query.len() > 1024 {
                return Err("Сократите запрос.".into());
            }
            let mut stmt = db.prepare(if query.is_empty() {
                "SELECT f.id,f.text,f.chat,(SELECT label FROM memory_origin WHERE id=f.id LIMIT 1) FROM facts f WHERE ?1='' ORDER BY f.rowid DESC"
            } else {
                "SELECT facts.id,facts.text,chat,(SELECT label FROM memory_origin WHERE id=facts.id LIMIT 1) FROM idx JOIN facts ON facts.rowid=idx.rowid WHERE idx MATCH ?1 ORDER BY rank,facts.rowid DESC"
            }).map_err(failed)?;
            let phrase = if query.is_empty() {
                String::new()
            } else {
                format!("\"{}\"", query.replace('"', "\"\""))
            };
            let rows = stmt
                .query_map([phrase], |r| {
                    Ok(Entry {
                        id: r.get(0)?,
                        text: r.get(1)?,
                        chat: r.get(2)?,
                        origin: r.get(3)?,
                    })
                })
                .map_err(failed)?;
            return Ok(rows.collect::<rusqlite::Result<_>>().map_err(failed)?);
        }
    }
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "../../../tests/native-manual-memory.rs"]
mod tests;
