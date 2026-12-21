use super::{checked_folder, delete_note_file, safe_note_path, scan_library};
use crate::settings::{default_library, stored_notes_root, write_notes_root};
use std::path::Path;

#[test]
fn moving_a_folder_externally_leaves_no_stale_folder_to_trash_or_recreate() {
    use super::{save_note_at, trash_folder_at};
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("Old/Child")).unwrap();
    fs::write(root.join("Old/Child/Note.md"), "Before").unwrap();
    let original = scan_library(root).unwrap();
    fs::rename(root.join("Old"), root.join("New")).unwrap();
    let error = trash_folder_at(root, "Old/Child").unwrap_err();
    assert!(error.contains("перемещены или удалены"));
    assert!(save_note_at(root, &original.notes[0].path, "Draft", "Before").is_err());
    assert!(!root.join("Old").exists());
    assert!(!root.join(".trash").exists());
    let updated = scan_library(root).unwrap();
    assert_eq!(updated.notes[0].path, "New/Child/Note.md");
    assert_eq!(updated.notes[0].excerpt, "Before");
    assert!(scan_library(&root.join("Old")).is_err());
    assert!(!root.join("Old").exists());
}

#[test]
fn saves_require_the_last_read_version_and_recovery_copies_never_overwrite() {
    use super::{create_note_at, save_note_at};
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let initial = create_note_at(root, "Note", "", None).unwrap();
    let file = root.join(&initial.path);
    save_note_at(root, &initial.path, "AAAA", "# Note\n").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "AAAA");
    fs::write(&file, "BBBB").unwrap();
    assert!(save_note_at(root, &initial.path, "Draft", "AAAA").is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "BBBB");
    let copy = create_note_at(root, "Copy", "", Some("Draft".into())).unwrap();
    assert!(create_note_at(root, "Copy", "", Some("Other".into())).is_err());
    assert_eq!(fs::read_to_string(root.join(copy.path)).unwrap(), "Draft");
    fs::remove_file(&file).unwrap();
    assert!(save_note_at(root, &initial.path, "Draft", "BBBB").is_err());
    assert!(!file.exists());
}

#[test]
fn saved_note_summaries_match_the_next_library_scan() {
    use super::{create_note_at, save_note_at};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("Work")).unwrap();
    let note = create_note_at(root, "Plan", "Work", None).unwrap();
    let mut previous = String::from("# Plan\n");
    for text in [
        format!(
            "## Подзаголовок\n  Первое\t{}\r\n# Итог\r\n",
            "я".repeat(130)
        ),
        String::from("Без заголовка"),
    ] {
        let saved = save_note_at(root, &note.path, &text, &previous).unwrap();
        let listed = scan_library(root).unwrap().notes.pop().unwrap();
        assert_eq!(saved.path, listed.path);
        assert_eq!(saved.title, listed.title);
        assert_eq!(saved.excerpt, listed.excerpt);
        previous = text;
    }
}

