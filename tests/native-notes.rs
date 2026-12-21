use super::{
    checked_folder, delete_note_file, list_hidden_folder_at, read_hidden_file_at, safe_note_path,
    scan_library,
};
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
    let original = scan_library(root, false).unwrap();
    fs::rename(root.join("Old"), root.join("New")).unwrap();
    let error = trash_folder_at(root, "Old/Child").unwrap_err();
    assert!(error.contains("перемещены или удалены"));
    assert!(save_note_at(root, &original.notes[0].path, "Draft", "Before").is_err());
    assert!(!root.join("Old").exists());
    assert!(!root.join(".trash").exists());
    let updated = scan_library(root, false).unwrap();
    assert_eq!(updated.notes[0].path, "New/Child/Note.md");
    assert_eq!(updated.notes[0].excerpt, "Before");
    assert!(scan_library(&root.join("Old"), false).is_err());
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
        let listed = scan_library(root, false).unwrap().notes.pop().unwrap();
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
    assert_eq!(scan_library(root, false).unwrap().notes.len(), 1);
    for folder in [".memory", "Project/Nested/.MeMoRy"] {
        let relative = format!("{folder}/sessions/one.md");
        let absolute = root.join(&relative);
        fs::create_dir_all(absolute.parent().unwrap()).unwrap();
        fs::write(&absolute, "Private").unwrap();
        assert!(scan_library(absolute.parent().unwrap(), true).is_err());
        assert!(checked_folder(root, folder).is_err());
        assert!(checked_existing_note(root, &relative).is_err());
        assert!(create_note_at(root, "Test", folder, None).is_err());
        assert!(save_note_at(root, &relative, "Draft", "Private").is_err());
        assert!(delete_note_file(root, &relative).is_err());
        assert!(rename_note_at(root, &relative, "Test").is_err());
        assert_eq!(fs::read_to_string(absolute).unwrap(), "Private");
    }
    let tree = scan_library(root, false).unwrap();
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
fn library_lists_hidden_roots_only_on_request_and_reads_one_level_at_a_time() {
    let library = tempfile::tempdir().unwrap();
    let root = library.path();
    for path in [
        ".git/HEAD",
        ".git/objects/pack/binary.pack",
        ".git/.nested/inner.md",
        ".memory/sessions/one.md",
        "Project/.git/internal.md",
        ".drafts/note.md",
        "Project/.visible.md",
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "# Note").unwrap();
    }

    for enabled in [false, true] {
        let library = scan_library(root, enabled).unwrap();
        assert_eq!(library.folders, ["Project"]);
        assert_eq!(library.notes.len(), 1);
        assert_eq!(library.notes[0].path, "Project/.visible.md");
        if enabled {
            assert_eq!(
                library.hidden_folders,
                [".drafts", ".git", ".memory", "Project/.git"]
            );
            assert_eq!(
                serde_json::to_value(&library).unwrap()["hiddenFolders"][1],
                ".git"
            );
        } else {
            assert!(library.hidden_folders.is_empty());
        }
    }
    let git = list_hidden_folder_at(root, ".git").unwrap();
    assert_eq!(git.folders, [".git/.nested", ".git/objects"]);
    assert_eq!(git.files, [".git/HEAD"]);
    let nested = list_hidden_folder_at(root, ".git/objects").unwrap();
    assert_eq!(nested.folders, [".git/objects/pack"]);
    assert!(nested.files.is_empty());
    for path in [
        ".git/HEAD",
        ".memory/sessions/one.md",
        "Project/.git/internal.md",
        ".drafts/note.md",
    ] {
        assert_eq!(read_hidden_file_at(root, path).unwrap(), "# Note");
    }
}

#[test]
fn hidden_preview_accepts_bounded_utf8_and_rejects_binary_files() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    std::fs::create_dir(root.join(".git")).unwrap();
    let path = ".git/config";
    let file = root.join(path);
    std::fs::write(&file, "Текст\n").unwrap();
    assert_eq!(read_hidden_file_at(root, path).unwrap(), "Текст\n");
    for binary in [[0xff, 0x80], [0, 1], [1, 2]] {
        std::fs::write(&file, binary).unwrap();
        assert!(read_hidden_file_at(root, path)
            .unwrap_err()
            .contains("UTF-8"));
    }
    std::fs::write(&file, vec![b'a'; 1024 * 1024]).unwrap();
    assert_eq!(read_hidden_file_at(root, path).unwrap().len(), 1024 * 1024);
    std::fs::write(&file, vec![b'a'; 1024 * 1024 + 1]).unwrap();
    assert!(read_hidden_file_at(root, path)
        .unwrap_err()
        .contains("1 МБ"));
}

