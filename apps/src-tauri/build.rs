use std::{env, fs, path::Path};

// Package discovery happens at build time. The installer still verifies the signed
// catalog and the hash of the exact bytes before any UI may load.
fn index_packages() {
    println!("cargo:rerun-if-changed=../../plugins");
    let mut entries = Vec::new();
    for entry in fs::read_dir("../../plugins").unwrap() {
        let entry = entry.unwrap();
        let file = entry.path().join("package.json");
        if !entry.file_type().unwrap().is_dir() || !file.is_file() {
            continue;
        }
        let id = entry.file_name().into_string().unwrap();
        let path = file.canonicalize().unwrap();
        entries.push(format!("{id:?} => Some(include_bytes!({path:?})),"));
    }
    entries.sort();
    let source = format!("match id {{ {} _ => None }}", entries.join("\n"));
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("bundled.rs"),
        source,
    )
    .unwrap();
}

fn main() {
    index_packages();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        // Tauri links its generated Windows resource only into binary targets.
        // The lib test harness also imports the v6 Common Controls entry points.
        println!(
            "cargo:rustc-link-search=native={}",
            std::env::var("OUT_DIR").unwrap()
        );
    }
    tauri_build::build()
}
