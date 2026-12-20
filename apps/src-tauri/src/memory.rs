//! Memory lives in a dedicated folder. Only two documents per scope are exposed to the UI.
use crate::{
    library::{reserved_folder, MEMORY_FOLDER},
    settings::AppState,
    storage::write_app_json,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

const FAILED: &str = "Не удалось открыть память. Проверьте раздел «Память → Папка памяти».";
const CHANGED: &str = "Память изменилась. Обновите раздел и повторите правку.";
const SELECT: &str = "Выберите папку памяти заново.";
type Result<T> = std::result::Result<T, String>;

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(super) enum Target {
    User,
    Memory,
}

impl Target {
    fn file(self) -> &'static str {
        match self {
            Self::User => "USER.md",
            Self::Memory => "MEMORY.md",
        }
    }

    fn validate(self, content: &str) -> Result<()> {
        let limit = match self {
            Self::User => 1375,
            Self::Memory => 2200,
        };
        if content.chars().count() > limit {
            return Err("В памяти недостаточно места. Сократите запись.".into());
        }
        Ok(())
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Preferences {
    custom: Option<PathBuf>,
    imported: bool,
}

#[derive(Serialize)]
pub(super) struct Root {
    path: PathBuf,
    custom: bool,
}

impl Root {
    fn new(notes: &Path, custom: Option<PathBuf>) -> Self {
        Self {
            custom: custom.is_some(),
            path: custom.unwrap_or_else(|| notes.join(MEMORY_FOLDER)),
        }
    }

    fn validate(&self) -> Result<()> {
        let parent = self.path.parent().ok_or(SELECT)?;
        if !self.path.is_absolute()
            || !self
                .path
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case(MEMORY_FOLDER))
            || parent.components().any(|part| {
                matches!(part, Component::ParentDir) || reserved_folder(part.as_os_str())
            })
            || !directory(parent, false)?
            || self.custom && parent.canonicalize().map_err(|_| SELECT)? != parent
        {
            return Err(SELECT.into());
        }
        Ok(())
    }
}

pub(crate) struct Store {
    preferences: PathBuf,
    legacy: PathBuf,
    picked: Mutex<Option<PathBuf>>,
}

// Reject symlinks, Windows junctions and other reparse points, even when broken.
fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(FAILED.into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(SELECT.into());
        }
    }
    if meta.is_symlink() {
        return Err(SELECT.into());
    }
    Ok(Some(meta))
}

fn directory(path: &Path, create: bool) -> Result<bool> {
    match metadata(path)? {
        Some(meta) if meta.is_dir() => Ok(true),
        Some(_) => Err(FAILED.into()),
        None if !create => Ok(false),
        None => {
            fs::create_dir(path).map_err(|_| FAILED)?;
            directory(path, false)
        }
    }
}

fn session_id(id: &str) -> Result<&str> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
        || matches!(id, "con" | "prn" | "aux" | "nul")
        || (id.len() == 4
            && (id.starts_with("com") || id.starts_with("lpt"))
            && id.as_bytes()[3].is_ascii_digit())
    {
        return Err("Неизвестный сеанс памяти.".into());
    }
    Ok(id)
}

fn read(file: &Path) -> Result<Option<String>> {
    let Some(info) = metadata(file)? else {
        return Ok(None);
    };
    if !info.is_file() || info.len() > 65536 {
        return Err("Ожидается текстовый файл памяти до 64 КБ.".into());
    }
    let mut body = String::new();
    fs::File::open(file)
        .and_then(|f| f.take(65537).read_to_string(&mut body))
        .map_err(|_| FAILED)?;
    if body.len() > 65536 {
        return Err(FAILED.into());
    }
    Ok(Some(body.replace("\r\n", "\n").replace("\n§\n", "\n\n")))
}

fn save(file: &Path, previous: Option<&str>, content: &str) -> Result<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(file.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
    temp.write_all(content.as_bytes()).map_err(|_| FAILED)?;
    temp.as_file().sync_all().map_err(|_| FAILED)?;
    let disk = read(file)?;
    if disk.as_deref().unwrap_or_default() != previous.unwrap_or_default() {
        return Err(CHANGED.into());
    }
    if previous.is_none() || disk.is_none() {
        temp.persist_noclobber(file).map_err(|_| CHANGED)?;
    } else {
        temp.persist(file).map_err(|_| FAILED)?;
    }
    Ok(())
}

impl Store {
    pub(crate) fn new(preferences: PathBuf, legacy: PathBuf) -> Self {
        Self {
            preferences,
            legacy,
            picked: Mutex::new(None),
        }
    }

