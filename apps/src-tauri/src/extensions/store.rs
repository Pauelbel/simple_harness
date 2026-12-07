use super::{
    contract::*, Result, BAD_PACKAGE, INACTIVE, MAX_CATALOG, MAX_PACKAGE, MAX_RECEIPT, STORAGE,
};
use crate::{
    storage::write_app_json,
    validation::{b64, parse_version},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    enabled: bool,
    catalog: String,
    package: String,
}

pub(super) struct Checked {
    receipt: Receipt,
    pub(super) info: Installed,
    pub(super) package: Package,
}

pub(super) fn directory(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map(|p| p.join("plugins").join("packages-v3"))
        .map_err(|_| STORAGE.into())
}

pub(super) fn receipt_file(dir: &Path, id: &str) -> Result<PathBuf> {
    if !supported(id) {
        return Err(BAD_PACKAGE.into());
    }
    Ok(dir.join(format!("{id}.json")))
}

pub(super) fn load(file: &Path, id: &str, key: &[u8]) -> Result<Option<Checked>> {
    let input = match fs::File::open(file) {
        Ok(input) => input,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(STORAGE.into()),
    };
    let mut raw = Vec::new();
    input
        .take((MAX_RECEIPT + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| STORAGE)?;
    if raw.len() > MAX_RECEIPT {
        return Err(BAD_PACKAGE.into());
    }
    let receipt: Receipt = serde_json::from_slice(&raw).map_err(|_| BAD_PACKAGE)?;
    let envelope = b64(&receipt.catalog, MAX_CATALOG).ok_or(BAD_PACKAGE)?;
    let bytes = b64(&receipt.package, MAX_PACKAGE).ok_or(BAD_PACKAGE)?;
    let offer = authenticated_offer(id, key, &envelope, &bytes)?;
    // Retain the previous activation state, but never execute an obsolete chat bundle.
    let (offer, package) = if obsolete(&offer) {
        verify(id, key, BUNDLED_CATALOG, bundled(id).ok_or(BAD_PACKAGE)?)?
    } else {
        validate_package(offer, &bytes)?
    };
    Ok(Some(Checked {
        info: offer.installed(receipt.enabled, package.sidebar.clone()),
        receipt,
        package,
    }))
}

pub(super) fn commit(
    file: &Path,
    id: &str,
    key: &[u8],
    envelope: &[u8],
    bytes: &[u8],
) -> Result<Installed> {
    let (offer, package) = verify(id, key, envelope, bytes)?;
    let enabled = match load(file, id, key) {
        Ok(Some(prior)) => {
            if parse_version(&offer.version) <= parse_version(&prior.info.version) {
                return Err("Уже установлена эта или более новая версия плагина.".into());
            }
            prior.info.enabled
        }
        Ok(None) => true,
        Err(error) if error == STORAGE => return Err(error),
        // A newly authenticated install can repair a damaged receipt. Plugin data lives separately.
        Err(_) => true,
    };
    let receipt = Receipt {
        enabled,
        catalog: STANDARD.encode(envelope),
        package: STANDARD.encode(bytes),
    };
    write_app_json(file, &receipt).map_err(|_| STORAGE)?;
    Ok(offer.installed(enabled, package.sidebar))
}

pub(super) fn set_enabled(file: &Path, id: &str, key: &[u8], enabled: bool) -> Result<Installed> {
    let mut checked = load(file, id, key)?.ok_or(INACTIVE)?;
    checked.receipt.enabled = enabled;
    write_app_json(file, &checked.receipt).map_err(|_| STORAGE)?;
    checked.info.enabled = enabled;
    Ok(checked.info)
}

pub(crate) fn enabled_package(app: &AppHandle, id: &str) -> Result<Package> {
    active_at(&directory(app)?, id, &trusted_key()?)
}

pub(super) fn active_at(dir: &Path, id: &str, key: &[u8]) -> Result<Package> {
    let file = receipt_file(dir, id)?;
    load(&file, id, key)?
        .filter(|v| v.info.enabled)
        .map(|v| v.package)
        .ok_or_else(|| INACTIVE.into())
}

pub(super) fn installed_in(dir: &Path, key: &[u8]) -> Result<Vec<Installed>> {
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(STORAGE.into()),
    };
    let mut installed = Vec::new();
    for file in files {
        let file = file.map_err(|_| STORAGE)?;
        let path = file.path();
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_none_or(|ext| ext != "json")
            || !supported(id)
            || !file.file_type().map_err(|_| STORAGE)?.is_file()
        {
            continue;
        }
        match load(&path, id, key) {
            Ok(Some(checked)) => installed.push(checked.info),
            Ok(None) => (),
            // Keep the remaining verified tabs accessible. A fresh install repairs a damaged receipt.
            Err(error) => eprintln!("Cannot load plugin {id}: {error}"),
        }
    }
    installed.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(installed)
}

pub(super) fn remove_receipt(dir: &Path, id: &str) -> Result<()> {
    match fs::remove_file(receipt_file(dir, id)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(STORAGE.into()),
    }
}
