pub mod actions;
pub mod assets;
mod contract;
mod store;

use crate::{
    transport::{http_client, read_response},
    validation::{b64, parse_version},
};
use contract::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, Weak},
};
use store::*;
use tauri::{AppHandle, State};

const CATALOG: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/heads/master/plugins/catalog-desktop.signed.json";
const TAGS: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags";
const MAX_CATALOG: usize = 64 * 1024;
const MAX_PACKAGE: usize = 2 * 1024 * 1024;
const MAX_RECEIPT: usize = (MAX_PACKAGE.div_ceil(3) + MAX_CATALOG.div_ceil(3)) * 4 + 128;
const BAD_CATALOG: &str =
    "Не удалось проверить подписанный каталог плагинов. Обновите список и повторите.";
const BAD_PACKAGE: &str =
    "Пакет плагина повреждён или несовместим. Обновите список и повторите установку.";
const STORAGE: &str =
    "Не удалось прочитать или сохранить пакет. Проверьте доступ к папке данных приложения.";
const INACTIVE: &str = "Сначала подключите плагин в настройках.";
const CHANGED: &str = "Плагин изменился во время установки. Обновите список и повторите.";
type Result<T> = std::result::Result<T, String>;

// Concurrent downloads share a token. A successful mutation invalidates it for that ID only.
#[derive(Default)]
pub struct ReleasePlugins(Mutex<BTreeMap<String, Weak<()>>>);

impl ReleasePlugins {
    fn pending(&self) -> Result<MutexGuard<'_, BTreeMap<String, Weak<()>>>> {
        self.0.lock().map_err(|_| STORAGE.into())
    }

    fn begin(&self, id: &str) -> Result<Arc<()>> {
        if !supported(id) {
            return Err(BAD_PACKAGE.into());
        }
        let mut pending = self.pending()?;
        pending.retain(|_, token| token.strong_count() > 0);
        if let Some(token) = pending.get(id).and_then(Weak::upgrade) {
            return Ok(token);
        }
        let token = Arc::new(());
        pending.insert(id.to_owned(), Arc::downgrade(&token));
        Ok(token)
    }
}

async fn download(url: &str, limit: usize) -> Result<Vec<u8>> {
    let response = http_client(false, 20)?.get(url).send().await.map_err(|_| {
        "Не удалось подключиться к GitHub. Проверьте сеть и обновите список плагинов."
    })?;
    read_response(response, limit, "Каталог плагинов GitHub").await
}

// A response that arrived from GitHub must pass verification even if a bundled
// catalog is available. The fallback covers only an unavailable remote catalog.
async fn catalog_source() -> Result<Vec<u8>> {
    let response = match http_client(false, 10)?.get(CATALOG).send().await {
        Ok(response) if response.status().is_success() => response,
        _ => return Ok(BUNDLED_CATALOG.to_vec()),
    };
    let envelope = read_response(response, MAX_CATALOG, "Каталог плагинов GitHub").await?;
    let offers = entries(&trusted_key()?, &envelope)?;
    if offers.iter().any(obsolete) {
        return Ok(BUNDLED_CATALOG.to_vec());
    }
    Ok(envelope)
}

#[tauri::command]
pub async fn release_offers() -> Result<Vec<Offer>> {
    entries(&trusted_key()?, &catalog_source().await?)
}

#[tauri::command]
pub fn release_current(app: AppHandle) -> Result<Vec<Installed>> {
    installed_in(&directory(&app)?, &trusted_key()?)
}

#[tauri::command]
pub async fn release_install(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    id: String,
    version: String,
) -> Result<Installed> {
    let start = host.begin(&id)?;
    parse_version(&version).ok_or(BAD_PACKAGE)?;
    let key = trusted_key()?;
    let envelope = catalog_source().await?;
    if !entries(&key, &envelope)?
        .iter()
        .any(|e| e.id == id && e.version == version)
    {
        return Err(CHANGED.into());
    }
    if let Some(bytes) = bundled(&id).filter(|data| verify(&id, &key, &envelope, data).is_ok()) {
        return finish_install(&app, &host, &id, start, &key, &envelope, bytes);
    }
    let url = format!("{TAGS}/plugin-{id}-v{version}/plugins/{id}/package.json");
    let bytes = download(&url, MAX_PACKAGE).await?;
    finish_install(&app, &host, &id, start, &key, &envelope, &bytes)
}

// External files can carry their own catalog. Plain packages use the built-in
// or current publisher catalog, preserving independent updates.
fn file_package(source: &str) -> Result<(String, Option<Vec<u8>>, Vec<u8>)> {
    if source.len() > MAX_RECEIPT + 128 {
        return Err(BAD_PACKAGE.into());
    }
    #[derive(serde::Deserialize)]
    struct Header {
        id: String,
        catalog: Option<String>,
        package: Option<String>,
    }
    let header: Header = serde_json::from_str(source).map_err(|_| BAD_PACKAGE)?;
    if !supported(&header.id) {
        return Err(BAD_PACKAGE.into());
    }
    let (catalog, bytes) = match (header.catalog, header.package) {
        (Some(catalog), Some(bytes)) => (
            Some(b64(&catalog, MAX_CATALOG).ok_or(BAD_CATALOG)?),
            b64(&bytes, MAX_PACKAGE).ok_or(BAD_PACKAGE)?,
        ),
        (None, None) if source.len() <= MAX_PACKAGE => (None, source.as_bytes().to_vec()),
        _ => return Err(BAD_PACKAGE.into()),
    };
    Ok((header.id, catalog, bytes))
}

#[tauri::command]
pub async fn release_install_file(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    source: String,
) -> Result<Installed> {
    let (id, catalog, bytes) = file_package(&source)?;
    let start = host.begin(&id)?;
    let key = trusted_key()?;
    let envelope = match catalog {
        Some(catalog) => catalog,
        None if bundled(&id) == Some(bytes.as_slice()) => BUNDLED_CATALOG.to_vec(),
        None => catalog_source().await?,
    };
    finish_install(&app, &host, &id, start, &key, &envelope, &bytes)
}

fn finish_install(
    app: &AppHandle,
    host: &ReleasePlugins,
    id: &str,
    start: Arc<()>,
    key: &[u8],
    envelope: &[u8],
    bytes: &[u8],
) -> Result<Installed> {
    let mut pending = host.pending()?;
    if !pending
        .get(id)
        .is_some_and(|token| token.ptr_eq(&Arc::downgrade(&start)))
    {
        return Err(CHANGED.into());
    }
    let result = commit(
        &receipt_file(&directory(app)?, id)?,
        id,
        key,
        envelope,
        bytes,
    )?;
    pending.remove(id);
    Ok(result)
}

#[tauri::command]
pub fn release_enable(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    id: String,
    enabled: bool,
) -> Result<Installed> {
    let mut pending = host.pending()?;
    let info = set_enabled(
        &receipt_file(&directory(&app)?, &id)?,
        &id,
        &trusted_key()?,
        enabled,
    )?;
    pending.remove(&id);
    Ok(info)
}

#[tauri::command]
pub fn release_remove(app: AppHandle, host: State<'_, ReleasePlugins>, id: String) -> Result<()> {
    let mut pending = host.pending()?;
    remove_receipt(&directory(&app)?, &id)?;
    pending.remove(&id);
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/native-release-plugins.rs"]
mod tests;
