use crate::{
    models::{model_request, ModelAction, ModelReply},
    transport::{http_client, read_response},
    validation::{b64, hex_digest, label_ok, parse_version},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager, State};

pub fn handle(invoke: tauri::ipc::Invoke<tauri::Wry>) -> bool {
    let handle: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        plugin_models_offer,
        plugin_models_current,
        plugin_models_install,
        plugin_models_enable,
        plugin_models_remove,
        plugin_models_request,
    ];
    handle(invoke)
}

const SIGNING_CONTEXT: &[u8] = b"my-simple-ai:plugin-catalog:v2\0";
const CATALOG: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/heads/master/plugins/catalog-v2.signed.json";
const TAGS: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags";
const MAX_DOWNLOAD: usize = 64 * 1024;
const MAX_STORE: usize = 192 * 1024;
const BAD_SIGNATURE: &str = "Не удалось проверить подпись каталога плагинов.";
const BAD_PACKAGE: &str = "Пакет «Модели» повреждён или несовместим с приложением.";
const STORAGE_ERROR: &str = "Не удалось обратиться к хранилищу плагина «Модели».";
const NOT_ENABLED: &str = "Сначала подключите плагин «Модели» в настройках.";
type Result<T> = std::result::Result<T, String>;

#[derive(Default)]
pub struct ModelsHost(Mutex<()>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Catalog {
    schema_version: u32,
    plugins: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    version: String,
    sha256: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Tab {
    label: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Descriptor {
    api_version: u32,
    id: String,
    version: String,
    settings_tab: Tab,
    capabilities: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredPackage {
    enabled: bool,
    catalog: String,
    package: String,
}

#[derive(Serialize)]
pub struct Installed {
    version: String,
    enabled: bool,
    tab: Tab,
}

fn pkg_url(version: &str) -> Result<String> {
    parse_version(version).ok_or(BAD_PACKAGE)?;
    Ok(format!(
        "{TAGS}/plugin-models-v{version}/plugins/models/plugin.json"
    ))
}

fn trusted_key() -> Result<Vec<u8>> {
    let raw = option_env!("MSA_MODELS_CATALOG_PUBLIC_KEY").and_then(|v| b64(v, 32));
    raw.filter(|v| v.len() == 32)
        .ok_or_else(|| "В этой сборке не настроен доверенный ключ каталога.".into())
}

fn catalog_entry(key: &[u8], raw: &[u8]) -> Result<Option<Entry>> {
    if raw.len() > MAX_DOWNLOAD {
        return Err(BAD_SIGNATURE.into());
    }
    let envelope: Envelope = serde_json::from_slice(raw).map_err(|_| BAD_SIGNATURE)?;
    let payload = b64(&envelope.payload, 32 * 1024).ok_or(BAD_SIGNATURE)?;
    let signature = b64(&envelope.signature, 64).ok_or(BAD_SIGNATURE)?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&[SIGNING_CONTEXT, payload.as_slice()].concat(), &signature)
        .map_err(|_| BAD_SIGNATURE)?;
    let catalog: Catalog = serde_json::from_slice(&payload).map_err(|_| BAD_PACKAGE)?;
    if catalog.schema_version != 2 || catalog.plugins.len() > 24 {
        return Err(BAD_PACKAGE.into());
    }
    let mut found = None;
    for item in catalog.plugins {
        if item.id != "models" {
            continue;
        }
        if found.is_some()
            || parse_version(&item.version).is_none()
            || item.sha256.len() != 64
            || !item
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(BAD_PACKAGE.into());
        }
        found = Some(item);
    }
    Ok(found)
}

fn verify_package(key: &[u8], envelope: &[u8], raw: &[u8]) -> Result<Descriptor> {
    let item = catalog_entry(key, envelope)?.ok_or(BAD_PACKAGE)?;
    if raw.len() > MAX_DOWNLOAD || hex_digest(raw) != item.sha256 {
        return Err("Не удалось проверить контрольную сумму пакета «Модели».".into());
    }
    let data: Descriptor = serde_json::from_slice(raw).map_err(|_| BAD_PACKAGE)?;
    if data.api_version != 1
        || data.id != item.id
        || data.version != item.version
        || data.capabilities != ["models.local"]
        || !label_ok(&data.settings_tab.label, 48)
        || !label_ok(&data.settings_tab.description, 240)
    {
        return Err(BAD_PACKAGE.into());
    }
    Ok(data)
}

fn load_install(file: &Path, key: &[u8]) -> Result<Option<(StoredPackage, Installed)>> {
    let input = match fs::File::open(file) {
        Ok(input) => input,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(STORAGE_ERROR.into()),
    };
    let mut raw = Vec::new();
    input
        .take((MAX_STORE + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| STORAGE_ERROR)?;
    if raw.len() > MAX_STORE {
        return Err(BAD_PACKAGE.into());
    }
    let record: StoredPackage = serde_json::from_slice(&raw).map_err(|_| BAD_PACKAGE)?;
    let envelope = b64(&record.catalog, MAX_DOWNLOAD).ok_or(BAD_PACKAGE)?;
    let package = b64(&record.package, MAX_DOWNLOAD).ok_or(BAD_PACKAGE)?;
    let verified = verify_package(key, &envelope, &package)?;
    let info = Installed {
        version: verified.version,
        enabled: record.enabled,
        tab: verified.settings_tab,
    };
    Ok(Some((record, info)))
}

fn require_enabled(file: &Path, key: &[u8]) -> Result<()> {
    match load_install(file, key)? {
        Some((_, info)) if info.enabled => Ok(()),
        _ => Err(NOT_ENABLED.into()),
    }
}

fn app_file(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map(|root| root.join("plugins").join("models.package.json"))
        .map_err(|_| STORAGE_ERROR.into())
}

async fn download(url: &str) -> Result<Vec<u8>> {
    let response = http_client(false, 10)?
        .get(url)
        .send()
        .await
        .map_err(|_| "Не удалось подключиться к GitHub.")?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(
            "GitHub не нашёл каталог или пакет «Модели». Попробуйте обновить список позже.".into(),
        );
    }
    read_response(response, MAX_DOWNLOAD, "GitHub").await
}

#[tauri::command]
pub async fn plugin_models_offer() -> Result<Option<String>> {
    let key = trusted_key()?;
    let envelope = download(CATALOG).await?;
    Ok(catalog_entry(&key, &envelope)?.map(|e| e.version))
}

#[tauri::command]
pub fn plugin_models_current(
    app: AppHandle,
    host: State<'_, ModelsHost>,
) -> Result<Option<Installed>> {
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    let file = app_file(&app)?;
    if !file.try_exists().map_err(|_| STORAGE_ERROR)? {
        return Ok(None);
    }
    Ok(load_install(&file, &trusted_key()?)?.map(|(_, info)| info))
}

#[tauri::command]
pub async fn plugin_models_install(
    app: AppHandle,
    host: State<'_, ModelsHost>,
    version: String,
) -> Result<Installed> {
    let url = pkg_url(&version)?;
    let key = trusted_key()?;
    let envelope = download(CATALOG).await?;
    if catalog_entry(&key, &envelope)?.is_none_or(|e| e.version != version) {
        return Err("Предложение изменилось. Обновите список плагинов.".into());
    }
    let raw = download(&url).await?;
    let file = app_file(&app)?;
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    commit_install(&file, &key, &envelope, &raw)
}

fn commit_install(file: &Path, key: &[u8], envelope: &[u8], raw: &[u8]) -> Result<Installed> {
    let descriptor = verify_package(key, envelope, raw)?;
    if let Some((_, existing)) = load_install(file, key)? {
        if parse_version(&descriptor.version) <= parse_version(&existing.version) {
            return Err("Уже установлена эта или более новая версия «Моделей».".into());
        }
    }
    let record = StoredPackage {
        enabled: true,
        catalog: STANDARD.encode(envelope),
        package: STANDARD.encode(raw),
    };
    crate::storage::write_app_json(file, &record).map_err(|_| STORAGE_ERROR)?;
    Ok(Installed {
        version: descriptor.version,
        enabled: true,
        tab: descriptor.settings_tab,
    })
}

#[tauri::command]
pub fn plugin_models_enable(
    app: AppHandle,
    host: State<'_, ModelsHost>,
    enabled: bool,
) -> Result<Installed> {
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    let file = app_file(&app)?;
    let (mut record, mut info) = load_install(&file, &trusted_key()?)?.ok_or(NOT_ENABLED)?;
    record.enabled = enabled;
    crate::storage::write_app_json(&file, &record).map_err(|_| STORAGE_ERROR)?;
    info.enabled = enabled;
    Ok(info)
}

#[tauri::command]
pub fn plugin_models_remove(app: AppHandle, host: State<'_, ModelsHost>) -> Result<()> {
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    match fs::remove_file(app_file(&app)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(STORAGE_ERROR.into()),
    }
}

#[tauri::command]
pub async fn plugin_models_request(
    app: AppHandle,
    host: State<'_, ModelsHost>,
    action: ModelAction,
    server: String,
    model: Option<String>,
) -> Result<ModelReply> {
    {
        let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
        require_enabled(&app_file(&app)?, &trusted_key()?)?;
    }
    model_request(action, &server, model.as_deref()).await
}

#[cfg(test)]
#[path = "../../../tests/native-models-host.rs"]
mod tests;
