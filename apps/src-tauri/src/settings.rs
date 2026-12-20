use crate::storage::write_app_json;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

pub(super) struct AppState {
    pub(crate) notes_root: Mutex<PathBuf>,
    pub(crate) memory: crate::memory::Store,
    pending_notes_root: Mutex<Option<PathBuf>>,
}

fn notes_settings_file(app: &tauri::AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("notes-root.json"))
}

#[tauri::command]
pub(super) fn get_notes_root(state: State<'_, AppState>) -> Result<PathBuf, String> {
    notes_root(&state)
}

#[tauri::command]
pub(super) async fn pick_notes_root(app: tauri::AppHandle) -> Result<Option<PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = app
            .dialog()
            .file()
            .set_title("Папка для заметок")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        let path = folder
            .into_path()
            .map_err(|error| error.to_string())?
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !path.is_dir() {
            return Err("Нужна существующая папка.".into());
        }
        if crate::library::in_memory_folder(&path) {
            return Err("Выберите папку заметок вне каталога памяти.".into());
        }
        let state = app.state::<AppState>();
        *state
            .pending_notes_root
            .lock()
            .map_err(|_| "Хранилище недоступно")? = Some(path.clone());
        Ok(Some(path))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) fn set_notes_root(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: PathBuf,
) -> Result<(), String> {
    let mut pending = state
        .pending_notes_root
        .lock()
        .map_err(|_| "Хранилище недоступно")?;
    if pending.as_ref() != Some(&path)
        || !path.is_dir()
        || crate::library::in_memory_folder(&path)
        || path.canonicalize().ok().as_ref() != Some(&path)
    {
        return Err("Выберите папку заново.".into());
    }
    let mut root = state
        .notes_root
        .lock()
        .map_err(|_| "Хранилище недоступно")?;
    write_notes_root(
        &notes_settings_file(&app).map_err(|error| error.to_string())?,
        &path,
    )
    .map_err(|error| error.to_string())?;
    *root = path;
    *pending = None;
    Ok(())
}

pub(crate) fn write_notes_root(file: &Path, root: &Path) -> std::io::Result<()> {
    write_app_json(file, root)
}

pub(crate) fn stored_notes_root(file: &Path) -> Option<PathBuf> {
    let root: PathBuf = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    root.is_absolute().then_some(root)
}

pub(crate) fn notes_root(state: &State<'_, AppState>) -> Result<PathBuf, String> {
    state
        .notes_root
        .lock()
        .map(|value| value.clone())
        .map_err(|_| "Хранилище недоступно".into())
}

pub(crate) fn default_library(documents: &Path) -> io::Result<PathBuf> {
    // Older installations can use the default directory without a saved preference.
    let previous = documents.join("My Simple AI").join("notes");
    if previous.try_exists()? {
        return Ok(previous);
    }
    Ok(documents.join("Simple Harness").join("notes"))
}

pub(super) fn initialize(app: &tauri::AppHandle) -> tauri::Result<AppState> {
    let root = if let Some(saved) = stored_notes_root(&notes_settings_file(app)?) {
        saved
    } else if app.config().identifier.starts_with("ai.mysimple.desktop.") {
        let preview = app.path().app_data_dir()?.join("preview-notes");
        fs::create_dir_all(&preview)?;
        preview
    } else {
        let documents = app
            .path()
            .document_dir()
            .or_else(|_| app.path().home_dir().map(|home| home.join("Documents")))?;
        let default = default_library(&documents)?;
        fs::create_dir_all(&default)?;
        default
    };
    Ok(AppState {
        notes_root: Mutex::new(root),
        memory: crate::memory::Store::new(
            app.path().app_data_dir()?.join("memory-root.json"),
            app.path().app_local_data_dir()?.join("memories"),
        ),
        pending_notes_root: Mutex::new(None),
    })
}
