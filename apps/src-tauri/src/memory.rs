//! Per-profile memory documents. Only the two named files are accessible over IPC.
use std::{
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::Mutex,
};
use tauri::{AppHandle, Manager};

static WRITES: Mutex<()> = Mutex::new(());
const FAILED: &str = "Не удалось открыть память приложения.";

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    User,
    Memory,
}

impl Target {
    fn path(&self, app: &AppHandle) -> Result<PathBuf, String> {
        let file = match self {
            Self::User => "USER.md",
            Self::Memory => "MEMORY.md",
        };
        Ok(app
            .path()
            .app_local_data_dir()
            .map_err(|_| FAILED)?
            .join("memories")
            .join(file))
    }
    fn limit(&self) -> usize {
        match self {
            Self::User => 1375,
            Self::Memory => 2200,
        }
    }
}

fn read(file: &std::path::Path) -> Result<String, String> {
    match fs::read_to_string(file) {
        Ok(body) => Ok(body),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(_) => Err(FAILED.into()),
    }
}

#[tauri::command]
pub fn read_memory(app: AppHandle, target: Target) -> Result<String, String> {
    read(&target.path(&app)?)
}

#[tauri::command]
pub fn write_memory(
    app: AppHandle,
    target: Target,
    previous: String,
    content: String,
) -> Result<(), String> {
    let _lock = WRITES.lock().map_err(|_| FAILED)?;
    let path = target.path(&app)?;
    if read(&path)? != previous {
        return Err("Записи изменились. Откройте память заново и повторите правку.".into());
    }
    if content.chars().count() > target.limit() {
        return Err("В памяти недостаточно места. Сократите запись.".into());
    }
    let dir = path.parent().ok_or(FAILED)?;
    fs::create_dir_all(dir).map_err(|_| FAILED)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| FAILED)?;
    temp.write_all(content.as_bytes()).map_err(|_| FAILED)?;
    temp.persist(&path).map_err(|_| FAILED)?;
    Ok(())
}
