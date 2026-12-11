//! Point-in-time policy result. Any future launch needs a fresh check and verified isolation.
use super::{clean, inside, protected, validate_directory, Policy, Service};
use crate::task_store::{ChatBinding, Snapshot, TaskStore};
use serde::de::{MapAccess, Visitor};
use serde::Deserializer;
use std::{
    collections::HashMap,
    fmt,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

const BLOCKED: &str = "Не удалось подтвердить права задачи на выбранную папку.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    ReadOnly,
    ReadWrite, // Includes deletion.
}

#[derive(Debug)]
pub(crate) struct PreparedFolder {
    pub bot_id: String,
    pub task_id: String,
    pub directory: PathBuf,
    pub mode: Mode,
}

fn directory(raw: &str) -> Result<PathBuf, String> {
    let path = clean(raw)?;
    if path.components().count() < 3 || path.as_os_str() != std::ffi::OsStr::new(raw) {
        return Err(BLOCKED.into());
    }
    validate_directory(&path)?;
    Ok(path)
}

// Only exact assignments can authorize this root. Nested grants cannot be
// represented by a single directory grant, even when their modes agree.
fn assignment(selected: &Path, candidate: &Path) -> Result<bool, String> {
    if selected == candidate {
        Ok(true)
    } else if inside(selected, candidate) || inside(candidate, selected) {
        Err(BLOCKED.into())
    } else {
        Ok(false)
    }
}

fn resolve(
    bot: &str,
    snapshot: &Snapshot,
    registrations: &[(String, String)],
    policies: &HashMap<String, Policy>,
    mode: Mode,
) -> Result<PathBuf, String> {
    let selected = directory(
        snapshot
            .primary_folder
            .as_deref()
            .and_then(Path::to_str)
            .ok_or(BLOCKED)?,
    )?;
    let mut registered = false;
    for (owner, raw) in registrations {
        let exact = assignment(&selected, &directory(raw)?)?;
        if owner == bot {
            if !exact || registered {
                return Err(BLOCKED.into());
            }
            registered = true;
        }
    }

    let allows = |writable| mode == Mode::ReadOnly || writable;
    let mut saved = false;
    for grant in &snapshot.grants {
        let path = directory(grant.directory.to_str().ok_or(BLOCKED)?)?;
        if assignment(&selected, &path)? {
            if saved || !allows(grant.writable) {
                return Err(BLOCKED.into());
            }
            saved = true;
        }
    }
    let mut current = false;
    for (owner, policy) in policies {
        let mut matched = false;
        for root in &policy.roots {
            if assignment(&selected, &directory(&root.path)?)? {
                if matched {
                    return Err(BLOCKED.into());
                }
                matched = true;
                if owner == bot {
                    current = allows(root.writable);
                }
            }
        }
    }
    if registered && saved && current {
        Ok(selected)
    } else {
        Err(BLOCKED.into())
    }
}

// A normal HashMap decoder silently keeps the last of two identical bot keys.
fn read_current(app: &AppHandle) -> Result<HashMap<String, Policy>, String> {
    let raw = std::fs::read(Service::file(app)?).map_err(|_| BLOCKED)?;
    decode_current(&raw)
}

fn decode_current(raw: &[u8]) -> Result<HashMap<String, Policy>, String> {
    struct Policies;
    impl<'de> Visitor<'de> for Policies {
        type Value = HashMap<String, Policy>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("one file policy per bot")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
            let mut policies = HashMap::new();
            while let Some((bot, policy)) = input.next_entry()? {
                if policies.insert(bot, policy).is_some() {
                    return Err(serde::de::Error::custom("duplicate bot policy"));
                }
            }
            Ok(policies)
        }
    }
    let mut json = serde_json::Deserializer::from_slice(raw);
    let policies = (&mut json).deserialize_map(Policies).map_err(|_| BLOCKED)?;
    json.end().map_err(|_| BLOCKED)?;
    Ok(policies)
}

