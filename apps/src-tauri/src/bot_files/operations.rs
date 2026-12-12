//! Small, bounded text operations. Permission checks run before this module opens a handle.
use super::call::Call;
use super::paths::{clean, Pinned};
use super::text_tools::{is_tool, TextTool};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

const READ_LIMIT: usize = 256 * 1024;
const RESULT_LIMIT: usize = 3500;

pub(super) fn read(file: &mut fs::File) -> Result<String, String> {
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
fn find_tools(
    pin: &Pinned,
    query: &str,
    permit: &dyn Fn(&Path) -> bool,
    usage: &std::collections::HashMap<String, usize>,
) -> Result<String, String> {
    if query.len() > 240 {
        return Err("Сократите запрос поиска до 240 байт.".into());
    }
    let _folder = pin.directory()?;
    let query = query.to_lowercase();
    let mut found = Vec::new();
    for item in fs::read_dir(&pin.path)
        .map_err(|_| "Не удалось открыть каталог.")?
        .take(256)
        .flatten()
    {
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        let skill = name.to_ascii_lowercase().ends_with(".skill.md");
        if (!skill && !is_tool(&path)) || clean(&path.to_string_lossy()).is_err() || !permit(&path)
        {
            continue;
        }
        let Ok(source) = version(&path) else {
            continue;
        };
        let description = if skill {
            source
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("")
                .chars()
                .take(250)
                .collect()
        } else if let Ok(tool) = TextTool::parse(&source) {
            tool.description
        } else {
            continue;
        };
        let label = format!("{name} {description}").to_lowercase();
        let score = query
            .split_whitespace()
            .filter(|word| label.contains(word))
            .count();
        if score > 0 || query.trim().is_empty() {
            let runs = usage
                .get(path.to_string_lossy().as_ref())
                .copied()
                .unwrap_or_default();
            found.push((
                std::cmp::Reverse(score),
                std::cmp::Reverse(runs),
                name,
                description,
            ));
        }
    }
    found.sort();
    let entries: Vec<_> = found.into_iter().take(6).map(|(_, runs, name, description)| {
        serde_json::json!({"file": name, "description": description, "successful_runs": runs.0})
    }).collect();
    Ok(serde_json::Value::Array(entries).to_string())
}
pub(super) fn execute(
    call: &Call,
    path: &Path,
    expected: Option<&str>,
    usage: &std::collections::HashMap<String, usize>,
    permit: &dyn Fn(&Path) -> bool,
) -> Result<String, String> {
    let pin = Pinned::parent(path.to_owned())?;
    match call {
        Call::FindTextTools { query, .. } => find_tools(&pin, query, permit, usage),
        Call::RunTextTool { input, .. } => {
            if !is_tool(path) {
                return Err("Выберите файл с расширением .tool.json.".into());
            }
            TextTool::parse(&read(&mut pin.file(false)?)?)?.run(input)
        }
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
            if is_tool(path) {
                TextTool::parse(content)?;
            }
            pin.write_new(content.as_bytes())?;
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
            if is_tool(path) {
                TextTool::parse(&next)?;
            }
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

#[cfg(test)]
#[path = "../../../../tests/native-text-tools.rs"]
mod tool_tests;