#[test]
fn hidden_browsing_rejects_normal_files_unsafe_paths_and_mutations() {
    use super::{
        create_note_at, move_folder_at, rename_folder_at, rename_note_at, save_note_at,
        trash_folder_at, valid_folder_name,
    };
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("Work")).unwrap();
    fs::write(root.join("Work/.secret"), "Private").unwrap();
    fs::write(root.join("Work/Note.md"), "Visible").unwrap();
    for folder in [".git", ".memory", ".drafts", ".assets", ".trash"] {
        fs::create_dir(root.join(folder)).unwrap();
        let path = format!("{folder}/Text.md");
        fs::write(root.join(&path), "Content").unwrap();
        assert!(valid_folder_name(folder).is_err());
        assert!(rename_folder_at(root, folder, "Moved").is_err());
        assert!(move_folder_at(root, "Work", folder).is_err());
        assert!(trash_folder_at(root, folder).is_err());
        assert!(create_note_at(root, "New", folder, None).is_err());
        assert!(save_note_at(root, &path, "New", "Content").is_err());
        assert!(rename_note_at(root, &path, "New").is_err());
        assert!(delete_note_file(root, &path).is_err());
        assert_eq!(read_hidden_file_at(root, &path).unwrap(), "Content");
    }
    assert!(rename_folder_at(root, "Work", ".custom").is_err());
    assert!(root.join("Work/Note.md").is_file());
    for path in [
        "",
        ".",
        "..",
        "Work",
        "Work/.secret",
        "Work/Note.md",
        ".git/../Work",
        ".git/../Work/.secret",
        ".git/./Text.md",
        ".git//Text.md",
        ".git/Text.md:stream",
        ".git/CON",
        "/.git",
        "C:/file",
        ".git\\Text.md",
    ] {
        assert!(list_hidden_folder_at(root, path).is_err(), "{path}");
        assert!(read_hidden_file_at(root, path).is_err(), "{path}");
    }
    assert!(list_hidden_folder_at(root, ".git/Text.md").is_err());
    assert!(read_hidden_file_at(root, ".git").is_err());
}

#[cfg(windows)]
#[test]
fn hidden_windows_attribute_is_respected_even_without_a_dot() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("Private")).unwrap();
    std::fs::write(root.join("Private/a.md"), "Текст").unwrap();
    assert!(std::process::Command::new("attrib.exe")
        .arg("+h")
        .arg(root.join("Private"))
        .status()
        .unwrap()
        .success());
    let library = scan_library(root, true).unwrap();
    assert_eq!(library.hidden_folders, ["Private"]);
    assert!(library.notes.is_empty() && library.folders.is_empty());
    assert!(checked_folder(root, "Private").is_err());
    assert!(delete_note_file(root, "Private/a.md").is_err());
    assert_eq!(read_hidden_file_at(root, "Private/a.md").unwrap(), "Текст");
}

#[cfg(any(unix, windows))]
#[test]
fn hidden_folder_links_are_neither_listed_nor_followed() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("notes");
    fs::create_dir_all(root.join(".git")).unwrap();
    let outside = dir.path().join("other");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"), "Outside").unwrap();
    #[cfg(windows)]
    {
        // A junction can be created even without the privilege for symbolic links.
        let output = std::process::Command::new("cmd.exe")
            .current_dir(&root)
            .args(["/d", "/c", "mklink", "/J", ".git\\junction", "..\\other"])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(root.join(".git/junction/file").is_file());
        assert!(scan_library(&root.join(".git/junction"), true).is_err());
        assert!(list_hidden_folder_at(&root, ".git")
            .unwrap()
            .folders
            .is_empty());
        assert!(list_hidden_folder_at(&root, ".git/junction").is_err());
        assert!(read_hidden_file_at(&root, ".git/junction/file").is_err());
    }
    #[cfg(unix)]
    use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
    #[cfg(windows)]
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let link = symlink_dir(&outside, root.join(".alias"));
    #[cfg(windows)]
    if link.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
        return; // Windows may require Developer Mode to create symbolic links.
    }
    link.unwrap();
    symlink_dir(&outside, root.join(".git/dir")).unwrap();
    symlink_file(outside.join("file"), root.join(".git/file")).unwrap();
    assert_eq!(scan_library(&root, true).unwrap().hidden_folders, [".git"]);
    let git = list_hidden_folder_at(&root, ".git").unwrap();
    assert!(git.files.is_empty() && git.folders.is_empty());
    assert!(list_hidden_folder_at(&root, ".alias").is_err());
    assert!(list_hidden_folder_at(&root, ".git/dir").is_err());
    assert!(read_hidden_file_at(&root, ".git/dir/file").is_err());
    assert!(read_hidden_file_at(&root, ".git/file").is_err());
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
    let library = scan_library(directory.path(), false).unwrap();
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
    for folder in ["nested/.git", ".assets", ".drafts"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        assert!(checked_folder(root, folder).is_err());
        assert!(safe_note_path(root, &format!("{folder}/note.md")).is_err());
    }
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
    assert!(scan_library(root, false).unwrap().notes.is_empty());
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
