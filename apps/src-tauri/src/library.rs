use serde::Serialize;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::Path,
    time::UNIX_EPOCH,
};

pub(crate) const MEMORY_FOLDER: &str = ".memory";

pub(crate) fn in_memory_folder(path: &Path) -> bool {
    path.iter()
        .any(|name| name.eq_ignore_ascii_case(MEMORY_FOLDER))
}

pub(crate) fn checked_library_root(root: &Path) -> Result<std::path::PathBuf, String> {
    // Setup creates the default library. A refresh must never recreate a moved one.
    let unavailable = "Папка заметок недоступна. Проверьте путь в настройках заметок.";
    if is_link(&fs::symlink_metadata(root).map_err(|_| unavailable)?) {
        return Err(unavailable.into());
    }
    let canonical = root.canonicalize().map_err(|_| unavailable)?;
    if !canonical.is_dir() {
        return Err(unavailable.into());
    }
    if in_memory_folder(&canonical) {
        return Err("Выберите папку заметок вне служебной папки .memory.".into());
    }
    Ok(canonical)
}

#[derive(Serialize)]
pub(super) struct NoteSummary {
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) excerpt: String,
}

impl NoteSummary {
    fn from_preview(path: String, (heading, excerpt): (Option<String>, String)) -> Self {
        let title = heading
            .or_else(|| {
                Path::new(&path)
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Без названия".into());
        Self {
            path,
            title,
            excerpt,
        }
    }

    pub(crate) fn from_content(path: String, content: &str) -> Self {
        Self::from_preview(path, preview(content.as_bytes()).unwrap_or_default())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Library {
    pub(crate) folders: Vec<String>,
    pub(crate) notes: Vec<NoteSummary>,
    pub(crate) hidden_folders: Vec<String>,
}

pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

pub(crate) fn reserved_folder(name: &std::ffi::OsStr) -> bool {
    name.eq_ignore_ascii_case(".git")
        || name.eq_ignore_ascii_case(".assets")
        || name.eq_ignore_ascii_case(".trash")
        || name.eq_ignore_ascii_case(MEMORY_FOLDER)
}

pub(crate) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    if meta.file_attributes() & 0x400 != 0 {
        return true; // FILE_ATTRIBUTE_REPARSE_POINT, including junctions
    }
    meta.is_symlink()
}

pub(crate) fn hidden_folder(name: &str, meta: &fs::Metadata) -> bool {
    if !meta.is_dir() {
        return false;
    }
    #[cfg(windows)]
    if meta.file_attributes() & 0x2 != 0 {
        return true; // FILE_ATTRIBUTE_HIDDEN
    }
    name.starts_with('.')
}

pub(crate) fn library_path(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    }
}

// DirEntry::metadata does not follow symlinks. Never descend into a link or
// offer a special file (pipe, device, socket) as a document.
pub(crate) fn children(
    directory: &Path,
) -> io::Result<impl Iterator<Item = (String, fs::Metadata)>> {
    Ok(fs::read_dir(directory)?.filter_map(|entry| {
        let entry = entry.ok()?;
        let name = entry.file_name().into_string().ok()?;
        let meta = entry.metadata().ok()?;
        (!is_link(&meta) && (meta.is_file() || meta.is_dir())).then_some((name, meta))
    }))
}

pub(crate) fn read_preview(path: &Path) -> io::Result<(Option<String>, String)> {
    preview(BufReader::new(fs::File::open(path)?))
}

fn preview(reader: impl BufRead) -> io::Result<(Option<String>, String)> {
    let mut title = None;
    let mut excerpt = String::new();
    let mut remaining = 120;
    for line in reader.lines() {
        let line = line?;
        if title.is_none() {
            title = line.strip_prefix("# ").map(str::to_owned);
        }
        if remaining > 0 && !line.trim_start().starts_with('#') {
            for word in line.split_whitespace() {
                if !excerpt.is_empty() {
                    excerpt.push(' ');
                    remaining -= 1;
                }
                for ch in word.chars().take(remaining) {
                    excerpt.push(ch);
                    remaining -= 1;
                }
                if remaining == 0 {
                    break;
                }
            }
        }
        if title.is_some() && remaining == 0 {
            break;
        }
    }
    Ok((title, excerpt))
}

pub(crate) fn scan_library(root: &Path, show_hidden: bool) -> Result<Library, String> {
    let root = checked_library_root(root)?;
    let mut notes = Vec::new();
    let mut folders = Vec::new();
    let mut hidden_folders = Vec::new();
    let mut pending = vec![String::new()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = children(&root.join(&folder)) else {
            continue;
        };
        for (name, meta) in entries {
            let relative = library_path(&folder, &name);
            if hidden_folder(&name, &meta) {
                // Expanding a hidden folder is the only way to enumerate its contents.
                if show_hidden {
                    hidden_folders.push(relative);
                }
            } else if meta.is_dir() {
                pending.push(relative.clone());
                folders.push(relative);
            } else if is_markdown(Path::new(&name)) {
                // Keep unreadable notes discoverable. Opening one reports the I/O error.
                let preview = read_preview(&root.join(&relative)).unwrap_or_default();
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
                    .map(|value| value.as_secs())
                    .unwrap_or(0);
                notes.push((modified, NoteSummary::from_preview(relative, preview)));
            }
        }
    }
    hidden_folders.sort();
    notes.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    Ok(Library {
        folders,
        notes: notes.into_iter().map(|(_, note)| note).collect(),
        hidden_folders,
    })
}
