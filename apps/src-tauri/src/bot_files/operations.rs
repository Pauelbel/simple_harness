//! Small, bounded text operations. Permission checks run before this module opens a handle.
use super::paths::{clean, Pinned};
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

const READ_LIMIT: usize = 256 * 1024;
const RESULT_LIMIT: usize = 3500;

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Call {
    ListFiles {
        path: String,
    },
    ReadFile {
        path: String,
        offset: usize,
        count: usize,
    },
    SearchFiles {
        path: String,
        query: String,
    },
    WriteFile {
        path: String,
        content: String,
    },
    EditFile {
        path: String,
        old: String,
        replacement: String,
    },
    CreateDirectory {
        path: String,
    },
}
impl Call {
    pub fn path(&self) -> &str {
        match self {
            Self::ListFiles { path }
            | Self::ReadFile { path, .. }
            | Self::SearchFiles { path, .. }
            | Self::WriteFile { path, .. }
            | Self::EditFile { path, .. }
            | Self::CreateDirectory { path } => path,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            Self::ListFiles { .. } => "list_files",
            Self::ReadFile { .. } => "read_file",
            Self::SearchFiles { .. } => "search_files",
            Self::WriteFile { .. } => "write_file",
            Self::EditFile { .. } => "edit_file",
            Self::CreateDirectory { .. } => "create_directory",
        }
    }
    pub fn writes(&self) -> bool {
        matches!(
            self,
            Self::WriteFile { .. } | Self::EditFile { .. } | Self::CreateDirectory { .. }
        )
    }
    pub fn preview(&self) -> Result<String, String> {
        let bounded = |text: &str| text.len() <= 16 * 1024 && !text.contains('\0');
        match self {
            Self::WriteFile { content, .. } if bounded(content) => Ok(content.clone()),
            Self::EditFile {
                old, replacement, ..
            } if !old.is_empty() && bounded(old) && bounded(replacement) => {
                Ok(format!("Было:\n{old}\n\nСтанет:\n{replacement}"))
            }
            Self::CreateDirectory { .. } => Ok("Создать папку, если она ещё не существует.".into()),
            _ => Err("Недопустимый размер или формат изменения.".into()),
        }
    }
}

fn read(file: &mut fs::File) -> Result<String, String> {
    let mut bytes = Vec::new();
    file.take((READ_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Не удалось прочитать файл.")?;
    if bytes.len() > READ_LIMIT || bytes.contains(&0) {
        return Err("Доступны только текстовые файлы UTF-8 до 256 КБ.".into());
    }
    String::from_utf8(bytes).map_err(|_| "Доступны только текстовые файлы UTF-8.".into())
}
fn listing(
    path: &Path,
    query: Option<&str>,
    permit: &dyn Fn(&Path) -> bool,
) -> Result<String, String> {
    let pin = Pinned::parent(path.to_owned())?;
    let _folder = pin.directory()?;
    let listing = fs::read_dir(path).map_err(|_| "Не удалось получить список файлов.")?;
    let mut results = Vec::new();
    for item in listing.take(128).flatten() {
        let Some(name) = item.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let candidate = item.path();
        if clean(&candidate.to_string_lossy()).is_err() || !permit(&candidate) {
            continue;
        }
        let Ok(kind) = item.file_type() else { continue };
        if let Some(q) = query {
            if !kind.is_file() {
                continue;
            }
            let result = (|| {
                let mut f = Pinned::parent(candidate)?.file(false)?;
                read(&mut f)
            })();
            if let Ok(text) = result {
                for (i, line) in text
                    .lines()
                    .enumerate()
                    .filter(|(_, l)| l.contains(q))
                    .take(5)
                {
                    results.push(format!(
                        "{name}:{}: {}",
                        i + 1,
                        line.chars().take(180).collect::<String>()
                    ));
                }
            }
        } else if kind.is_file() || kind.is_dir() {
            results.push(format!("{name}{}", if kind.is_dir() { "/" } else { "" }));
        }
        if results.iter().map(|s| s.len() + 1).sum::<usize>() > RESULT_LIMIT {
            break;
        }
    }
    Ok(results.join("\n").chars().take(RESULT_LIMIT).collect())
}
pub(super) fn version(path: &Path) -> Result<String, String> {
    let mut file = Pinned::parent(path.to_owned())?.file(false)?;
    read(&mut file)
}
pub(super) fn execute(
    call: &Call,
    path: &Path,
    expected: Option<&str>,
    permit: &dyn Fn(&Path) -> bool,
) -> Result<String, String> {
    let pin = Pinned::parent(path.to_owned())?;
    match call {
        Call::ListFiles { .. } => listing(path, None, permit),
        Call::SearchFiles { query, .. } if !query.trim().is_empty() && query.len() <= 240 => {
            listing(path, Some(query), permit)
        }
        Call::ReadFile { offset, count, .. } if *count > 0 && *count <= 2500 => {
            let text = read(&mut pin.file(false)?)?;
            let reply: String = text.chars().skip(*offset).take(*count).collect();
            Ok(format!("Фрагмент с позиции {offset}:\n{reply}"))
        }
        Call::WriteFile { content, .. } => {
            call.preview()?;
            let mut file = pin.create()?;
            file.write_all(content.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|_| {
                    "Не удалось полностью записать новый файл. Проверьте его перед повтором."
                })?;
            Ok("Новый файл записан.".into())
        }
        Call::EditFile {
            old, replacement, ..
        } => {
            call.preview()?;
            let mut file = pin.file(true)?;
            let previous = read(&mut file)?;
            if expected != Some(previous.as_str()) || previous.matches(old).count() != 1 {
                return Err("Файл изменился или фрагмент не уникален. Правка не применена.".into());
            }
            let next = previous.replacen(old, replacement, 1);
            if next.len() > READ_LIMIT {
                return Err("Правка превысит допустимый размер файла.".into());
            }
            let write = |file: &mut fs::File, text: &str| {
                file.seek(SeekFrom::Start(0))
                    .and_then(|_| file.write_all(text.as_bytes()))
                    .and_then(|_| file.set_len(text.len() as u64))
                    .and_then(|_| file.sync_all())
            };
            if write(&mut file, &next).is_err() {
                let restored = write(&mut file, &previous).is_ok();
                return Err(if restored {
                    "Правка не записана, исходник восстановлен."
                } else {
                    "Ошибка записи. Состояние файла неизвестно; проверьте его вручную."
                }
                .into());
            }
            Ok("Точная правка сохранена.".into())
        }
        Call::CreateDirectory { .. } => {
            fs::create_dir(&pin.path).map_err(|_| "Не удалось создать новую папку.")?;
            Ok("Папка создана.".into())
        }
        _ => Err("Неизвестный диапазон чтения или запрос поиска.".into()),
    }
}
