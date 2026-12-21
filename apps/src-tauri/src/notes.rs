use crate::{
    library::{
        checked_library_root, children, hidden_folder, is_link, is_markdown, library_path,
        reserved_folder, scan_library, Library, NoteSummary, MEMORY_FOLDER,
    },
    settings::{notes_root, AppState},
};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};
use tauri::State;

fn entry_error(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        "Файл или папка перемещены или удалены. Проверьте список заметок.".into()
    } else {
        error.to_string()
    }
}

fn library_relative(path: &Path) -> bool {
    path.components().all(|part| {
        matches!(part, Component::Normal(name) if !reserved_folder(name)
        && !(cfg!(windows) && name.as_encoded_bytes().contains(&b':')))
    })
}

enum Area {
    Notes,
    Hidden,
}

// Validate each component at access time, even if it was safe when first listed.
fn checked_entry(root: &Path, relative: &str, area: Area) -> Result<PathBuf, String> {
    let root = checked_library_root(root)?;
    let mut path = root.clone();
    let mut hidden = false;
    for name in relative.split('/') {
        if !valid_component(name) {
            return Err("Недопустимый путь в библиотеке заметок.".into());
        }
        path.push(name);
        let meta = fs::symlink_metadata(&path).map_err(entry_error)?;
        if is_link(&meta) || !(meta.is_dir() || meta.is_file()) {
            return Err("Ссылки и специальные файлы недоступны в библиотеке заметок.".into());
        }
        hidden |= hidden_folder(name, &meta);
    }
    if path.canonicalize().map_err(entry_error)? != path || !path.starts_with(&root) {
        return Err("Путь выходит за пределы библиотеки заметок.".into());
    }
    match (area, hidden) {
        (Area::Notes, true) => Err("Скрытые папки доступны только для чтения.".into()),
        (Area::Hidden, false) => Err("Выберите скрытую папку или файл внутри неё.".into()),
        _ => Ok(path),
    }
}

fn safe_note_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative_path = Path::new(relative);
    if !library_relative(relative_path)
        || !is_markdown(relative_path)
        || relative_path.parent().is_some_and(|parent| {
            parent
                .iter()
                .any(|name| name.as_encoded_bytes().starts_with(b"."))
        })
    {
        return Err("Недопустимый путь заметки".into());
    }
    Ok(root.join(relative_path))
}

fn checked_existing_note(root: &Path, relative: &str) -> Result<PathBuf, String> {
    safe_note_path(root, relative)?;
    let path = checked_entry(root, relative, Area::Notes)?;
    if !path.is_file() {
        return Err("Путь заметки выходит за пределы библиотеки".into());
    }
    Ok(path)
}

fn valid_component(title: &str) -> bool {
    let reserved = title
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !(title.is_empty()
        || title.ends_with(['.', ' '])
        || title
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        || matches!(
            reserved.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].iter().any(|prefix| {
            reserved.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        }))
}

fn valid_entry_name(title: &str) -> Result<&str, String> {
    let title = title.trim();
    if title.chars().count() > 80 || !valid_component(title) {
        return Err("Введите допустимое имя до 80 символов".into());
    }
    Ok(title)
}

fn checked_folder(root: &Path, folder: &str) -> Result<PathBuf, String> {
    if folder.is_empty() {
        return checked_library_root(root);
    }
    let directory = checked_entry(root, folder, Area::Notes)?;
    if !directory.is_dir() {
        return Err("Папка недоступна в библиотеке заметок".into());
    }
    Ok(directory)
}

fn valid_folder_name(title: &str) -> Result<&str, String> {
    let title = valid_entry_name(title)?;
    if title.starts_with('.') {
        return Err(
            "Имя папки не должно начинаться с точки. Скрытые папки доступны только для чтения."
                .into(),
        );
    }
    Ok(title)
}

#[tauri::command]
pub(super) fn create_folder(
    title: String,
    folder: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let title = valid_folder_name(&title)?;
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
    move_folder_at(&notes_root(&state)?, &path, &parent)
}

fn move_folder_at(root: &Path, path: &str, parent: &str) -> Result<String, String> {
    let source = local_folder(root, path)?;
    let destination_parent = checked_folder(root, parent)?;
    if destination_parent != checked_folder(root, "")?.join(parent) {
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
        fs::rename(&source, &destination).map_err(entry_error)?;
    }
    Ok(library_path(parent, name))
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
    // A memory location can be chosen or moved into a subtree after the UI
    // scanned it. Check again before renaming, moving or trashing the parent.
    for entry in walkdir::WalkDir::new(&source)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| {
            !reserved_folder(e.file_name()) || e.file_name().eq_ignore_ascii_case(MEMORY_FOLDER)
        })
    {
        let entry =
            entry.map_err(|_| "Не удалось проверить содержимое папки. Проверьте доступ.")?;
        if entry.file_name().eq_ignore_ascii_case(MEMORY_FOLDER) && entry.file_type().is_dir() {
            return Err("В этой папке хранится память. Сначала перенесите папку .memory.".into());
        }
    }
    Ok(source)
}