#[test]
fn memory_files_are_not_notes_and_external_memory_folders_protect_their_parents() {
    use super::{
        checked_existing_note, create_note_at, move_folder_at, rename_folder_at, rename_note_at,
        save_note_at, trash_folder_at,
    };
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("Project/Nested")).unwrap();
    fs::create_dir_all(root.join("Other")).unwrap();
    fs::write(root.join("Project/Visible.md"), "Note").unwrap();
    assert_eq!(scan_library(root).unwrap().notes.len(), 1);
    for folder in [".memory", "Project/Nested/.MeMoRy"] {
        let relative = format!("{folder}/sessions/one.md");
        let absolute = root.join(&relative);
        fs::create_dir_all(absolute.parent().unwrap()).unwrap();
        fs::write(&absolute, "Private").unwrap();
        assert!(scan_library(absolute.parent().unwrap()).is_err());
        assert!(checked_folder(root, folder).is_err());
        assert!(checked_existing_note(root, &relative).is_err());
        assert!(create_note_at(root, "Test", folder, None).is_err());
        assert!(save_note_at(root, &relative, "Draft", "Private").is_err());
        assert!(delete_note_file(root, &relative).is_err());
        assert!(rename_note_at(root, &relative, "Test").is_err());
        assert_eq!(fs::read_to_string(absolute).unwrap(), "Private");
    }
    let tree = scan_library(root).unwrap();
    assert_eq!(tree.notes.len(), 1);
    assert_eq!(tree.notes[0].path, "Project/Visible.md");
    assert_eq!(tree.folders.len(), 3);
    assert!(rename_folder_at(root, "Other", ".MEMORY").is_err());
    assert!(move_folder_at(root, "Project", "Other").is_err());
    assert!(rename_folder_at(root, "Project/Nested", "Moved").is_err());
    assert!(trash_folder_at(root, "Project")
        .unwrap_err()
        .contains(".memory"));
    assert!(!root.join(".trash").exists());
    assert!(root
        .join("Project/Nested/.MeMoRy/sessions/one.md")
        .is_file());
    assert!(rename_folder_at(root, "Other", "Moved").is_ok());
}

#[test]
fn default_library_prefers_an_existing_my_simple_ai_folder_without_moving_notes() {
    let documents = tempfile::tempdir().unwrap();
    let new = documents.path().join("Simple Harness/notes");
    assert_eq!(default_library(documents.path()).unwrap(), new);
    let old = documents.path().join("My Simple AI/notes");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("saved.md"), "still here").unwrap();
    assert_eq!(default_library(documents.path()).unwrap(), old);
    assert!(!new.exists());
    assert_eq!(
        std::fs::read_to_string(old.join("saved.md")).unwrap(),
        "still here"
    );
}

#[test]
fn deletes_only_the_selected_markdown_file_in_the_library() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("notes");
    std::fs::create_dir_all(root.join("project")).unwrap();
    let selected = root.join("project/selected.md");
    let remaining = root.join("project/remaining.md");
    let outside = temporary.path().join("outside.md");
    for path in [&selected, &remaining, &outside] {
        std::fs::write(path, "# Note").unwrap();
    }
    assert!(delete_note_file(&root, "../outside.md").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&remaining, root.join("alias.md")).unwrap();
        assert!(delete_note_file(&root, "alias.md").is_err());
    }
    delete_note_file(&root, "project/selected.md").unwrap();
    assert!(!selected.exists());
    assert!(remaining.is_file());
    assert!(outside.is_file());
}

#[test]
fn library_omits_git_metadata_and_keeps_other_hidden_note_folders() {
    let library = tempfile::tempdir().unwrap();
    let root = library.path();
    for path in [
        ".git/internal.md",
        "Project/.git/internal.md",
        ".drafts/note.md",
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "# Note").unwrap();
    }

    let library = scan_library(root).unwrap();
    assert!(library.folders.contains(&".drafts".into()));
    assert!(library.folders.contains(&"Project".into()));
    assert_eq!(library.folders.len(), 2);
    assert_eq!(library.notes.len(), 1);
    assert_eq!(library.notes[0].path, ".drafts/note.md");
}

#[test]
fn invalid_utf8_in_one_note_does_not_hide_the_library() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("broken.md"), [0xff]).unwrap();
    std::fs::write(
        directory.path().join("good.md"),
        "# Heading\n Hello   world",
    )
    .unwrap();
    let library = scan_library(directory.path()).unwrap();
    let good = library
        .notes
        .iter()
        .find(|note| note.path == "good.md")
        .unwrap();
    assert_eq!(good.title, "Heading");
    assert_eq!(good.excerpt, "Hello world");
    let broken = library
        .notes
        .iter()
        .find(|note| note.path == "broken.md")
        .unwrap();
    assert_eq!(broken.title, "broken");
    assert!(broken.excerpt.is_empty());
}

