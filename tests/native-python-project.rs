use super::*;
#[test]
fn wheel_is_project_local_and_can_be_reused_after_install() {
    let project = tempfile::tempdir().unwrap();
    let full = fs::canonicalize(project.path()).unwrap();
    let path = clean(full.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
    let name = "fixture-1.0-py3-none-any.whl";
    let data = b"PK\x03\x04fixture";
    assert!(install(&path, name, data, &|_| false).is_err());
    install(&path, name, data, &|_| true).unwrap();
    install(&path, name, data, &|_| true).unwrap();
    assert!(install(&path, name, b"new", &|_| true).is_err());
    let stage = tempfile::tempdir().unwrap();
    copy_packages(&path, stage.path(), &|_| true).unwrap();
    assert_eq!(fs::read(stage.path().join(name)).unwrap(), data);
}
