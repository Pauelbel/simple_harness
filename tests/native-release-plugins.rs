use super::assets::asset_route;
use super::*;
use crate::validation::hex_digest;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::json;
use std::{fs, path::Path};

const PUBLISHED_IDS: [&str; 3] = ["models", "chat", "memory"];

fn test_key() -> Ed25519KeyPair {
    let bytes = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(bytes.as_ref()).unwrap()
}

fn sign_catalog(key: &Ed25519KeyPair, entries: &[serde_json::Value]) -> Vec<u8> {
    let payload = serde_json::to_vec(&json!({"schemaVersion": 3, "plugins": entries})).unwrap();
    let signed = key.sign(&[CONTEXT, payload.as_slice()].concat());
    serde_json::to_vec(&json!({
        "payload": STANDARD.encode(payload), "signature": STANDARD.encode(signed.as_ref())
    }))
    .unwrap()
}

fn fixture(id: &str, version: &str) -> (Vec<u8>, serde_json::Value) {
    let package = serde_json::to_vec(&json!({
        "apiVersion": 1, "id": id, "version": version,
        "script": "document.getElementById('app').textContent='ok';", "style": "button{}", "files": {}
    })).unwrap();
    let offer = json!({"id": id, "version": version, "sha256": hex_digest(&package),
        "label": id, "description": "Fixture plugin"});
    (package, offer)
}

#[test]
fn each_release_verifies_offline_and_a_copy_cannot_activate_another_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let signer = test_key();
    let key = signer.public_key().as_ref();
    for id in PUBLISHED_IDS {
        let file = dir.path().join(id);
        let (bytes, entry) = fixture(id, "1.3.0");
        let envelope = sign_catalog(&signer, &[entry]);
        let current = commit(&file, id, key, &envelope, &bytes).unwrap();
        assert!(current.enabled);
        assert_eq!(current.version, "1.3.0");
        assert_eq!(load(&file, id, key).unwrap().unwrap().package.id, id);
        assert!(load(&file, "another-id", key).is_err());
        assert!(load(&file, id, &[0; 32]).is_err());
        assert!(commit(&file, id, key, &envelope, b"tampered").is_err());
        assert!(commit(&file, id, key, &envelope, &bytes).is_err());
        assert!(set_enabled(&file, id, key, false).is_ok());
        let (new, entry) = fixture(id, "1.3.1");
        let updated = sign_catalog(&signer, &[entry]);
        assert!(!commit(&file, id, key, &updated, &new).unwrap().enabled);
        assert!(commit(&file, id, key, &envelope, &bytes).is_err());
        assert!(set_enabled(&file, id, key, true).unwrap().enabled);
        assert_eq!(load(&file, id, key).unwrap().unwrap().info.version, "1.3.1");
    }
}

#[test]
fn signed_data_still_must_match_safe_ids_versions_and_file_names() {
    let signer = test_key();
    let key = signer.public_key().as_ref();
    let (bytes, entry) = fixture("chat", "1.3.0");
    assert!(entries(key, &sign_catalog(&signer, &[entry.clone(), entry.clone()])).is_err());
    for (field, invalid) in [
        ("id", "../chat"),
        ("id", "con"),
        ("id", "com1"),
        ("id", "Models"),
        ("version", "1.3.0/extra"),
        ("sha256", "abcd"),
    ] {
        let mut bad = entry.clone();
        bad[field] = json!(invalid);
        assert!(entries(key, &sign_catalog(&signer, &[bad])).is_err());
    }
    for id in PUBLISHED_IDS {
        let (mut pkg, mut offer) = fixture(id, "1.3.0");
        let mut value: serde_json::Value = serde_json::from_slice(&pkg).unwrap();
        value["files"]["../../outside.py"] = json!("foreign");
        pkg = serde_json::to_vec(&value).unwrap();
        offer["sha256"] = json!(hex_digest(&pkg));
        assert!(verify(id, key, &sign_catalog(&signer, &[offer]), &pkg).is_err());
    }
    assert!(verify("models", key, &sign_catalog(&signer, &[entry]), &bytes).is_err());
}

#[test]
fn only_the_three_explicit_ui_assets_have_routes() {
    assert_eq!(
        asset_route("/models/index.html"),
        Some(("models", "index.html"))
    );
    for path in [
        "/models/runner.py",
        "/models/../chat/plugin.js",
        "/chat/plugin.js/index.html",
        "/chat/%2e%2e/plugin.js",
        "/CHAT/plugin.css",
        "/con/index.html",
        "/models/",
    ] {
        assert_eq!(asset_route(path), None, "{path}");
    }
    // Parsing an asset name grants no access: even a valid route requires a signed receipt.
    assert_eq!(
        asset_route("/reading-list/index.html"),
        Some(("reading-list", "index.html"))
    );
    assert_eq!(asset_route("/../plugin.js"), None);
}

#[test]
fn offline_sidebar_discovers_signed_plugins_from_their_own_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let signer = test_key();
    let key = signer.public_key().as_ref();
    let mut offers = Vec::new();
    let mut packages = Vec::new();
    for id in PUBLISHED_IDS {
        let (bytes, entry) = fixture(id, "1.3.0");
        offers.push(entry);
        packages.push((id, bytes));
    }
    let envelope = sign_catalog(&signer, &offers);
    for (id, bytes) in packages {
        commit(
            &receipt_file(dir.path(), id).unwrap(),
            id,
            key,
            &envelope,
            &bytes,
        )
        .unwrap();
    }
    fs::write(dir.path().join("unverified.json"), b"broken").unwrap();
    let installed = installed_in(dir.path(), key).unwrap();
    assert_eq!(installed.len(), 3);
    assert!(installed
        .iter()
        .any(|entry| entry.id == "chat" && entry.enabled));
}