#[test]
fn preview_finds_a_late_heading_and_limits_unicode_by_character() {
    let directory = tempfile::tempdir().unwrap();
    let note = directory.path().join("draft.md");
    let paragraph = "я".repeat(116);
    std::fs::write(
        &note,
        format!("## Subtitle\n  Всё\t{paragraph} лишнее\n# Title\n"),
    )
    .unwrap();
    let (heading, excerpt) = crate::library::read_preview(&note).unwrap();
    assert_eq!(heading.as_deref(), Some("Title"));
    assert_eq!(excerpt, format!("Всё {paragraph}"));
}

#[test]
fn reserved_library_directories_are_excluded_from_direct_access() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for folder in ["nested/.git", ".assets"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        assert!(checked_folder(root, folder).is_err());
        assert!(safe_note_path(root, &format!("{folder}/note.md")).is_err());
    }
    assert!(safe_note_path(root, ".drafts/note.md").is_ok());
}

#[test]
fn saves_and_replaces_the_configured_note_folder() {
    let temporary = tempfile::tempdir().unwrap();
    let file = temporary.path().join("settings").join("notes-root.json");
    assert_eq!(stored_notes_root(&file), None);
    let first = temporary.path().join("Первая папка");
    let second = temporary.path().join("Вторая папка");
    for root in [&first, &second] {
        write_notes_root(&file, root).unwrap();
        assert_eq!(stored_notes_root(&file).as_ref(), Some(root));
    }
}

#[test]
fn note_paths_are_relative_markdown_files() {
    let root = Path::new("notes");
    assert!(safe_note_path(root, "folder/note.md").is_ok());
    assert!(safe_note_path(root, "folder/note.MD").is_ok());
    assert!(safe_note_path(root, "../secret.md").is_err());
    assert!(safe_note_path(root, "/absolute.md").is_err());
    assert!(safe_note_path(root, "script.py").is_err());
}

#[test]
fn folder_paths_resolve_existing_directories_inside_the_library() {
    let library = tempfile::tempdir().unwrap();
    let root = library.path().join("notes");
    std::fs::create_dir_all(root.join("Идеи/Проекты")).unwrap();
    assert_eq!(
        checked_folder(&root, "").unwrap(),
        root.canonicalize().unwrap()
    );
    assert!(checked_folder(&root, "Идеи/Проекты").is_ok());
    for folder in ["../", "/tmp", "Идеи/../", "Идеи\\Проекты", "Нет папки"] {
        assert!(checked_folder(&root, folder).is_err(), "{folder}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(library.path(), root.join("outside")).unwrap();
        assert!(checked_folder(&root, "outside").is_err());
    }
}

#[test]
fn notebook_names_preserve_contents_without_overwriting() {
    use super::{rename_folder_at, rename_note_at, trash_folder_at};
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("Old/Child")).unwrap();
    fs::write(root.join("Old/Child/Before.md"), "# Before\r\n\r\nBody\r\n").unwrap();
    fs::write(root.join("Old/Child/Existing.md"), "Protected").unwrap();
    assert!(rename_note_at(root, "Old/Child/Before.md", "Existing").is_err());
    assert_eq!(
        fs::read_to_string(root.join("Old/Child/Existing.md")).unwrap(),
        "Protected"
    );
    let (note, content) = rename_note_at(root, "Old/Child/Before.md", "After").unwrap();
    assert_eq!(note.path, "Old/Child/After.md");
    assert_eq!(content, "# After\r\n\r\nBody\r\n");
    assert!(!root.join("Old/Child/Before.md").exists());
    assert!(rename_folder_at(root, "Old", ".trash").is_err());
    assert!(trash_folder_at(root, "").is_err());
    assert_eq!(rename_folder_at(root, "Old", "New").unwrap(), "New");
    trash_folder_at(root, "New").unwrap();
    assert!(scan_library(root).unwrap().notes.is_empty());
    let entry = fs::read_dir(root.join(".trash"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        fs::read_to_string(entry.join("New/Child/After.md")).unwrap(),
        content
    );
}