    fn preferences(&self) -> Result<Preferences> {
        match metadata(&self.preferences)? {
            None => Ok(Preferences::default()),
            Some(info) if info.is_file() && info.len() <= 65536 => {
                let raw = fs::read(&self.preferences).map_err(|_| FAILED)?;
                serde_json::from_slice(&raw).map_err(|_| FAILED.into())
            }
            Some(_) => Err(FAILED.into()),
        }
    }

    fn pick(&self, selected: &Path) -> Result<PathBuf> {
        if !directory(selected, false)? {
            return Err(SELECT.into());
        }
        let mut path = selected.canonicalize().map_err(|_| SELECT)?;
        if !path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case(MEMORY_FOLDER))
        {
            path.push(MEMORY_FOLDER);
        }
        Root {
            path: path.clone(),
            custom: true,
        }
        .validate()?;
        directory(&path, false)?;
        *self.picked.lock().map_err(|_| FAILED)? = Some(path.clone());
        Ok(path)
    }

    fn set(&self, notes: &Path, path: Option<PathBuf>) -> Result<Root> {
        let picked = self.picked.lock().map_err(|_| FAILED)?.take();
        if path.is_some() && picked != path {
            return Err(SELECT.into());
        }
        let root = Root::new(notes, path.clone());
        root.validate()?;
        directory(&root.path, true)?;
        // Changing a folder never transfers facts from another location.
        write_app_json(
            &self.preferences,
            &Preferences {
                custom: path,
                imported: true,
            },
        )
        .map_err(|_| FAILED)?;
        Ok(root)
    }

    fn root(&self, notes: &Path) -> Result<Root> {
        Ok(Root::new(notes, self.preferences()?.custom))
    }

    fn document(
        &self,
        notes: &Path,
        expected: Option<&Path>,
        session: Option<&str>,
        target: Target,
        writing: bool,
    ) -> Result<PathBuf> {
        let mut prefs = self.preferences()?;
        let root = Root::new(notes, prefs.custom.clone());
        if expected.is_some_and(|value| value != root.path) {
            return Err(CHANGED.into());
        }
        root.validate()?;
        let mut path = root.path;
        let id = session.map(session_id).transpose()?;
        let import = !prefs.imported && !root.custom && directory(&self.legacy, false)?;
        if !directory(&path, !root.custom && (writing || import))? && root.custom {
            return Err(SELECT.into());
        }
        if import {
            for section in [Target::User, Target::Memory] {
                let destination = path.join(section.file());
                if metadata(&destination)?.is_none() {
                    if let Some(old) = read(&self.legacy.join(section.file()))? {
                        save(&destination, None, &old)?;
                    }
                }
            }
            prefs.imported = true;
            write_app_json(&self.preferences, &prefs).map_err(|_| FAILED)?;
        }
        if let Some(id) = id {
            for name in ["sessions", id] {
                path.push(name);
                directory(&path, writing)?;
            }
        }
        Ok(path.join(target.file()))
    }
}

#[tauri::command]
pub(super) fn get_memory_root(state: State<'_, AppState>) -> Result<Root> {
    let notes = state.notes_root.lock().map_err(|_| FAILED)?;
    state.memory.root(&notes)
}

#[tauri::command]
pub(super) async fn pick_memory_root(app: tauri::AppHandle) -> Result<Option<PathBuf>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        *state.memory.picked.lock().map_err(|_| FAILED)? = None;
        let Some(folder) = app
            .dialog()
            .file()
            .set_title("Папка для памяти")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        state
            .memory
            .pick(&folder.into_path().map_err(|_| SELECT)?)
            .map(Some)
    })
    .await
    .map_err(|_| FAILED)?
}

#[tauri::command]
pub(super) fn set_memory_root(state: State<'_, AppState>, path: Option<PathBuf>) -> Result<Root> {
    let notes = state.notes_root.lock().map_err(|_| FAILED)?;
    state.memory.set(&notes, path)
}

#[tauri::command]
pub(super) fn read_memory(
    state: State<'_, AppState>,
    target: Target,
    session: Option<String>,
    root: Option<PathBuf>,
) -> Result<String> {
    let notes = state.notes_root.lock().map_err(|_| FAILED)?;
    let path = state
        .memory
        .document(&notes, root.as_deref(), session.as_deref(), target, false)?;
    Ok(read(&path)?.unwrap_or_default())
}

#[tauri::command]
pub(super) fn write_memory(
    state: State<'_, AppState>,
    target: Target,
    previous: String,
    content: String,
    session: Option<String>,
    root: Option<PathBuf>,
) -> Result<()> {
    target.validate(&content)?;
    let notes = state.notes_root.lock().map_err(|_| FAILED)?;
    let path = state.memory.document(
        &notes,
        root.as_deref(),
        session.as_deref(),
        target,
        previous.is_empty(),
    )?;
    save(&path, Some(&previous), &content)
}

#[cfg(test)]
#[path = "../../../tests/native-memory.rs"]
mod tests;
