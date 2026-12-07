use crate::{
    library::{is_markdown, read_preview, reserved_folder, scan_library, Library, NoteSummary},
    settings::{notes_root, AppState},
};
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};
use tauri::State;

fn library_relative(path: &Path) -> bool {
    path.components().all(|part| {
        matches!(part, Component::Normal(name) if !reserved_folder(name)
        && !(cfg!(windows) && name.as_encoded_bytes().contains(&b':')))
    })
}

fn inside_library(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(library_relative)
}

fn safe_note_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative_path = Path::new(relative);
    if !library_relative(relative_path) || !is_markdown(relative_path) {
        return Err("Недопустимый путь заметки".into());
    }
    Ok(root.join(relative_path))
}

fn checked_existing_note(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let path = safe_note_path(&root, relative)?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !inside_library(&root, &path) || !is_markdown(&path) || !path.is_file() {
        return Err("Путь заметки выходит за пределы библиотеки".into());
    }
    Ok(path)
}

fn valid_entry_name(title: &str) -> Result<&str, String> {
    let title = title.trim();
    let reserved = title
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if title.is_empty()
        || title.chars().count() > 80
        || title.ends_with('.')
        || title
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        || matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            reserved.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
    {
        return Err("Введите допустимое имя до 80 символов".into());
    }
    Ok(title)
}

fn checked_folder(root: &Path, folder: &str) -> Result<PathBuf, String> {
    if !folder.is_empty()
        && (!library_relative(Path::new(folder))
            || cfg!(windows) && folder.contains('\\')
            || folder
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == ".."))
    {
        return Err("Недопустимый путь папки".into());
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let directory = root
        .join(folder)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !inside_library(&root, &directory) || !directory.is_dir() {
        return Err("Папка недоступна в библиотеке заметок".into());
    }
    Ok(directory)
}

fn library_path(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    }
}

#[tauri::command]
pub(super) fn create_folder(
    title: String,
    folder: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let title = valid_entry_name(&title)?;
    if title.eq_ignore_ascii_case(".trash") {
        return Err("Имя .trash зарезервировано для корзины".into());
    }
    if title.eq_ignore_ascii_case(".assets") {
        return Err("Папка .assets предназначена для вложений".into());
    }
    if title.eq_ignore_ascii_case(".git") {
        return Err("Имя .git зарезервировано для служебной папки Git".into());
    }
    let directory = checked_folder(&notes_root(&state)?, &folder)?;
    fs::create_dir(directory.join(title)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            "Папка с таким именем уже существует".into()
        } else {
            error.to_string()
        }
    })?;
    Ok(library_path(&folder, title))
}

