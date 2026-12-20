use super::*;

fn fixture() -> (tempfile::TempDir, Store, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let store = Store::new(root.join("memory-root.json"), root.join("memories"));
    let notes = root.join("notes");
    fs::create_dir(&notes).unwrap();
    (temp, store, notes)
}

#[test]
fn legacy_files_import_once_as_markdown_without_overwriting_existing_facts() {
    let (temp, store, notes) = fixture();
    let root = notes.join(MEMORY_FOLDER);
    fs::create_dir(&store.legacy).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("USER.md"), "Своя запись").unwrap();
    fs::write(store.legacy.join("USER.md"), "Старая").unwrap();
    let old = "Один\r\n§\r\nДва";
    fs::write(store.legacy.join("MEMORY.md"), old).unwrap();
    let file = store
        .document(&notes, Some(&root), None, Target::Memory, false)
        .unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), "Один\n\nДва");
    assert_eq!(
        fs::read_to_string(store.legacy.join("MEMORY.md")).unwrap(),
        old
    );
    assert_eq!(
        fs::read_to_string(root.join("USER.md")).unwrap(),
        "Своя запись"
    );
    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    let fresh = store
        .document(&other, None, None, Target::Memory, false)
        .unwrap();
    assert_eq!(read(&fresh).unwrap(), None);
    assert!(store
        .document(&other, Some(&root), None, Target::Memory, true)
        .is_err());
}

#[test]
fn session_paths_are_isolated_and_stale_changes_never_overwrite_an_external_edit() {
    let (_temp, store, notes) = fixture();
    let document = |session| {
        store
            .document(&notes, None, session, Target::User, true)
            .unwrap()
    };
    let first = document(Some("first-1"));
    assert_eq!(first, notes.join(".memory/sessions/first-1/USER.md"));
    save(&first, Some(""), "Пункт 1\n\nПункт 2").unwrap();
    assert_eq!(read(&document(None)).unwrap(), None);
    assert_eq!(read(&document(Some("second"))).unwrap(), None);
    fs::write(&first, "Изменено в редакторе").unwrap();
    assert_eq!(
        save(&first, Some("Пункт 1\n\nПункт 2"), "Замена").unwrap_err(),
        CHANGED
    );
    assert_eq!(
        read(&first).unwrap().as_deref(),
        Some("Изменено в редакторе")
    );
    for bad in [
        "", "/", "../other", "s\\x", "NUL", "con", "com1", "c:test", ".memory", "a.key",
    ] {
        assert!(store
            .document(&notes, None, Some(bad), Target::User, true)
            .is_err());
    }
}

#[test]
fn only_a_picked_folder_can_be_set_and_resets_follow_the_current_library() {
    let (temp, store, notes) = fixture();
    let other = temp.path().join("custom");
    fs::create_dir(&other).unwrap();
    let selection = store.pick(&other).unwrap();
    assert!(!selection.exists());
    assert!(store.set(&notes, Some(other.clone())).is_err());
    assert!(!selection.exists());
    let selected = store.pick(&other).unwrap();
    let root = store.set(&notes, Some(selected.clone())).unwrap();
    assert!(root.custom && root.path.is_dir());
    assert_eq!(root.path, selected);
    assert_eq!(store.pick(&selected).unwrap(), selected);
    let reopened = Store::new(store.preferences.clone(), store.legacy.clone());
    assert_eq!(reopened.root(&notes).unwrap().path, selected);
    let file = reopened
        .document(&notes, Some(&selected), None, Target::User, true)
        .unwrap();
    save(&file, Some(""), "Своя папка").unwrap();
    assert_eq!(reopened.root(&other).unwrap().path, selected);
    let reset = reopened.set(&notes, None).unwrap();
    assert!(!reset.custom);
    assert_eq!(reset.path, notes.join(MEMORY_FOLDER));
    assert!(reopened
        .document(&notes, Some(&selected), None, Target::User, true)
        .is_err());
    assert_eq!(read(&file).unwrap().as_deref(), Some("Своя папка"));
    assert!(!notes.join(".memory/USER.md").exists());
    for reserved in [".trash", ".assets", ".git", ".memory/sessions"] {
        let folder = notes.join(reserved);
        fs::create_dir_all(&folder).unwrap();
        assert!(store.pick(&folder).is_err());
    }
}

#[test]
fn a_missing_base_or_a_file_instead_of_a_directory_is_not_recreated() {
    let (temp, store, notes) = fixture();
    let missing = temp.path().join("moved");
    assert!(store
        .document(&missing, None, None, Target::User, true)
        .is_err());
    assert!(!missing.exists());
    fs::write(notes.join(MEMORY_FOLDER), "Существующий файл").unwrap();
    assert!(store
        .document(&notes, None, None, Target::User, true)
        .is_err());
}

#[test]
fn limits_count_unicode_characters_and_malformed_settings_never_fall_back_to_notes() {
    for (target, limit) in [(Target::User, 1375), (Target::Memory, 2200)] {
        assert!(target.validate(&"😊".repeat(limit)).is_ok());
        assert!(target.validate(&"я".repeat(limit + 1)).is_err());
    }
    let (_temp, store, notes) = fixture();
    fs::write(&store.preferences, "{bad").unwrap();
    assert!(store
        .document(&notes, None, None, Target::User, true)
        .is_err());
    assert!(!notes.join(MEMORY_FOLDER).exists());
}

#[test]
fn moving_a_custom_memory_folder_requires_a_new_selection() {
    let (temp, store, notes) = fixture();
    let other = temp.path().join("custom");
    fs::create_dir(&other).unwrap();
    let selected = store.pick(&other).unwrap();
    store.set(&notes, Some(selected.clone())).unwrap();
    fs::rename(&selected, other.join("moved")).unwrap();
    assert!(store
        .document(&notes, Some(&selected), None, Target::Memory, true)
        .is_err());
    assert!(!selected.exists());
    assert!(!notes.join(MEMORY_FOLDER).exists());
}

#[test]
fn linked_session_directories_cannot_redirect_a_write() {
    let (temp, store, notes) = fixture();
    let root = notes.join(MEMORY_FOLDER);
    fs::create_dir(&root).unwrap();
    let link = root.join("sessions");
    #[cfg(windows)]
    if let Err(error) = std::os::windows::fs::symlink_dir(temp.path(), &link) {
        if error.raw_os_error() == Some(1314) {
            return;
        } // Unprivileged symlinks are disabled.
        panic!("{error}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(temp.path(), &link).unwrap();
    assert!(store
        .document(&notes, None, Some("linked"), Target::User, true)
        .is_err());
    assert!(!temp.path().join("linked").exists());
}
