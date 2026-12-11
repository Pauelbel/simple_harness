use super::paths;

#[test]
fn rejects_aliases_devices_and_relative_components() {
    for name in [
        r"C:\folder\..\outside",
        r"C:\folder\hello:stream",
        r"C:\folder\COM1.txt",
        r"C:\folder\SHORT~1",
        r"C:\folder\tail.",
        r"\\.\PhysicalDrive0",
        r"C:relative",
    ] {
        assert!(paths::clean(name).is_err(), "{name}");
    }
    let root = paths::clean(r"C:\x\safe").unwrap();
    assert!(paths::inside(
        &paths::clean(r"C:\x\safe\file.txt").unwrap(),
        &root
    ));
    assert!(!paths::inside(
        &paths::clean(r"C:\x\safe-extra\file.txt").unwrap(),
        &root
    ));
}
#[test]
fn checks_real_windows_handles_and_hard_link_count() {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };
    let temp = std::env::temp_dir().join(format!(
        "harness-fs-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&temp).unwrap();
    let folder = temp.join("folder");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("note.txt");
    fs::write(&file, b"fixture").unwrap();
    let absolute = fs::canonicalize(&file).unwrap();
    let absolute = absolute.to_str().unwrap().trim_start_matches(r"\\?\");
    let clean = paths::clean(absolute).unwrap();
    paths::validate_directory(clean.parent().unwrap()).unwrap();
    {
        let pinned = paths::Pinned::parent(clean.clone()).unwrap();
        assert!(pinned.file(false).is_ok());
        assert!(fs::rename(&folder, temp.join("renamed")).is_err());
    }
    let link = folder.join("copy.txt");
    fs::hard_link(&file, &link).unwrap();
    let pinned = paths::Pinned::parent(clean).unwrap();
    assert!(pinned.file(false).is_err());
    drop(pinned);
    assert_eq!(fs::read(&file).unwrap(), b"fixture");
    fs::remove_file(link).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(folder).unwrap();
    fs::remove_dir(temp).unwrap();
}
