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
    check_contract: Option<bool>,
) -> Result<String, String> {
    let db = store.open().map_err(|_| "Хранилище недоступно.")?;
    read_draft(&db, &binding, check_contract.unwrap_or(false))
}

pub(crate) fn read_draft(
    db: &rusqlite::Connection,
    binding: &ChatBinding,
    check_contract: bool,
) -> Result<String, String> {
    let body: String = db
        .query_row(READ, params![binding.bot_id, binding.chat_id], |r| r.get(0))
        .map_err(|_| "Черновик этого бота недоступен.")?;
    if check_contract {
        validate(&body)?;
    }
    Ok(body)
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

fn validate(body: &str) -> Result<(), &'static str> {
    use regex::Regex;
    use serde_json::Value;
    use std::collections::HashSet;
    if body.len() > 16384 || body.contains('\0') {
        return Err("Недопустимый текст черновика.");
    }
    let header = body
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("# script-contract: "))
        .ok_or("Нет декларации в первой строке.")?;
    let data: Value = serde_json::from_str(header).map_err(|_| "Некорректный JSON декларации.")?;
    let fields = data.as_object().ok_or("Ожидался объект декларации.")?;
    if fields.len() != 6 || data["version"].as_f64() != Some(1.0) {
        return Err("Некорректные поля или версия декларации.");
    }
    let number = "(?:0|[1-9][0-9]*)";
    let id = format!("(?:{number}|[0-9]*[A-Za-z-][0-9A-Za-z-]*)");
    let semver=Regex::new(&format!(r"^{number}\.{number}\.{number}(?:-{id}(?:\.{id})*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$")).unwrap();
    if !data["script_version"]
        .as_str()
        .is_some_and(|s| semver.is_match(s))
    {
        return Err("Некорректная script_version.");
    }
    for key in ["input_schema", "output_schema"] {
        let schema = &data[key];
        if !schema.as_object().is_some_and(|o| o.len() == 1)
            || !matches!(
                schema["type"].as_str(),
                Some("object" | "array" | "string" | "integer" | "number" | "boolean" | "null")
            )
        {
            return Err("Некорректная схема декларации.");
        }
    }
    let deps = data["dependencies"]
        .as_object()
        .ok_or("Некорректные dependencies.")?;
    let name_pattern = Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9])?$").unwrap();
    let separators = Regex::new("[-_.]+").unwrap();
    let pin = Regex::new(r"^[0-9]+(?:\.[0-9]+)*$").unwrap();
    let mut names = HashSet::new();
    for (name, version) in deps {
        if !name_pattern.is_match(name)
            || !version.as_str().is_some_and(|s| pin.is_match(s))
            || !names.insert(separators.replace_all(name, "-").to_ascii_lowercase())
        {
            return Err("Некорректные dependencies.");
        }
    }
    if !data["permissions"].as_array().is_some_and(Vec::is_empty) {
        return Err("Требуется пустой список permissions.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_read_uses_current_bound_text() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE registered_chats(bot_id TEXT,chat_id TEXT); CREATE TABLE bot_script_drafts(bot_id TEXT PRIMARY KEY,body TEXT); INSERT INTO registered_chats VALUES('a','1'),('b','2');").unwrap();
        let binding = ChatBinding {
            bot_id: "a".into(),
            chat_id: "1".into(),
        };
        let source = r#"# script-contract: {"version":1,"script_version":"1.0.2-rc.1","input_schema":{"type":"string"},"output_schema":{"type":"null"},"permissions":[],"dependencies":{"Demo":"1.0"}}
raise RuntimeError()"#;
        db.execute(SAVE, params!["a", "1", source]).unwrap();
        assert_eq!(read_draft(&db, &binding, true).unwrap(), source);
        assert!(read_draft(
            &db,
            &ChatBinding {
                bot_id: "a".into(),
                chat_id: "2".into()
            },
            true
        )
        .is_err());
        for bad in [
            format!("\n{source}"),
            source.replace("1.0.2", "01.0.2"),
            source.replace("[]", "[\"read\"]"),
            source.replace("string", "unknown"),
            source.replace("\"1.0\"", "\"*\""),
            source.replace("\"version\":1", "\"extra\":1,\"version\":1"),
        ] {
            db.execute(SAVE, params!["a", "1", bad]).unwrap();
            assert!(read_draft(&db, &binding, true).is_err());
            assert_eq!(read_draft(&db, &binding, false).unwrap(), bad);
        }
    }
}