fn rename_folder_at(root: &Path, path: &str, title: &str) -> Result<String, String> {
    let source = local_folder(root, path)?;
    let title = valid_folder_name(title)?;
    let destination = source.with_file_name(title);
    if destination != source {
        absent(&destination)?;
        fs::rename(&source, &destination).map_err(entry_error)?;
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
    fs::rename(source, destination).map_err(entry_error)?;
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
        NoteSummary::from_content(library_path(parent, &filename), &content),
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
    content: Option<String>,
    state: State<'_, AppState>,
) -> Result<NoteSummary, String> {
    create_note_at(&notes_root(&state)?, &title, &folder, content)
}

fn create_note_at(
    root: &Path,
    title: &str,
    folder: &str,
    content: Option<String>,
) -> Result<NoteSummary, String> {
    let title = valid_entry_name(title)?;
    let directory = checked_folder(root, folder)?;
    let filename = format!("{title}.md");
    let content = content.unwrap_or_else(|| format!("# {title}\n"));
    if content.len() > 16 * 1024 * 1024 {
        return Err("Заметка превышает ограничение 16 МБ".into());
    }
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
    Ok(NoteSummary::from_content(
        library_path(folder, &filename),
        &content,
    ))
}

#[tauri::command]
pub(super) async fn list_library(
    state: State<'_, AppState>,
    show_hidden: Option<bool>,
) -> Result<Library, String> {
    let root = notes_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || scan_library(&root, show_hidden.unwrap_or(false)))
        .await
        .map_err(|error| error.to_string())?
}

#[derive(serde::Serialize, Default)]
pub(super) struct HiddenFolder {
    folders: Vec<String>,
    files: Vec<String>,
}

fn list_hidden_folder_at(root: &Path, path: &str) -> Result<HiddenFolder, String> {
    let directory = checked_entry(root, path, Area::Hidden)?;
    let mut listing = HiddenFolder::default();
    for (name, meta) in children(&directory).map_err(entry_error)? {
        if !valid_component(&name) {
            continue;
        }
        let relative = library_path(path, &name);
        if meta.is_dir() {
            listing.folders.push(relative);
        } else {
            listing.files.push(relative);
        }
    }
    listing.folders.sort();
    listing.files.sort();
    Ok(listing)
}

#[tauri::command]
pub(super) async fn list_hidden_folder(
    path: String,
    state: State<'_, AppState>,
) -> Result<HiddenFolder, String> {
    let root = notes_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || list_hidden_folder_at(&root, &path))
        .await
        .map_err(|error| error.to_string())?
}

fn read_hidden_file_at(root: &Path, path: &str) -> Result<String, String> {
    const LIMIT: u64 = 1024 * 1024;
    const TOO_LARGE: &str = "Файл больше 1 МБ. Откройте его во внешнем редакторе.";
    const BINARY: &str = "Файл двоичный или в другой кодировке. Доступен просмотр текста в UTF-8.";
    let path = checked_entry(root, path, Area::Hidden)?;
    if !path.is_file() {
        return Err("Выберите файл внутри скрытой папки.".into());
    }
    let file = fs::File::open(&path).map_err(entry_error)?;
    if file.metadata().map_err(entry_error)?.len() > LIMIT {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(entry_error)?;
    if bytes.len() > LIMIT as usize {
        return Err(TOO_LARGE.into());
    }
    if bytes
        .iter()
        .any(|b| b.is_ascii_control() && !b.is_ascii_whitespace())
    {
        return Err(BINARY.into());
    }
    String::from_utf8(bytes).map_err(|_| BINARY.into())
}

#[tauri::command]
pub(super) async fn read_hidden_file(
    path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let root = notes_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || read_hidden_file_at(&root, &path))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) fn read_note(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let root = notes_root(&state)?;
    fs::read_to_string(checked_existing_note(&root, &path)?).map_err(entry_error)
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
    fs::remove_file(path).map_err(entry_error)
}

#[tauri::command]
pub(super) fn save_note(
    path: String,
    content: String,
    expected: String,
    state: State<'_, AppState>,
) -> Result<NoteSummary, String> {
    save_note_at(&notes_root(&state)?, &path, &content, &expected)
}

fn save_note_at(
    root: &Path,
    path: &str,
    content: &str,
    expected: &str,
) -> Result<NoteSummary, String> {
    if content.len() > 16 * 1024 * 1024 {
        return Err("Заметка превышает ограничение 16 МБ".into());
    }
    let root = checked_folder(root, "")?;
    let destination = checked_existing_note(&root, path)?;
    if destination != safe_note_path(&root, path)? {
        return Err("Нельзя изменять заметки через ссылки".into());
    }
    let parent = destination.parent().ok_or("Недопустимый путь заметки")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(entry_error)?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    // Compare the exact bytes immediately before replacing the file, even for
    // same-size edits made within the file system's timestamp resolution.
    if fs::metadata(&destination).map_err(entry_error)?.len() != expected.len() as u64
        || fs::read(&destination).map_err(entry_error)? != expected.as_bytes()
    {
        return Err("Заметка изменена в другом приложении. Черновик остался в редакторе.".into());
    }
    temporary
        .persist(destination)
        .map_err(|error| entry_error(error.error))?;
    Ok(NoteSummary::from_content(path.to_owned(), content))
}

#[cfg(test)]
#[path = "../../../tests/native-notes.rs"]
mod tests;