pub(super) fn prepare(
    app: &AppHandle,
    binding: &ChatBinding,
    task_id: &str,
    mode: Mode,
) -> Result<PreparedFolder, String> {
    let service = app.state::<Service>();
    let _guard = service.policy_lock.lock().map_err(|_| BLOCKED)?;
    prepare_locked(app, binding, task_id, mode)
}

fn prepare_locked(
    app: &AppHandle,
    binding: &ChatBinding,
    task_id: &str,
    mode: Mode,
) -> Result<PreparedFolder, String> {
    let (snapshot, registrations) = app
        .state::<TaskStore>()
        .folder_inputs(binding, task_id)
        .map_err(|_| BLOCKED)?;
    let directory = resolve(
        &binding.bot_id,
        &snapshot,
        &registrations,
        &read_current(app)?,
        mode,
    )?;
    if protected(app, &directory) {
        return Err(BLOCKED.into());
    }
    Ok(PreparedFolder {
        bot_id: binding.bot_id.clone(),
        task_id: task_id.into(),
        directory,
        mode,
    })
}

// Advisory within this Service. Dropping the lease releases the reservation,
// including on failed version checks. A lease is never execution authority.
pub(super) struct WriteLease<'a> {
    service: &'a Service,
    directory: PathBuf,
}

impl Drop for WriteLease<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.service.write_folders.lock() {
            active.remove(&self.directory);
        }
    }
}

fn reserve<'a>(
    service: &'a Service,
    directory: PathBuf,
    target: &Path,
    expected: &str,
) -> Result<WriteLease<'a>, String> {
    if !target.starts_with(&directory) || target == directory {
        return Err(BLOCKED.into());
    }
    {
        let mut active = service.write_folders.lock().map_err(|_| BLOCKED)?;
        if active
            .iter()
            .any(|root| inside(root, &directory) || inside(&directory, root))
        {
            return Err("Папка уже занята другой операцией записи.".into());
        }
        active.insert(directory.clone());
    }
    let lease = WriteLease { service, directory };
    if super::operations::version(target)? != expected {
        return Err("Проверенная версия файла изменилась.".into());
    }
    Ok(lease)
}

// The caller supplies the bounded UTF-8 contents previously checked at this
// exact path. Only existing files are supported. No read route takes a lease.
pub(super) fn preflight_edit<'a>(
    app: &'a AppHandle,
    binding: &ChatBinding,
    task: &str,
    target: &str,
    expected: &str,
) -> Result<WriteLease<'a>, String> {
    let service = app.state::<Service>().inner();
    let _guard = service.policy_lock.lock().map_err(|_| BLOCKED)?;
    let folder = prepare_locked(app, binding, task, Mode::ReadWrite)?;
    let path = clean(target)?;
    if path.as_os_str() != std::ffi::OsStr::new(target) || protected(app, &path) {
        return Err(BLOCKED.into());
    }
    reserve(service, folder.directory, &path, expected)
}

// Host-only entry point. The durable folder records preparation, never authority.
pub(super) fn prepare_dependency(
    app: &AppHandle,
    binding: &ChatBinding,
    task: &str,
) -> Result<(), String> {
    let prepared = prepare(app, binding, task, Mode::ReadWrite)?;
    app.state::<TaskStore>()
        .record_dependency_folder(binding, task, &prepared.directory)
        .map_err(|_| BLOCKED.to_owned())
}

// No isolation verifier or executor exists on this route.
fn evaluate(record_matches: bool, current_folder: Result<PathBuf, String>) -> Result<(), String> {
    current_folder?;
    if !record_matches {
        return Err(BLOCKED.into());
    }
    Err("Изоляция запуска не подтверждена.".into())
}

pub(super) fn evaluate_dependency(
    app: &AppHandle,
    binding: &ChatBinding,
    task: &str,
    record: &str,
) -> Result<(), String> {
    let matches = app
        .state::<TaskStore>()
        .dependency_record_matches(binding, task, record)
        .map_err(|_| BLOCKED)?;
    let current = prepare(app, binding, task, Mode::ReadWrite).map(|prepared| prepared.directory);
    evaluate(matches, current)
}

#[cfg(test)]
#[path = "../../../../tests/native-folder-preparation.rs"]
mod tests;
