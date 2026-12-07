//! A profile and the canonical base URL uniquely identify a Windows credential.
//! No command returns the credential to the webview.
use super::server::Server;
use super::Result;
use serde::Deserialize;
use tauri::AppHandle;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyAction {
    Exists,
    Save,
    Remove,
}

fn target(app: &AppHandle, endpoint: &str) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA256, endpoint.as_bytes());
    let suffix: String = hash
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("SimpleHarness/{}/{}", app.config().identifier, suffix)
}

#[tauri::command]
pub fn chat_key(
    app: AppHandle,
    action: KeyAction,
    server: String,
    api_key: Option<String>,
) -> Result<bool> {
    let server = Server::compatible(&server, api_key)?;
    let name = target(&app, server.endpoint());
    match action {
        KeyAction::Exists => Ok(vault::read(&name)?.is_some()),
        KeyAction::Save => {
            vault::save(&name, server.key().ok_or("Введите ключ API.")?)?;
            Ok(true)
        }
        KeyAction::Remove => {
            vault::remove(&name)?;
            Ok(false)
        }
    }
}

pub(super) fn load(app: &AppHandle, endpoint: &str) -> Result<String> {
    vault::read(&target(app, endpoint))?
        .ok_or_else(|| "Сохранённый ключ недоступен. Введите его заново.".into())
}

#[cfg(windows)]
mod vault {
    use super::Result;
    use windows_sys::Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*};
    const FAILED: &str = "Не удалось обратиться к диспетчеру учётных данных Windows.";

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn missing() -> bool {
        std::io::Error::last_os_error().raw_os_error() == Some(ERROR_NOT_FOUND as i32)
    }

    pub(super) fn read(name: &str) -> Result<Option<String>> {
        let mut ptr = std::ptr::null_mut();
        let name = wide(name);
        // CredReadW owns the single returned allocation until CredFree.
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                return if missing() {
                    Ok(None)
                } else {
                    Err(FAILED.into())
                };
            }
            let record = &*ptr;
            let key = if record.CredentialBlob.is_null()
                || record.CredentialBlobSize > CRED_MAX_CREDENTIAL_BLOB_SIZE
            {
                None
            } else {
                let bytes = std::slice::from_raw_parts(
                    record.CredentialBlob,
                    record.CredentialBlobSize as usize,
                );
                std::str::from_utf8(bytes).ok().map(str::to_owned)
            };
            CredFree(ptr.cast());
            key.map(Some).ok_or_else(|| FAILED.into())
        }
    }

    pub(super) fn save(name: &str, key: &str) -> Result<()> {
        let mut name = wide(name);
        let mut user = wide("Simple Harness");
        let record = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            TargetName: name.as_mut_ptr(),
            UserName: user.as_mut_ptr(),
            CredentialBlob: key.as_ptr().cast_mut(),
            CredentialBlobSize: key.len() as u32,
            ..Default::default()
        };
        // CredWriteW copies the input synchronously. All fields above outlive the call.
        if unsafe { CredWriteW(&record, 0) } == 0 {
            return Err(FAILED.into());
        }
        Ok(())
    }

    pub(super) fn remove(name: &str) -> Result<()> {
        let name = wide(name);
        if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 && !missing() {
            return Err(FAILED.into());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod vault {
    use super::Result;
    const UNSUPPORTED: &str = "Хранение ключей доступно в Windows.";
    pub(super) fn read(_: &str) -> Result<Option<String>> {
        Ok(None)
    }
    pub(super) fn save(_: &str, _: &str) -> Result<()> {
        Err(UNSUPPORTED.into())
    }
    pub(super) fn remove(_: &str) -> Result<()> {
        Err(UNSUPPORTED.into())
    }
}
