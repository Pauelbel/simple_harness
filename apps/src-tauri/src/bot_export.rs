use crate::{
    manual_memory::checked,
    task_store::{ChatBinding, TaskStore},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    name: String,
    title: String,
    description: String,
    memory_enabled: bool,
    context_window: Option<u32>,
    provider_window: Option<u32>,
}

fn allowed(text: &str) -> Option<&str> {
    static PRIVATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?im)(cookie|authorization|token|credential|keyring|vault://|-----begin|\$env:|\$\{|%[a-z_]+%|^\s*(?:export\s+)?[A-Z_][A-Z_0-9]*\s*=)").unwrap()
    });
    checked(text)
        .ok()
        .filter(|_| !PRIVATE.is_match(text))
        .map(|(text, _)| text)
}

fn document(
    store: &TaskStore,
    b: &ChatBinding,
    s: &Settings,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let path = store.memory_path(b)?;
    let db = store.open()?;
    let mode: String = db.query_row(
        "SELECT coalesce((SELECT mode FROM dependency_settings WHERE bot_id=?),'confirm')",
        [&b.bot_id],
        |r| r.get(0),
    )?;
    let schedule = db
        .query_row(
            "SELECT minute,message FROM text_schedules WHERE bot=?",
            [&b.bot_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
        .map(|(minute, text)| json!({"minute_utc":minute,"task":allowed(&text)}));
    let mut skills = Vec::new();
    let mut stmt=db.prepare("SELECT v.name,v.description,v.body FROM text_skill_heads h JOIN local_text_skill_versions v ON v.owner=h.owner AND v.id=h.id WHERE h.owner=? AND v.contract=1 ORDER BY h.name")?;
    for row in stmt.query_map([&b.bot_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (name, description, body) = row?;
        if let (Some(name), Some(body)) = (allowed(&name), allowed(&body)) {
            skills.push(json!({"name":name,"description":allowed(&description),"body":body}));
        }
    }
    let mut memory = Vec::new();
    if path.try_exists()? {
        let facts = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut stmt = facts.prepare("SELECT text FROM facts ORDER BY rowid")?;
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            if let Some(text) = allowed(&row?) {
                memory.push(text.to_owned());
            }
        }
    }
    let doc: Value = json!({"format":"simple-harness.bot","version":1,"settings":{
        "name":allowed(&s.name),"title":allowed(&s.title),"description":allowed(&s.description),
        "memory_enabled":s.memory_enabled,"context_window":s.context_window,"provider_window":s.provider_window,
        "dependency_mode":mode,"schedule":schedule},"memory":memory,"local_text_skills":skills});
    Ok(serde_json::to_string_pretty(&doc)?)
}

#[tauri::command]
pub fn chat_preview_bot_export(
    store: tauri::State<'_, TaskStore>,
    binding: ChatBinding,
    settings: Settings,
) -> Result<String, String> {
    document(&store, &binding, &settings)
        .map_err(|_| "Не удалось подготовить экспорт выбранного бота.".into())
}

#[tauri::command]
pub async fn chat_save_bot_export(
    app: AppHandle,
    binding: ChatBinding,
    settings: Settings,
    reviewed: String,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = document(&app.state::<TaskStore>(), &binding, &settings)
            .map_err(|_| "Не удалось подготовить экспорт.")?;
        if data != reviewed {
            return Err("Данные изменились. Откройте предпросмотр заново.".into());
        }
        let Some(file) = app
            .dialog()
            .file()
            .add_filter("JSON", &["json"])
            .set_file_name("bot-export.json")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file.into_path().map_err(|_| "Выберите локальный файл.")?;
        crate::bot_files::write_export_json(&path, data.as_bytes())?;
        Ok(true)
    })
    .await
    .map_err(|_| "Экспорт прерван.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exports_current_owner_content_and_filters_private_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let store = TaskStore::in_app_data(tmp.path().to_owned());
        let register = || {
            store
                .register_new_bot(|| Ok(Some(tmp.path().to_owned())))
                .unwrap()
                .unwrap()
        };
        let a = register();
        let b = register();
        let db = store.open().unwrap();
        for (binding, name) in [(&a, "own"), (&b, "other")] {
            let memory = Connection::open(store.memory_path(binding).unwrap()).unwrap();
            memory
                .execute_batch(include_str!("manual_memory.sql"))
                .unwrap();
            memory
                .execute("INSERT INTO facts VALUES('id',?,'key','chat')", [name])
                .unwrap();
            memory
                .execute(
                    "INSERT INTO facts VALUES('hidden','sk-AAAAAAAAAAAA','hidden','chat')",
                    [],
                )
                .unwrap();
            db.execute(
                "INSERT INTO local_text_skill_versions VALUES(?1,?2,1,?1,'','Reference document')",
                rusqlite::params![name, binding.bot_id],
            )
            .unwrap();
            db.execute(
                "INSERT INTO text_skill_heads VALUES(?1,?2,?2,?2)",
                rusqlite::params![binding.bot_id, name],
            )
            .unwrap();
        }
        let settings = Settings {
            name: "Fixture".into(),
            title: "Cookie: session=data".into(),
            description: "Own instruction".into(),
            context_window: Some(8192),
            provider_window: None,
            memory_enabled: true,
        };
        let raw = document(&store, &a, &settings).unwrap();
        let value: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["memory"], json!(["own"]));
        assert_eq!(value["local_text_skills"][0]["name"], "own");
        assert_eq!(value["settings"]["description"], "Own instruction");
        assert!(value["settings"]["title"].is_null());
        for marker in ["other", "sk-AAAAAAAAAAAA", "session=data"] {
            assert!(!raw.contains(marker));
        }
        assert!(document(
            &store,
            &ChatBinding {
                bot_id: a.bot_id,
                chat_id: b.chat_id
            },
            &settings
        )
        .is_err());
    }
}
