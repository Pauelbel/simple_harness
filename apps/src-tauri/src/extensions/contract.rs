use super::{Result, BAD_CATALOG, BAD_PACKAGE, MAX_CATALOG, MAX_PACKAGE};
use crate::validation::{b64, hex_digest, label_ok, parse_version};
use ring::signature;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const MAX_CATALOG_ENTRIES: usize = 64;
pub(super) const BUNDLED_CATALOG: &[u8] =
    include_bytes!("../../../../plugins/catalog-desktop.signed.json");
pub(super) fn bundled(id: &str) -> Option<&'static [u8]> {
    include!(concat!(env!("OUT_DIR"), "/bundled.rs"))
}

#[derive(Deserialize)]
struct Compatibility {
    retired: HashSet<String>,
    minimum: BTreeMap<String, [u16; 3]>,
    legacy: BTreeMap<String, PluginInterface>,
    attachments: BTreeMap<String, String>,
}

fn policy() -> &'static Compatibility {
    static POLICY: std::sync::OnceLock<Compatibility> = std::sync::OnceLock::new();
    POLICY.get_or_init(|| {
        serde_json::from_str(include_str!("../../../../plugins/compatibility.json"))
            .expect("valid plugin compatibility rules")
    })
}

pub(super) fn supported(id: &str) -> bool {
    validate_id(id).is_ok() && !policy().retired.contains(id)
}

pub(super) fn obsolete(offer: &Offer) -> bool {
    policy()
        .minimum
        .get(&offer.id)
        .is_some_and(|min| parse_version(&offer.version) < Some(*min))
}

pub(super) const CONTEXT: &[u8] = b"my-simple-ai:plugin-catalog:v3\0";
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
    plugins: Vec<Offer>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub(super) id: String,
    pub(super) version: String,
    sha256: String,
    label: String,
    description: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PluginInterface {
    icon_path: String,
    target: String,
    pub(crate) provides: Vec<String>,
    pub(crate) uses: Vec<String>,
}

impl PluginInterface {
    fn valid(&self) -> bool {
        matches!(self.target.as_str(), "settings" | "workspace")
            && self.icon_path.starts_with(['M', 'm'])
            && self.icon_path.len() <= 2048
            && self
                .icon_path
                .bytes()
                .all(|b| b.is_ascii_digit() || b"MmLlHhVvCcSsQqTtAaZz., -".contains(&b))
            && self
                .provides
                .iter()
                .chain(&self.uses)
                .all(|name| validate_id(name).is_ok())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Package {
    api_version: u32,
    pub(crate) sidebar: Option<PluginInterface>,
    pub(super) id: String,
    pub(super) version: String,
    pub(super) script: String,
    pub(super) style: String,
    files: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct Installed {
    pub(super) id: String,
    pub(super) version: String,
    label: String,
    description: String,
    pub(super) enabled: bool,
    sidebar: Option<PluginInterface>,
}

impl Offer {
    pub(super) fn installed(self, enabled: bool, sidebar: Option<PluginInterface>) -> Installed {
        Installed {
            id: self.id,
            version: self.version,
            label: self.label,
            description: self.description,
            enabled,
            sidebar,
        }
    }
}

fn validate_id(id: &str) -> Result<()> {
    if id.len() > 40
        || !id.starts_with(|c: char| c.is_ascii_lowercase())
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || matches!(id, "con" | "aux" | "nul" | "prn")
        || (id.len() == 4
            && (id.starts_with("com") || id.starts_with("lpt"))
            && id.as_bytes()[3].is_ascii_digit())
    {
        return Err(BAD_PACKAGE.into());
    }
    Ok(())
}

pub(super) fn trusted_key() -> Result<Vec<u8>> {
    b64(
        include_str!("../../../../plugins/catalog-publisher.pub").trim(),
        32,
    )
    .filter(|key| key.len() == 32)
    .ok_or_else(|| BAD_CATALOG.into())
}

pub(super) fn entries(key: &[u8], envelope: &[u8]) -> Result<Vec<Offer>> {
    if envelope.len() > MAX_CATALOG {
        return Err(BAD_CATALOG.into());
    }
    let envelope: Envelope = serde_json::from_slice(envelope).map_err(|_| BAD_CATALOG)?;
    let payload = b64(&envelope.payload, 32 * 1024).ok_or(BAD_CATALOG)?;
    let signature = b64(&envelope.signature, 64).ok_or(BAD_CATALOG)?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&[CONTEXT, payload.as_slice()].concat(), &signature)
        .map_err(|_| BAD_CATALOG)?;
    let catalog: Catalog = serde_json::from_slice(&payload).map_err(|_| BAD_CATALOG)?;
    if catalog.schema_version != 3 || catalog.plugins.len() > MAX_CATALOG_ENTRIES {
        return Err(BAD_CATALOG.into());
    }
    let mut ids = HashSet::new();
    for offer in &catalog.plugins {
        if validate_id(&offer.id).is_err()
            || !ids.insert(&offer.id)
            || parse_version(&offer.version).is_none()
            || !label_ok(&offer.label, 48)
            || !label_ok(&offer.description, 240)
            || offer.sha256.len() != 64
            || !offer
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(BAD_CATALOG.into());
        }
    }
    Ok(catalog
        .plugins
        .into_iter()
        .filter(|offer| supported(&offer.id))
        .collect())
}

pub(super) fn authenticated_offer(
    id: &str,
    key: &[u8],
    catalog: &[u8],
    bytes: &[u8],
) -> Result<Offer> {
    let offer = entries(key, catalog)?
        .into_iter()
        .find(|e| e.id == id)
        .ok_or(BAD_PACKAGE)?;
    if bytes.len() > MAX_PACKAGE || hex_digest(bytes) != offer.sha256 {
        return Err(
            "Контрольная сумма пакета не совпадает. Обновите каталог и скачайте пакет снова."
                .into(),
        );
    }
    Ok(offer)
}

pub(super) fn verify(
    id: &str,
    key: &[u8],
    catalog: &[u8],
    bytes: &[u8],
) -> Result<(Offer, Package)> {
    let offer = authenticated_offer(id, key, catalog, bytes)?;
    if obsolete(&offer) {
        return Err(BAD_PACKAGE.into());
    }
    validate_package(offer, bytes)
}

pub(super) fn validate_package(offer: Offer, bytes: &[u8]) -> Result<(Offer, Package)> {
    let mut pkg: Package = serde_json::from_slice(bytes).map_err(|_| BAD_PACKAGE)?;
    if !matches!(pkg.api_version, 1 | 2)
        || pkg.id != offer.id
        || !pkg.files.is_empty()
        || pkg.version != offer.version
        || pkg.script.trim().is_empty()
    {
        return Err(BAD_PACKAGE.into());
    }
    if pkg.api_version == 2 {
        if !pkg.sidebar.as_ref().is_some_and(|ui| ui.valid()) {
            return Err(BAD_PACKAGE.into());
        }
    } else {
        if pkg.sidebar.is_some() {
            return Err(BAD_PACKAGE.into());
        }
        pkg.sidebar = Some(policy().legacy.get(&pkg.id).cloned().ok_or(BAD_PACKAGE)?);
    }
    if policy().attachments.get(&pkg.id) == Some(&pkg.version) {
        let ui = pkg.sidebar.as_mut().ok_or(BAD_PACKAGE)?;
        if !ui.uses.iter().any(|s| s == "images") {
            ui.uses.push("images".into());
        }
    }
    Ok((offer, pkg))
}
