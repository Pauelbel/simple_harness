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
        .document(&notes, Some(&root), Target::Memory, false)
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
    let fresh = store.document(&other, None, Target::Memory, false).unwrap();
    assert_eq!(read(&fresh).unwrap(), None);
    assert!(store
        .document(&other, Some(&root), Target::Memory, true)
        .is_err());
}

#[test]
fn legacy_session_requests_cannot_fall_back_to_shared_memory() {
    assert!(require_shared_memory(None).is_ok());
    for session in ["first-1", "second", "", "../other"] {
        assert!(require_shared_memory(Some(session))
            .unwrap_err()
            .contains("сеансов"));
    }
}

#[test]
fn shared_documents_never_import_or_modify_private_session_files() {
    let (_temp, store, notes) = fixture();
    let root = notes.join(MEMORY_FOLDER);
    let private = root.join("sessions/first-1");
    let legacy = store.legacy.join("sessions/second");
    fs::create_dir_all(&private).unwrap();
    fs::create_dir_all(&legacy).unwrap();
    fs::write(private.join("USER.md"), "Личное").unwrap();
    fs::write(legacy.join("MEMORY.md"), "Прежний сеанс").unwrap();
    fs::write(private.join("MEMORY.md"), [0xff]).unwrap();
    for (target, name) in [(Target::User, "USER.md"), (Target::Memory, "MEMORY.md")] {
        let file = store.document(&notes, Some(&root), target, false).unwrap();
        assert_eq!(file, root.join(name));
        assert_eq!(read(&file).unwrap(), None);
        let shared = store.document(&notes, Some(&root), target, true).unwrap();
        assert_eq!(shared, file);
        save(&shared, Some(""), "Общая запись").unwrap();
        assert_eq!(read(&file).unwrap().as_deref(), Some("Общая запись"));
    }
    assert_eq!(
        fs::read_to_string(private.join("USER.md")).unwrap(),
        "Личное"
    );
    assert_eq!(fs::read(private.join("MEMORY.md")).unwrap(), [0xff]);
    assert_eq!(
        fs::read_to_string(legacy.join("MEMORY.md")).unwrap(),
        "Прежний сеанс"
    );
}

#[test]
fn shared_writes_leave_external_edits_intact_and_create_no_session_tree() {
    let (_temp, store, notes) = fixture();
    let file = store.document(&notes, None, Target::User, true).unwrap();
    save(&file, Some(""), "Пункт 1\n\nПункт 2").unwrap();
    assert!(!notes.join(".memory/sessions").exists());
    fs::write(&file, "Изменено в редакторе").unwrap();
    assert_eq!(
        save(&file, Some("Пункт 1\n\nПункт 2"), "Замена").unwrap_err(),
        CHANGED
    );
    assert_eq!(
        read(&file).unwrap().as_deref(),
        Some("Изменено в редакторе")
    );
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
        .document(&notes, Some(&selected), Target::User, true)
        .unwrap();
    save(&file, Some(""), "Своя папка").unwrap();
    assert_eq!(reopened.root(&other).unwrap().path, selected);
    let reset = reopened.set(&notes, None).unwrap();
    assert!(!reset.custom);
    assert_eq!(reset.path, notes.join(MEMORY_FOLDER));
    assert!(reopened
        .document(&notes, Some(&selected), Target::User, true)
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
    assert!(store.document(&missing, None, Target::User, true).is_err());
    assert!(!missing.exists());
    fs::write(notes.join(MEMORY_FOLDER), "Существующий файл").unwrap();
    assert!(store.document(&notes, None, Target::User, true).is_err());
}

#[test]
fn limits_count_unicode_characters_and_full_documents_round_trip() {
    let (_temp, store, notes) = fixture();
    for (target, limit) in [(Target::User, 8_000), (Target::Memory, 16_000)] {
        let content = "😊".repeat(limit);
        target.validate(&content).unwrap();
        let file = store.document(&notes, None, target, true).unwrap();
        save(&file, Some(""), &content).unwrap();
        assert_eq!(read(&file).unwrap().as_ref(), Some(&content));
        assert!(target.validate(&(content + "я")).is_err());
    }
}

#[test]
fn malformed_settings_never_fall_back_to_notes() {
    let (_temp, store, notes) = fixture();
    fs::write(&store.preferences, "{bad").unwrap();
    assert!(store.document(&notes, None, Target::User, true).is_err());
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
        .document(&notes, Some(&selected), Target::Memory, true)
        .is_err());
    assert!(!selected.exists());
    assert!(!notes.join(MEMORY_FOLDER).exists());
}

#[test]
fn linked_memory_directories_cannot_redirect_reads_or_writes() {
    let (temp, store, notes) = fixture();
    let root = notes.join(MEMORY_FOLDER);
    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd.exe")
        .current_dir(&notes)
        .args(["/d", "/c", "mklink", "/J", ".memory", "..\\other"])
        .output()
        .unwrap()
        .status
        .success());
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, &root).unwrap();
    assert!(root.is_dir());
    for writing in [false, true] {
        assert!(store.document(&notes, None, Target::User, writing).is_err());
    }
    assert!(!other.join("USER.md").exists());
}
