use serde::Serialize;
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::Path,
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

pub(crate) const MEMORY_FOLDER: &str = ".memory";

pub(crate) fn in_memory_folder(path: &Path) -> bool {
    path.iter()
        .any(|name| name.eq_ignore_ascii_case(MEMORY_FOLDER))
}

pub(crate) fn checked_library_root(root: &Path) -> Result<std::path::PathBuf, String> {
    // Setup creates the default library. A refresh must never recreate a moved one.
    let unavailable = "Папка заметок недоступна. Проверьте путь в настройках заметок.";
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
pub(super) struct Library {
    pub(crate) folders: Vec<String>,
    pub(crate) notes: Vec<NoteSummary>,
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

pub(crate) fn scan_library(root: &Path) -> Result<Library, String> {
    let root = checked_library_root(root)?;
    let root = root.as_path();
    let mut notes = Vec::new();
    let mut folders = Vec::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| !entry.file_type().is_dir() || !reserved_folder(entry.file_name()))
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if !entry.file_type().is_dir() && (!entry.file_type().is_file() || !is_markdown(path)) {
            continue;
        }
        let Some(relative) = path
            .strip_prefix(root)
            .map_err(|error| error.to_string())?
            .to_str()
        else {
            continue;
        };
        let relative = if cfg!(windows) {
            relative.replace('\\', "/")
        } else {
            relative.to_owned()
        };
        if entry.file_type().is_dir() {
            folders.push(relative);
            continue;
        }
        // Keep an unreadable note discoverable. Opening it reports the underlying I/O error.
        let summary = NoteSummary::from_preview(relative, read_preview(path).unwrap_or_default());
        let modified = fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
            .map(|value| value.as_secs())
            .unwrap_or(0);
        notes.push((modified, summary));
    }
    notes.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    Ok(Library {
        folders,
        notes: notes.into_iter().map(|(_, note)| note).collect(),
    })
}