#[tauri::command]
pub(super) fn move_folder(
    path: String,
    parent: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let root = notes_root(&state)?;
    if path.is_empty() {
        return Err("Корневую папку переместить нельзя".into());
    }
    let source = checked_folder(&root, &path)?;
    let destination_parent = checked_folder(&root, &parent)?;
    let canonical_root = checked_folder(&root, "")?;
    if source != canonical_root.join(&path) || destination_parent != canonical_root.join(&parent) {
        return Err("Нельзя перемещать папки через символические ссылки".into());
    }
    if destination_parent.starts_with(&source) {
        return Err("Нельзя перенести папку внутрь самой себя".into());
    }
    let name = path.rsplit('/').next().unwrap_or_default();
    let destination = destination_parent.join(name);
    if destination != source {
        match fs::symlink_metadata(&destination) {
            Ok(_) => return Err("Папка с таким именем уже существует".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        fs::rename(&source, &destination).map_err(|error| error.to_string())?;
    }
    Ok(library_path(&parent, name))
}

fn absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err("Запись с таким именем уже существует".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn local_folder(root: &Path, path: &str) -> Result<PathBuf, String> {
    if path.is_empty() {
        return Err("Корневую папку изменить нельзя".into());
    }
    let source = checked_folder(root, path)?;
    if source != checked_folder(root, "")?.join(path) {
        return Err("Нельзя изменять папки через ссылки".into());
    }
    Ok(source)
}

fn rename_folder_at(root: &Path, path: &str, title: &str) -> Result<String, String> {
    let source = local_folder(root, path)?;
    let title = valid_entry_name(title)?;
    if reserved_folder(title.as_ref()) {
        return Err("Это имя зарезервировано".into());
    }
    let destination = source.with_file_name(title);
    if destination != source {
        absent(&destination)?;
        fs::rename(&source, &destination).map_err(|error| error.to_string())?;
    }
    Ok(library_path(
        path.rsplit_once('/').map_or("", |(parent, _)| parent),
        title,
    ))
}

fn trash_folder_at(root: &Path, path: &str) -> Result<(), String> {
    let source = local_folder(root, path)?;
    let trash = checked_folder(root, "")?.join(".trash");
    if let Err(error) = fs::create_dir(&trash) {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error.to_string());
        }
    }
    if !fs::symlink_metadata(&trash)
        .map_err(|error| error.to_string())?
        .file_type()
        .is_dir()
        || trash.canonicalize().map_err(|error| error.to_string())? != trash
    {
        return Err("Корзина заметок недоступна".into());
    }
    let entry = tempfile::Builder::new()
        .prefix("folder-")
        .tempdir_in(trash)
        .map_err(|error| error.to_string())?;
    let destination = entry
        .path()
        .join(source.file_name().ok_or("Недопустимый путь папки")?);
    fs::rename(source, destination).map_err(|error| error.to_string())?;
    let _ = entry.keep();
    Ok(())
}

fn rename_note_at(root: &Path, path: &str, title: &str) -> Result<(NoteSummary, String), String> {
    let title = valid_entry_name(title)?;
    let root = checked_folder(root, "")?;
    let source = checked_existing_note(&root, path)?;
    if source != safe_note_path(&root, path)? {
        return Err("Нельзя изменять заметки через ссылки".into());
    }
    if fs::metadata(&source)
        .map_err(|error| error.to_string())?
        .len()
        > 16 * 1024 * 1024
    {
        return Err("Заметка превышает ограничение 16 МБ".into());
    }
    let filename = format!("{title}.md");
    let destination = source.with_file_name(&filename);
    let mut content = fs::read_to_string(&source).map_err(|error| error.to_string())?;
    let mut start = 0;
    for line in content.split_inclusive('\n') {
        if line.starts_with("# ") {
            let end = start + line.trim_end_matches(['\r', '\n']).len();
            content.replace_range(start + 2..end, title);
            break;
        }
        start += line.len();
    }
    let (_, excerpt) = read_preview(&source).unwrap_or_default();
    let mut temporary =
        tempfile::NamedTempFile::new_in(source.parent().ok_or("Недопустимый путь")?)
            .map_err(|error| error.to_string())?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    if destination == source {
        temporary
            .persist(&destination)
            .map_err(|error| error.to_string())?;
    } else {
        absent(&destination)?;
        temporary
            .persist_noclobber(&destination)
            .map_err(|error| error.to_string())?;
        if let Err(error) = fs::remove_file(&source) {
            let _ = fs::remove_file(&destination);
            return Err(error.to_string());
        }
    }
    let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    Ok((
        NoteSummary {
            path: library_path(parent, &filename),
            title: title.into(),
            excerpt,
        },
        content,
    ))
}

#[tauri::command]
pub(super) fn rename_note(
    path: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<(NoteSummary, String), String> {
    rename_note_at(&notes_root(&state)?, &path, &title)
}
#[tauri::command]
pub(super) fn rename_folder(
    path: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    rename_folder_at(&notes_root(&state)?, &path, &title)
}
#[tauri::command]
pub(super) fn trash_folder(path: String, state: State<'_, AppState>) -> Result<(), String> {
    trash_folder_at(&notes_root(&state)?, &path)
}

#[tauri::command]
pub(super) fn create_note(
    title: String,
    folder: String,
    state: State<'_, AppState>,
) -> Result<NoteSummary, String> {
    let title = valid_entry_name(&title)?;
    let directory = checked_folder(&notes_root(&state)?, &folder)?;
    let filename = format!("{title}.md");
    let content = format!("# {title}\n");
    let mut temporary =
        tempfile::NamedTempFile::new_in(&directory).map_err(|error| error.to_string())?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    temporary
        .persist_noclobber(directory.join(&filename))
        .map_err(|error| {
            if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                "Заметка с таким именем уже существует".into()
            } else {
                error.error.to_string()
            }
        })?;
    Ok(NoteSummary {
        path: library_path(&folder, &filename),
        title: title.into(),
        excerpt: String::new(),
    })
}

#[tauri::command]
pub(super) async fn list_library(state: State<'_, AppState>) -> Result<Library, String> {
    let root = notes_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || scan_library(&root))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) fn read_note(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let root = notes_root(&state)?;
    fs::read_to_string(checked_existing_note(&root, &path)?).map_err(|error| error.to_string())
}

#[tauri::command]
pub(super) fn delete_note(path: String, state: State<'_, AppState>) -> Result<(), String> {
    delete_note_file(&notes_root(&state)?, &path)
}

fn delete_note_file(root: &Path, relative: &str) -> Result<(), String> {
    let path = safe_note_path(root, relative)?;
    checked_existing_note(root, relative)?;
    if !fs::symlink_metadata(&path)
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("Путь не указывает на файл заметки".into());
    }
    fs::remove_file(path).map_err(|error| error.to_string())
}

#[tauri::command]
pub(super) fn save_note(
    path: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if content.len() > 16 * 1024 * 1024 {
        return Err("Заметка превышает ограничение 16 МБ".into());
    }
    let root = notes_root(&state)?;
    let destination = safe_note_path(&root, &path)?;
    if let Some(parent) = destination.parent() {
        let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
        let mut existing = parent;
        while !existing.exists() {
            existing = existing.parent().ok_or("Недопустимый путь заметки")?;
        }
        let canonical_existing = existing.canonicalize().map_err(|error| error.to_string())?;
        if !inside_library(&canonical_root, &canonical_existing) {
            return Err("Путь заметки выходит за пределы библиотеки".into());
        }
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let canonical_parent = parent.canonicalize().map_err(|error| error.to_string())?;
        if !inside_library(&canonical_root, &canonical_parent) {
            return Err("Путь заметки выходит за пределы библиотеки".into());
        }
    }
    let parent = destination.parent().ok_or("Недопустимый путь заметки")?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    temporary
        .persist(destination)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/native-notes.rs"]
mod tests;
