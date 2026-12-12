//! The desktop owns folder grants and executes only typed, bounded tool requests.
mod call;
#[allow(dead_code)] // P2.2a: host-only preparation; no executor or command.
mod folder_preparation;
mod journal;
mod network;
mod operations;
mod python;
mod schema;
pub(crate) mod skill_review;
pub(crate) use schema::schema;
#[cfg(test)]
#[path = "../../../../tests/native-bot-paths.rs"]
mod path_tests;
mod paths;
mod text_tools;
use call::Call;
use journal::{journal, logged, recent_tool_usage};
use paths::{clean, inside, validate_directory};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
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
    skill_review: Mutex<
        Option<(
            String,
            String,
            crate::task_store::skill_draft::SkillCandidate,
        )>,
    >,
    policy_lock: Mutex<()>,
    write_folders: Mutex<std::collections::HashSet<PathBuf>>,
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
            Err(DENIED.into())
        }
    }
}
pub(crate) fn confirm_catalog(
    app: &AppHandle,
    bot: &str,
    query: &str,
    stopped: &dyn Fn() -> bool,
) -> bool {
    let token = uuid::Uuid::new_v4().to_string();
    app.state::<Service>()
        .confirm(
            app,
            &token,
            json!({"token":token,"bot":bot,
        "operation":"Поиск по метаданным опубликованных навыков","path":"","change":query}),
            stopped,
        )
        .is_ok()
}

pub(crate) const DENIED: &str = "Изменение не подтверждено и не выполнено.";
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
        || name.ends_with(".tool.json")
        || name.ends_with(".skill.md")
        || name.ends_with(".py")
        || name.ends_with(".whl")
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
fn pick_file_root(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    let Some(pick) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = pick.into_path().map_err(|_| "Нужна локальная папка.")?;
    let path = clean(&path.to_string_lossy())?;
    if protected(app, &path) {
        return Err("Служебную папку нельзя разрешить.".into());
    }
    validate_directory(&path)?;
    Ok(Some(path))
}

#[tauri::command]
pub async fn chat_choose_file_root(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        pick_file_root(&app).map(|path| path.map(|p| p.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|_| "Не удалось выбрать папку.")?
}

#[tauri::command]
pub async fn chat_register_new_bot(
    app: AppHandle,
) -> Result<Option<crate::task_store::ChatBinding>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<crate::task_store::TaskStore>()
            .register_new_bot(|| Ok(pick_file_root(&app)?))
            .map_err(|_| {
                "Не удалось подтвердить папку и сохранить привязку нового бота.".to_string()
            })
    })
    .await
    .map_err(|_| "Не удалось создать бота.")?
}

#[tauri::command]
pub async fn chat_edit_dependency_mode(
    app: AppHandle,
    bot: String,
    automatic: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<crate::task_store::TaskStore>();
        let current = store
            .dependency_mode(&bot)
            .map_err(|_| "Бот не зарегистрирован.")?;
        let mode = if automatic { "automatic" } else { "confirm" };
        let label = |mode: &str| match mode {
            "automatic" => "Автоматически",
            _ => "Подтверждать",
        };
        let prompt = format!(
            "Бот {bot}\nТекущее правило: {}. Сохранить правило «{}» для будущих задач?\nЗапуск скриптов и установка через новый маршрут пока отключены.",
            label(&current),
            label(mode)
        );
        let confirmed = app
            .dialog()
            .message(prompt)
            .title("Правило установки пакетов")
            .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel)
            .blocking_show();
        if confirmed {
            store
                .set_dependency_mode(&bot, mode)
                .map_err(|_| "Не удалось сохранить правило.")?;
        }
        Ok(())
    })
    .await
    .map_err(|_| "Не удалось открыть настройку.")?
}

