use std::{env, fs, path::Path, process::Command};

fn prepare_core() {
    println!("cargo:rerun-if-changed=../../core");
    println!("cargo:rerun-if-changed=../../scripts/package-core.py");
    println!("cargo:rerun-if-env-changed=HARNESS_BUILD_PYTHON");
    let python = env::var_os("HARNESS_BUILD_PYTHON").unwrap_or_else(|| "python".into());
    let status = Command::new(python)
        .args([
            "-I",
            "-S",
            "../../scripts/package-core.py",
            "target/agent-runtime",
        ])
        .status()
        .expect("Install Windows x64 CPython 3.11+ to build the agent runtime");
    assert!(status.success(), "Cannot package the Windows agent runtime");
}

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
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        prepare_core();
        println!("cargo:rerun-if-changed=browser-report.cjs");
        println!("cargo:rerun-if-changed=../../scripts/package-browser.mjs");
        println!("cargo:rerun-if-changed=../package-lock.json");
        assert!(Command::new("node")
            .arg("../../scripts/package-browser.mjs")
            .status()
            .expect("Node is required to package the browser report")
            .success());
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        if std::env::var("PROFILE").as_deref() == Ok("debug") {
            // The desktop executable links the rlib. Keep GNU's debug cdylib from auto-exporting
            // dependency symbols and exceeding the Windows DLL export table limit.
            println!("cargo:rustc-link-arg-cdylib=-Wl,--exclude-all-symbols");
        }
        // Tauri links its generated Windows resource only into binary targets.
        // The lib test harness also imports the v6 Common Controls entry points.
        println!(
            "cargo:rustc-link-search=native={}",
            std::env::var("OUT_DIR").unwrap()
        );
    }
    tauri_build::build()
}