#[test]
fn repair_and_confirmed_removal_only_touch_the_selected_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let keypair = test_key();
    let key = keypair.public_key().as_ref();
    let file = receipt_file(dir.path(), "chat").unwrap();
    let sibling = receipt_file(dir.path(), "memory").unwrap();
    let data = dir.path().join("notes.md");
    fs::write(&sibling, b"other-plugin").unwrap();
    fs::write(&data, b"existing-note").unwrap();
    fs::write(&file, b"damaged").unwrap();
    let (bytes, entry) = fixture("chat", "1.3.0");
    let envelope = sign_catalog(&keypair, &[entry]);
    assert!(commit(&file, "chat", key, &envelope, b"bad").is_err());
    assert_eq!(fs::read(&file).unwrap(), b"damaged");
    assert!(
        commit(&file, "chat", key, &envelope, &bytes)
            .unwrap()
            .enabled
    );
    assert!(remove_receipt(dir.path(), "../notes.md").is_err());
    remove_receipt(dir.path(), "chat").unwrap();
    remove_receipt(dir.path(), "chat").unwrap();
    assert!(load(&file, "chat", key).unwrap().is_none());
    assert_eq!(fs::read(&sibling).unwrap(), b"other-plugin");
    assert_eq!(fs::read(&data).unwrap(), b"existing-note");
}

#[test]
fn signed_interface_can_register_a_workspace_but_cannot_inject_markup_or_write_outside_it() {
    let signer = test_key();
    let key = signer.public_key().as_ref();
    let id = "chat";
    let (bytes, mut offer) = fixture(id, "1.3.0");
    let mut package: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    package["apiVersion"] = json!(2);
    package["sidebar"] = json!({
        "iconPath": "M3 5h18v16H3z", "target": "workspace", "provides": [], "uses": []
    });
    let mut accepts = |value: &serde_json::Value| {
        let bytes = serde_json::to_vec(value).unwrap();
        offer["sha256"] = json!(hex_digest(&bytes));
        verify(id, key, &sign_catalog(&signer, &[offer.clone()]), &bytes).is_ok()
    };
    assert!(accepts(&package));
    for (field, bad) in [
        ("target", "notes"),
        ("iconPath", "M0 0<script>"),
        ("worker", "../outside.py"),
    ] {
        let mut modified = package.clone();
        modified["sidebar"][field] = json!(bad);
        assert!(!accepts(&modified));
    }
    package["files"]["worker.py"] = json!("print(1)");
    assert!(!accepts(&package));
    package["sidebar"]["worker"] = json!("worker.py");
    assert!(!accepts(&package));
}

#[test]
fn native_installer_accepts_every_published_file_and_reopens_it_offline() {
    let dir = tempfile::tempdir().unwrap();
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let envelope = fs::read(packages.join("catalog-desktop.signed.json")).unwrap();
    let key = trusted_key().unwrap();
    for id in PUBLISHED_IDS {
        let bytes = fs::read(packages.join(id).join("package.json")).unwrap();
        let file = receipt_file(dir.path(), id).unwrap();
        assert!(commit(&file, id, &key, &envelope, &bytes).unwrap().enabled);
        let checked = load(&file, id, &key).unwrap().unwrap();
        assert_eq!(checked.info.id, id);
        assert!(!checked.package.style.is_empty());
    }
}

#[test]
fn obsolete_packages_cannot_be_installed_or_appear_in_a_mixed_catalog() {
    let signer = test_key();
    let key = signer.public_key().as_ref();
    let (bytes, old) = fixture("autotests", "1.2.0");
    let (chat, previous) = fixture("chat", "1.2.0");
    let (_, models) = fixture("models", "1.1.0");
    let signed = sign_catalog(&signer, &[old, previous, models]);
    assert!(verify("autotests", key, &signed, &bytes).is_err());
    assert!(verify("chat", key, &signed, &chat).is_err());
    assert!(entries(key, &signed)
        .unwrap()
        .iter()
        .all(|e| supported(&e.id)));
    assert!(receipt_file(Path::new("."), "autotests").is_err());
    assert!(asset_route("/autotests/plugin.js").is_none());
}

#[test]
fn independent_package_uses_the_same_signature_and_activation_checks() {
    let dir = tempfile::tempdir().unwrap();
    let signer = test_key();
    let key = signer.public_key().as_ref();
    let id = "reading-list";
    assert!(bundled(id).is_none());
    let file = receipt_file(dir.path(), id).unwrap();
    let (raw, mut offer) = fixture(id, "1.0.0");
    let mut pkg: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    pkg["apiVersion"] = json!(2);
    pkg["sidebar"] = json!({"iconPath":"M0 0L2 2","target":"workspace","uses":[],"provides":[]});
    let bytes = serde_json::to_vec(&pkg).unwrap();
    offer["sha256"] = json!(hex_digest(&bytes));
    let catalog = sign_catalog(&signer, &[offer]);
    let source =
        json!({"id":id,"catalog":STANDARD.encode(&catalog),"package":STANDARD.encode(&bytes)});
    let (name, envelope, contents) = file_package(&source.to_string()).unwrap();
    assert_eq!(name, id);
    let envelope = envelope.expect("signed catalog from the file");
    assert!(commit(&file, id, &[0; 32], &envelope, &contents).is_err());
    assert!(!file.exists());
    commit(&file, id, key, &envelope, &contents).unwrap();
    assert_eq!(installed_in(dir.path(), key).unwrap()[0].id, id);
    assert!(active_at(dir.path(), id, key).is_ok());
    set_enabled(&file, id, key, false).unwrap();
    assert!(active_at(dir.path(), id, key).is_err());
    assert!(active_at(dir.path(), "unknown", key).is_err());
}