#[tauri::command]
pub fn chat_register_sibling(
    app: AppHandle,
    existing: crate::task_store::ChatBinding,
) -> Result<crate::task_store::ChatBinding, String> {
    app.state::<crate::task_store::TaskStore>()
        .register_sibling_chat(&existing)
        .map_err(|_| "Не удалось создать чат для этой привязки.".into())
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
pub(super) fn execute(
    app: &AppHandle,
    bot: &str,
    token: &str,
    raw: Value,
    stopped: &dyn Fn() -> bool,
) -> Result<String, String> {
    let call: Call = serde_json::from_value(raw)
        .map_err(|_| "Неизвестный инструмент или неверные аргументы.")?;
    call.check_runtime_gate()?;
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
    #[cfg(test)]
    if matches!(call, Call::DeleteText { .. }) {
        reviewed_delete(&service.policy_lock, &path, check, |target| {
            service.confirm(
                app,
                token,
                json!({"token":token,"bot":bot,"operation":"delete_text","path":target,
                "change":"Удалить этот текстовый файл."}),
                stopped,
            )
        })?;
        return Ok("Файл удалён.".into());
    }
    let perform = |policy: &Policy, expected: Option<&str>| {
        logged(app, bot, token, &call, || {
            let usage = if matches!(call, Call::FindTextTools { .. }) {
                let file = Service::file(app)?.with_file_name("bot-tool-journal.jsonl");
                recent_tool_usage(&file, bot)
            } else {
                HashMap::new()
            };
            operations::execute(&call, &path, expected, &usage, &|candidate| {
                grant(app, policy, candidate, false)
            })
        })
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
        let ask = call.needs_consent() || (call.writes() && (policy.ask || critical(&path)));
        if !ask {
            if let Call::RunPython {
                code,
                input,
                files,
                output,
                ..
            } = &call
            {
                validate_directory(&path)?;
                let target = output
                    .as_deref()
                    .map(|name| python::project_file(&path, name))
                    .transpose()?;
                if target
                    .as_ref()
                    .is_some_and(|p| !grant(app, &policy, p, true))
                {
                    return Err("Нет разрешения на выходной файл.".into());
                }
                drop(_guard);
                return logged(app, bot, token, &call, || {
                    let (result, bytes) = python::run(
                        app,
                        &path,
                        code,
                        input,
                        files,
                        output.as_deref(),
                        &|p| check().is_ok_and(|policy| grant(app, &policy, p, false)),
                        stopped,
                    )?;
                    if let (Some(target), Some(bytes)) = (target, bytes) {
                        if text_tools::is_tool(&target) {
                            text_tools::TextTool::parse(
                                std::str::from_utf8(&bytes)
                                    .map_err(|_| "Нужен текстовый инструмент UTF-8.")?,
                            )?;
                        }
                        let digest = crate::validation::hex_digest(&bytes);
                        let preview = std::str::from_utf8(&bytes)
                            .ok()
                            .filter(|s| s.len() <= 16_384 && !s.contains('\0'))
                            .unwrap_or("");
                        let change=format!("Создать новый файл результата Python ({} байт).\nSHA-256: {digest}\n{preview}", bytes.len());
                        service.confirm(app,token,json!({"token":token,"bot":bot,"operation":"run_python","path":target,"change":change}),stopped)?;
                        let _guard = service
                            .policy_lock
                            .lock()
                            .map_err(|_| "Права недоступны.")?;
                        if !grant(app, &check()?, &target, true) {
                            return Err("Право записи отозвано.".into());
                        }
                        paths::Pinned::parent(target)?.write_new(&bytes)?;
                    }
                    Ok(result)
                });
            }
            return perform(&policy, version.as_deref());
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
    if !call.needs_consent() {
        return with_current_policy(&service.policy_lock, check, |policy| {
            perform(policy, version.as_deref())
        });
    }
    {
        let _guard = service
            .policy_lock
            .lock()
            .map_err(|_| "Права недоступны.")?;
        check()?;
        validate_directory(&path)?;
        drop(_guard);
        return logged(app, bot, token, &call, || match &call {
            Call::PreparePython { .. } => python::setup(app, stopped),
            Call::HttpRequest {
                url,
                method,
                body,
                reason,
                ..
            } => network::request(url, method, body, reason),
            Call::InstallPythonWheel { url, sha256, .. } => {
                let name = network::wheel_name(url, sha256)?;
                let data = python::download_wheel(url, sha256)?;
                let _guard = service
                    .policy_lock
                    .lock()
                    .map_err(|_| "Права недоступны.")?;
                let current = check()?;
                python::install(&path, &name, &data, &|p| grant(app, &current, p, true))
            }
            _ => Err("Неизвестный запрос подтверждения.".into()),
        });
    }
}

#[cfg(test)]
fn reviewed_delete(
    lock: &Mutex<()>,
    path: &Path,
    check: impl Fn() -> Result<Policy, String>,
    confirm: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let reviewed = with_current_policy(lock, &check, |_| paths::ReviewedDelete::prepare(path))?;
    confirm(path)?;
    with_current_policy(lock, check, |_| reviewed.commit())
}
fn with_current_policy<T>(
    lock: &Mutex<()>,
    check: impl FnOnce() -> Result<Policy, String>,
    perform: impl FnOnce(&Policy) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = lock.lock().map_err(|_| "Права недоступны.")?;
    perform(&check()?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduling_approval_does_not_reinstate_a_revoked_root() {
        use crate::task_store::{BotContext, FolderGrant, Message, Snapshot, TaskStore};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let store = TaskStore::in_app_data(root.clone());
        let mut current = Policy {
            ask: true,
            roots: vec![Root {
                path: root.to_string_lossy().into(),
                writable: true,
            }],
        };
        let snapshot = Snapshot {
            model_id: "local".into(),
            credential_target: None,
            system_prompt: String::new(),
            primary_folder: Some(root.clone()),
            grants: vec![FolderGrant {
                directory: root.clone(),
                writable: true,
            }],
            ask_permission: true,
            context_window: 8192,
            output_limit: 4096,
        };
        let chats = ["chat".into()];
        let task = store
            .enqueue(
                &BotContext {
                    bot_id: "bot",
                    chat_ids: &chats,
                    snapshot: &snapshot,
                },
                &Message {
                    chat_id: "chat",
                    request_id: "fixture",
                    text: "neutral permission fixture",
                },
            )
            .unwrap();
        store.claim("bot").unwrap().unwrap();
        let first = store.current_run("bot", &task).unwrap().unwrap();
        let request = store
            .wait_for_permission(first, "check a local grant")
            .unwrap();
        current.roots.clear();
        store.decide(request, None).unwrap();
        let resumed = store.claim("bot").unwrap().unwrap();
        assert_eq!(resumed.task_id, task);
        assert_eq!(resumed.snapshot, snapshot);
        assert!(!folder_allows(&current, &root, true));
    }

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
    fn shared_folder_rechecks_each_bot_before_committing_reviewed_edits() {
        let fixture = tempfile::tempdir().unwrap();
        let file = fixture.path().join("note.txt");
        fs::write(&file, "header\nshared").unwrap();
        let absolute = fs::canonicalize(&file).unwrap();
        let path = clean(absolute.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
        let root = path.parent().unwrap().to_str().unwrap();
        let policy = |writable| Policy {
            ask: true,
            roots: vec![Root {
                path: root.into(),
                writable,
            }],
        };
        let mut owners = HashMap::from([("first", policy(true)), ("second", policy(true))]);
        let lock = Mutex::new(());
        let commit = |owner: &Policy, revision: &str, old: &str, replacement: &str| {
            with_current_policy(
                &lock,
                || {
                    folder_allows(owner, &path, true)
                        .then(|| owner.clone())
                        .ok_or_else(|| "readonly".into())
                },
                |_| {
                    operations::execute(
                        &Call::EditFile {
                            path: path.to_string_lossy().into_owned(),
                            old: old.into(),
                            replacement: replacement.into(),
                        },
                        &path,
                        Some(revision),
                        &HashMap::new(),
                        &|_| false,
                    )
                },
            )
        };
        let first = operations::version(&path).unwrap();
        let second = operations::version(&path).unwrap();
        commit(&owners["first"], &first, "header", "updated").unwrap();
        // The target fragment still matches; only the original revision is stale.
        assert!(commit(&owners["second"], &second, "shared", "lost")
            .unwrap_err()
            .contains("изменился"));
        assert_eq!(fs::read(&file).unwrap(), b"updated\nshared");
        let fresh = operations::version(&path).unwrap();
        owners.insert("second", policy(false));
        assert!(folder_allows(&owners["second"], &path, false));
        assert_eq!(
            commit(&owners["second"], &fresh, "shared", "lost").unwrap_err(),
            "readonly"
        );
        assert_eq!(fs::read(&file).unwrap(), b"updated\nshared");
    }

    #[test]
    fn delete_requires_exact_confirmation_and_current_write_grant() {
        use std::cell::Cell;
        let dir = tempfile::tempdir().unwrap();
        let raw = dir.path().join("fixture.txt");
        fs::write(&raw, "fixture").unwrap();
        let canonical = raw.canonicalize().unwrap();
        let path = clean(canonical.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
        let rw = Cell::new(true);
        let root = path.parent().unwrap().to_string_lossy().into_owned();
        let check = || {
            let p = Policy {
                ask: false,
                roots: vec![Root {
                    path: root.clone(),
                    writable: rw.get(),
                }],
            };
            folder_allows(&p, &path, true)
                .then_some(p)
                .ok_or("RW required".into())
        };
        let lock = Mutex::new(());
        assert!(reviewed_delete(&lock, &path, check, |_| Err("denied".into())).is_err());
        assert!(reviewed_delete(&lock, &path, check, |_| {
            rw.set(false);
            Ok(())
        })
        .is_err());
        assert!(reviewed_delete(&lock, &path, check, |_| panic!("read-only")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"fixture");
        rw.set(true);
        let alias = dir.path().join("alias.txt");
        fs::hard_link(&path, &alias).unwrap();
        assert!(reviewed_delete(&lock, &path, check, |_| panic!("hard link")).is_err());
        fs::remove_file(alias).unwrap();
        fs::write(&path, b"bad\0text").unwrap();
        assert!(reviewed_delete(&lock, &path, check, |_| panic!("binary")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"bad\0text");
        let directory = path.parent().unwrap().join("directory.txt");
        fs::create_dir(&directory).unwrap();
        assert!(paths::ReviewedDelete::prepare(&directory).is_err());
        fs::write(&path, "fixture").unwrap();
        reviewed_delete(&lock, &path, check, |target| {
            assert_eq!(target, path);
            assert!(fs::write(target, "racing edit").is_err());
            Ok(())
        })
        .unwrap();
        assert!(!path.exists());
        assert!(reviewed_delete(&lock, &path, check, |_| panic!("missing")).is_err());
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
            &HashMap::new(),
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
            &HashMap::new(),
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
            &HashMap::new(),
            &|_| true,
        );
        assert!(done.is_ok(), "{done:?}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    }
}

pub(crate) fn write_export_json(path: &Path, data: &[u8]) -> Result<(), String> {
    let path = clean(path.to_str().ok_or("Выберите локальный файл JSON.")?)?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        return Err("Выберите файл с расширением .json.".into());
    }
    // Drive-letter paths can also refer to mapped network shares.
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let root = path.ancestors().last().ok_or("Выберите локальный диск.")?;
    let root: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return Err("Выберите локальный диск.".into());
    }
    paths::Pinned::parent(path)?.write_new(data)
}
