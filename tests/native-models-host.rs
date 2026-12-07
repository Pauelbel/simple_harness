use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

fn fixture() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let descriptor = br#"{"apiVersion":1,"id":"models","version":"0.1.0","settingsTab":{"label":"Models","description":"Local model"},"capabilities":["models.local"]}"#.to_vec();
    let payload = serde_json::to_vec(&serde_json::json!({
        "schemaVersion": 2, "plugins": [{"id":"models","version":"0.1.0","sha256":hex_digest(&descriptor)}],
    })).unwrap();
    let doc = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
    let sig = key.sign(&[SIGNING_CONTEXT, payload.as_slice()].concat());
    let envelope = serde_json::to_vec(&serde_json::json!({
        "payload": STANDARD.encode(payload), "signature": STANDARD.encode(sig.as_ref())
    }))
    .unwrap();
    (key.public_key().as_ref().to_vec(), envelope, descriptor)
}

#[test]
fn signed_descriptor_does_not_activate_when_altered_or_signed_by_another_key() {
    let (key, envelope, mut descriptor) = fixture();
    let installed = verify_package(&key, &envelope, &descriptor).unwrap();
    assert_eq!(installed.version, "0.1.0");
    assert!(verify_package(&[0; 32], &envelope, &descriptor).is_err());
    descriptor.push(b' ');
    assert!(verify_package(&key, &envelope, &descriptor).is_err());
}

#[test]
fn installation_survives_restart_but_disabled_and_tampered_state_cannot_connect() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("models.package.json");
    let (key, envelope, descriptor) = fixture();
    assert!(load_install(&file, &key).unwrap().is_none());
    let mut invalid = descriptor.clone();
    invalid.push(b' ');
    assert!(commit_install(&file, &key, &envelope, &invalid).is_err());
    assert!(!file.exists());
    let info = commit_install(&file, &key, &envelope, &descriptor).unwrap();
    assert_eq!(info.version, "0.1.0");
    assert!(require_enabled(&file, &key).is_ok());
    let original = fs::read(&file).unwrap();
    assert!(commit_install(&file, &key, &envelope, &invalid).is_err());
    assert!(commit_install(&file, &key, &envelope, &descriptor).is_err());
    assert_eq!(fs::read(&file).unwrap(), original);
    let mut state: StoredPackage = serde_json::from_slice(&original).unwrap();
    state.enabled = false;
    crate::storage::write_app_json(&file, &state).unwrap();
    assert!(require_enabled(&file, &key).is_err());
    state.enabled = true;
    state.package = STANDARD.encode("tampered");
    crate::storage::write_app_json(&file, &state).unwrap();
    assert!(require_enabled(&file, &key).is_err());
}

#[test]
#[ignore = "read-only smoke against a public GitHub tag; opt in"]
fn live_tag_download_uses_native_transport() {
    let url = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags/v1.0.0/plugins/catalog.json";
    let bytes = tauri::async_runtime::block_on(download(url)).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["schemaVersion"], 1);
}
