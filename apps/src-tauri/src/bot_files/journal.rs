use super::{Call, Service};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::Path,
};
use tauri::AppHandle;

pub(super) fn journal(
    app: &AppHandle,
    bot: &str,
    token: &str,
    call: &Call,
    status: &str,
) -> Result<(), String> {
    let file = Service::file(app)?.with_file_name("bot-tool-journal.jsonl");
    fs::create_dir_all(file.parent().ok_or("Папка журнала недоступна.")?)
        .map_err(|_| "Папка журнала недоступна.")?;
    if fs::metadata(&file).is_ok_and(|m| m.len() > 4 * 1024 * 1024) {
        return Err("Журнал действий переполнен; сохраните его копию перед продолжением.".into());
    }
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .map_err(|_| "Не удалось открыть журнал действий.")?;
    writeln!(
        log,
        "{}",
        json!({"bot":bot,"call":token,"operation":call.name(),"path":call.path(),"status":status})
    )
    .and_then(|_| log.sync_data())
    .map_err(|_| "Не удалось сохранить журнал действий.".into())
}
pub(super) fn logged(
    app: &AppHandle,
    bot: &str,
    token: &str,
    call: &Call,
    action: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    journal(app, bot, token, call, "started")?;
    let result = action();
    if journal(
        app,
        bot,
        token,
        call,
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    )
    .is_err()
    {
        return Err(
            "Исход операции не удалось записать в журнал. Не повторяйте её без проверки файла."
                .into(),
        );
    }
    result
}
pub(super) fn recent_tool_usage(file: &Path, bot: &str) -> HashMap<String, usize> {
    let mut usage = HashMap::new();
    let Ok(mut log) = fs::File::open(file) else {
        return usage;
    };
    let Ok(length) = log.metadata().map(|m| m.len()) else {
        return usage;
    };
    let start = length.saturating_sub(256 * 1024);
    if log.seek(SeekFrom::Start(start)).is_err() {
        return usage;
    }
    let mut tail = BufReader::new(log.take(length - start));
    if start > 0 && tail.skip_until(b'\n').is_err() {
        return usage;
    }
    for line in tail.lines().map_while(Result::ok) {
        let Ok(row) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if row["bot"] != bot {
            continue;
        }
        let Some(path) = row["path"].as_str() else {
            continue;
        };
        match (row["operation"].as_str(), row["status"].as_str()) {
            (Some("run_text_tool"), Some("completed")) => {
                *usage.entry(path.to_owned()).or_default() += 1
            }
            (Some("edit_file" | "write_file"), Some("completed")) => {
                usage.remove(path);
            }
            _ => {}
        }
    }
    usage
}
