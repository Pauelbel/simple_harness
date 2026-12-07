use serde::Serialize;
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::Path,
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

#[derive(Serialize)]
pub(super) struct NoteSummary {
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) excerpt: String,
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
}

pub(crate) fn read_preview(path: &Path) -> io::Result<(Option<String>, String)> {
    let mut title = None;
    let mut excerpt = String::new();
    let mut remaining = 120;
    for line in BufReader::new(fs::File::open(path)?).lines() {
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
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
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
        let (heading, excerpt) = read_preview(path).unwrap_or_default();
        let title = heading
            .or_else(|| {
                path.file_stem()
                    .and_then(|value| value.to_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Без названия".into());
        let modified = fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
            .map(|value| value.as_secs())
            .unwrap_or(0);
        notes.push((
            modified,
            NoteSummary {
                path: relative,
                title,
                excerpt,
            },
        ));
    }
    notes.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    Ok(Library {
        folders,
        notes: notes.into_iter().map(|(_, note)| note).collect(),
    })
}
