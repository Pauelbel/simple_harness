//! The desktop owns folder grants and executes only typed, bounded tool requests.
mod operations;
mod paths;
use operations::Call;
use paths::{clean, inside, validate_directory};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    path: String,
    writable: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    roots: Vec<Root>,
    ask: bool,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            roots: vec![],
            ask: true,
        }
    }
}

#[derive(Default)]
pub struct Service {
    policy_lock: Mutex<()>,
    approvals: Mutex<HashMap<String, Option<bool>>>,
    wake: Condvar,
}
impl Service {
    fn file(app: &AppHandle) -> Result<PathBuf, String> {
        Ok(app
            .path()
            .app_data_dir()
            .map_err(|_| "Папка приложения недоступна.")?
            .join("bot-file-grants.json"))
    }
    fn read(app: &AppHandle) -> Result<HashMap<String, Policy>, String> {
        match fs::read(Self::file(app)?) {
            Ok(raw) => {
                serde_json::from_slice(&raw).map_err(|_| "Не удалось прочитать права ботов.".into())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
            Err(_) => Err("Не удалось прочитать права ботов.".into()),
        }
    }
    fn current(app: &AppHandle, bot: &str) -> Result<Policy, String> {
        Ok(Self::read(app)?.remove(bot).unwrap_or_default())
    }
    fn decide(&self, token: &str, approved: bool) -> bool {
        let mut pending = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        let Some(value) = pending.get_mut(token) else {
            return false;
        };
        if value.is_some() {
            return false;
        }
        *value = Some(approved);
        self.wake.notify_all();
        true
    }
    fn confirm(
        &self,
        app: &AppHandle,
        token: &str,
        details: Value,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        {
            let mut pending = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
            if pending.len() >= 8 || pending.contains_key(token) {
                return Err("Слишком много подтверждений.".into());
            }
            pending.insert(token.to_owned(), None);
        }
        let emitted = app.emit_to("main", "bot-file-approval", details).is_ok();
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut pending = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        let accepted = loop {
            if !emitted || stopped() || Instant::now() >= deadline {
                break false;
            }
            if let Some(result) = pending.get(token).copied().flatten() {
                break result;
            }
            pending = self
                .wake
                .wait_timeout(pending, Duration::from_millis(100))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        };
        pending.remove(token);
        let _ = app.emit_to("main", "bot-file-approval-ended", token);
        if accepted && !stopped() {
            Ok(())
        } else {
            Err("Изменение не подтверждено и не выполнено.".into())
        }
    }
}
fn valid_bot(bot: &str) -> bool {
    bot.len() == 36 && bot.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}
fn protected(app: &AppHandle, path: &Path) -> bool {
    let managed = [
        app.path().app_data_dir(),
        app.path().app_local_data_dir(),
        app.path().resource_dir(),
    ];
    let shared = [
        std::env::var("APPDATA"),
        std::env::var("LOCALAPPDATA"),
        std::env::var("WINDIR"),
    ];
    managed
        .into_iter()
        .flatten()
        .any(|root| inside(path, &root))
        || shared
            .into_iter()
            .flatten()
            .any(|root| inside(path, Path::new(&root)))
        || path.components().any(|c| {
            matches!(
                c.as_os_str()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .as_str(),
                ".git" | ".ssh" | ".gnupg" | "$recycle.bin" | "system volume information"
            )
        })
}
fn grant(app: &AppHandle, policy: &Policy, path: &Path, write: bool) -> bool {
    !protected(app, path) && folder_allows(policy, path, write)
}
fn folder_allows(policy: &Policy, path: &Path, write: bool) -> bool {
    policy
        .roots
        .iter()
        .filter_map(|root| {
            let root_path = clean(&root.path).ok()?;
            inside(path, &root_path).then_some((
                root_path.components().count(),
                root.writable,
                path.starts_with(&root_path),
            ))
        })
        .max_by_key(|(depth, writable, exact)| (*depth, !*writable, !*exact))
        .is_some_and(|(_, rw, exact)| exact && (!write || rw))
}
fn critical(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    name.starts_with(".env")
        || name == "package.json"
        || name.starts_with("tsconfig")
        || (name.ends_with(".json") && name.contains("config"))
        || [
            ".toml", ".yaml", ".yml", ".ini", ".cfg", ".ps1", ".bat", ".cmd", ".exe", ".dll",
            ".lnk",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

#[tauri::command]
pub fn chat_file_policy(app: AppHandle, bot: String) -> Result<Policy, String> {
    if !valid_bot(&bot) {
        return Err("Бот недоступен.".into());
    }
    let service = app.state::<Service>();
    let _guard = service
        .policy_lock
        .lock()
        .map_err(|_| "Права недоступны.")?;
    Service::current(&app, &bot)
}
#[tauri::command]
pub async fn chat_choose_file_root(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(pick) = app.dialog().file().blocking_pick_folder() else {
            return Ok(None);
        };
        let path = pick.into_path().map_err(|_| "Нужна локальная папка.")?;
        let path = clean(&path.to_string_lossy())?;
        if protected(&app, &path) {
            return Err("Служебную папку нельзя разрешить.".into());
        }
        validate_directory(&path)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|_| "Не удалось выбрать папку.")?
}
#[tauri::command]
pub fn chat_save_file_policy(app: AppHandle, bot: String, policy: Policy) -> Result<(), String> {
    if !valid_bot(&bot) || policy.roots.len() > 16 {
        return Err("Недопустимый бот или слишком много папок.".into());
    }
    let service = app.state::<Service>();
    let _guard = service
        .policy_lock
        .lock()
        .map_err(|_| "Права недоступны.")?;
    for root in &policy.roots {
        let path = clean(&root.path)?;
        if path.components().count() < 3 || protected(&app, &path) {
            return Err("Эту папку разрешить нельзя.".into());
        }
        validate_directory(&path)?;
    }
    let mut data = Service::read(&app)?;
    data.insert(bot, policy);
    crate::storage::write_app_json(&Service::file(&app)?, &data)
        .map_err(|_| "Не удалось сохранить права.".into())
}
#[tauri::command]
pub fn chat_decide_file_approval(app: AppHandle, token: String, approved: bool) -> bool {
    app.state::<Service>().decide(&token, approved)
}
pub(super) fn schema(app: &AppHandle, bot: &str) -> Result<Vec<Value>, String> {
    let policy = chat_file_policy(app.clone(), bot.to_owned())?;
    if policy.roots.is_empty() {
        return Ok(vec![]);
    }
    let roots = policy
        .roots
        .iter()
        .map(|root| root.path.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    let mut tools = vec![];
    let mut add = |name: &str, description: &str, extras: Value, required: Vec<&str>| {
        let mut props = extras.as_object().cloned().unwrap_or_default();
        props.insert("path".into(),json!({"type":"string","description":format!("Точный абсолютный путь в одной из папок: {roots}")}));
        let mut requirements = vec!["path"];
        requirements.extend(required);
        tools.push(json!({"type":"function","function":{"name":name,"description":description,
          "parameters":{"type":"object","properties":props,"required":requirements,"additionalProperties":false}}}));
    };
    add(
        "list_files",
        "Показать файлы и папки одного каталога.",
        json!({}),
        vec![],
    );
    add(
        "read_file",
        "Прочитать часть текстового файла, offset и count в символах.",
        json!({"offset":{"type":"integer"},"count":{"type":"integer","minimum":1,"maximum":2500}}),
        vec!["offset", "count"],
    );
    add(
        "search_files",
        "Поиск точного текста в файлах одного каталога.",
        json!({"query":{"type":"string"}}),
        vec!["query"],
    );
    if policy.roots.iter().any(|root| root.writable) {
        add(
            "write_file",
            "Создать новый текстовый файл. Не заменяет существующий.",
            json!({"content":{"type":"string"}}),
            vec!["content"],
        );
        add(
            "edit_file",
            "Заменить один существующий уникальный фрагмент.",
            json!({"old":{"type":"string"},"replacement":{"type":"string"}}),
            vec!["old", "replacement"],
        );
        add("create_directory", "Создать одну папку.", json!({}), vec![]);
    }
    Ok(tools)
}
fn journal(
    app: &AppHandle,
    bot: &str,
    token: &str,
    call: &Call,
    status: &str,
) -> Result<(), String> {
    let file = Service::file(app)?.with_file_name("bot-tool-journal.jsonl");
    fs::create_dir_all(file.parent().ok_or("Папка журнала недоступна.")?)
        .map_err(|_| "Папка журнала недоступна.")?;
    if fs::metadata(&file).is_ok_and(|m| m.len() > 4 * 1024 * 1024) {
        return Err("Журнал действий переполнен; сохраните его копию перед продолжением.".into());
    }
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .map_err(|_| "Не удалось открыть журнал действий.")?;
    writeln!(
        log,
        "{}",
        json!({"bot":bot,"call":token,"operation":call.name(),"path":call.path(),"status":status})
    )
    .and_then(|_| log.sync_data())
    .map_err(|_| "Не удалось сохранить журнал действий.".into())
}
fn logged(
    app: &AppHandle,
    bot: &str,
    token: &str,
    call: &Call,
    action: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    journal(app, bot, token, call, "started")?;
    let result = action();
    if journal(
        app,
        bot,
        token,
        call,
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    )
    .is_err()
    {
        return Err(
            "Исход операции не удалось записать в журнал. Не повторяйте её без проверки файла."
                .into(),
        );
    }
    result
}
pub(super) fn execute(
    app: &AppHandle,
    bot: &str,
    token: &str,
    raw: Value,
    stopped: &dyn Fn() -> bool,
) -> Result<String, String> {
    let call: Call = serde_json::from_value(raw)
        .map_err(|_| "Неизвестный инструмент или неверные аргументы.")?;
    let path = clean(call.path())?;
    let service = app.state::<Service>();
    let check = || {
        if stopped() {
            return Err("Запуск остановлен.".to_owned());
        }
        let current = Service::current(app, bot)?;
        if !grant(app, &current, &path, call.writes()) {
            return Err("Папка или действие не разрешены.".into());
        }
        Ok(current)
    };
    let (version, ask) = {
        let _guard = service
            .policy_lock
            .lock()
            .map_err(|_| "Права недоступны.")?;
        let policy = check()?;
        let version = if matches!(call, Call::EditFile { .. }) {
            Some(operations::version(&path)?)
        } else {
            None
        };
        let ask = call.writes() && (policy.ask || critical(&path));
        if !ask {
            return logged(app, bot, token, &call, || {
                operations::execute(&call, &path, version.as_deref(), &|candidate| {
                    grant(app, &policy, candidate, false)
                })
            });
        }
        (version, ask)
    };
    if ask {
        let response=service.confirm(app,token,json!({"token":token,"bot":bot,"operation":call.name(),"path":call.path(),"change":call.preview()?}),stopped);
        if response.is_err() {
            let _ = journal(app, bot, token, &call, "denied");
        }
        response?;
    }
    let _guard = service
        .policy_lock
        .lock()
        .map_err(|_| "Права недоступны.")?;
    let policy = check()?;
    logged(app, bot, token, &call, || {
        operations::execute(&call, &path, version.as_deref(), &|candidate| {
            grant(app, &policy, candidate, false)
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn most_specific_grant_denies_writes_and_does_not_authorize_siblings() {
        let policy = Policy {
            ask: false,
            roots: vec![
                Root {
                    path: r"C:\qa\project".into(),
                    writable: true,
                },
                Root {
                    path: r"C:\qa\project\readonly".into(),
                    writable: false,
                },
            ],
        };
        assert!(folder_allows(
            &policy,
            Path::new(r"C:\qa\project\file.txt"),
            true
        ));
        assert!(folder_allows(
            &policy,
            Path::new(r"C:\qa\project\readonly\file.txt"),
            false
        ));
        assert!(!folder_allows(
            &policy,
            Path::new(r"C:\qa\project\readonly\file.txt"),
            true
        ));
        assert!(!folder_allows(
            &policy,
            Path::new(r"C:\qa\project\ReadOnly\file.txt"),
            true
        ));
        assert!(!folder_allows(
            &policy,
            Path::new(r"C:\qa\project-other\file.txt"),
            false
        ));
        assert!(critical(Path::new("tauri.config.json")));
        assert!(critical(Path::new(".env.local")));
        assert!(!critical(Path::new("draft.md")));
    }
    #[test]
    fn conflicting_edit_is_not_written_and_creation_never_replaces() {
        let fixture = tempfile::tempdir().unwrap();
        let file = fixture.path().join("note.txt");
        fs::write(&file, "original").unwrap();
        let abs = fs::canonicalize(&file).unwrap();
        let clean = clean(abs.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
        let denied = operations::execute(
            &Call::EditFile {
                path: String::new(),
                old: "original".into(),
                replacement: "new".into(),
            },
            &clean,
            Some("stale"),
            &|_| true,
        );
        assert!(denied.is_err());
        let denied = operations::execute(
            &Call::WriteFile {
                path: String::new(),
                content: "new".into(),
            },
            &clean,
            None,
            &|_| true,
        );
        assert!(denied.is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "original");
        let done = operations::execute(
            &Call::EditFile {
                path: String::new(),
                old: "original".into(),
                replacement: "new".into(),
            },
            &clean,
            Some("original"),
            &|_| true,
        );
        assert!(done.is_ok(), "{done:?}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    }
}
