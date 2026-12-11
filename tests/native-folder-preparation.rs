use super::*;
use crate::bot_files::Root;
use crate::task_store::{BotContext, FolderGrant, Message};

#[test]
fn preparation_requires_the_bound_snapshot_and_current_explicit_grant() {
    let temp = tempfile::tempdir().unwrap();
    let selected = temp.path().join("selected");
    std::fs::create_dir(&selected).unwrap();
    // Windows TEMP can contain a short name. Use the actual spelling of the
    // neutral fixture before recording its explicit assignment.
    let absolute = selected.canonicalize().unwrap();
    let canonical = absolute.to_str().unwrap();
    let raw = canonical.trim_start_matches(r"\\?\").to_owned();
    let selected = PathBuf::from(&raw);
    let store = TaskStore::in_app_data(temp.path().into());
    let binding = store
        .register_new_bot(|| Ok(Some(selected.clone())))
        .unwrap()
        .unwrap();
    let other_dir = selected.parent().unwrap().join("other");
    std::fs::create_dir(&other_dir).unwrap();
    let other = store
        .register_new_bot(|| Ok(Some(other_dir)))
        .unwrap()
        .unwrap();
    assert_eq!(store.dependency_mode(&other.bot_id).unwrap(), "confirm");
    assert_eq!(store.dependency_mode(&binding.bot_id).unwrap(), "confirm");
    store
        .set_dependency_mode(&binding.bot_id, "automatic")
        .unwrap();
    let snapshot = Snapshot {
        primary_folder: Some(selected.clone()),
        grants: vec![FolderGrant {
            directory: selected.clone(),
            writable: true,
        }],
        model_id: String::new(),
        credential_target: None,
        system_prompt: String::new(),
        ask_permission: true,
        context_window: 8192,
        output_limit: 512,
    };
    let chats = [binding.chat_id.clone()];
    let task = store
        .enqueue(
            &BotContext {
                bot_id: &binding.bot_id,
                chat_ids: &chats,
                snapshot: &snapshot,
            },
            &Message {
                request_id: "fixture",
                chat_id: &binding.chat_id,
                text: "fixture",
            },
        )
        .unwrap();
    store
        .set_dependency_mode(&binding.bot_id, "confirm")
        .unwrap();
    let (mut saved, registrations) = store.folder_inputs(&binding, &task).unwrap();
    let sibling = store.register_sibling_chat(&binding).unwrap();
    assert!(store.folder_inputs(&sibling, &task).is_err());
    assert!(store.folder_inputs(&binding, "absent").is_err());
    let root = Root {
        path: raw.clone(),
        writable: true,
    };
    let policy = Policy {
        roots: vec![root.clone()],
        ask: true,
    };
    let bot = &binding.bot_id;
    let mut live = HashMap::from([(bot.clone(), policy.clone()), ("other".into(), policy)]);
    let check =
        |s: &Snapshot, p: &HashMap<String, Policy>, mode| resolve(bot, s, &registrations, p, mode);
    assert_eq!(check(&saved, &live, Mode::ReadWrite).unwrap(), selected);
    assert!(store
        .record_dependency_folder(&sibling, &task, &selected)
        .is_err());
    store
        .record_dependency_folder(&binding, &task, &selected)
        .unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/dependency_store_fixture.py");
    let status = std::process::Command::new("python")
        .args(["-I", "-B"])
        .arg(fixture)
        .arg(temp.path())
        .args([bot, &binding.chat_id, &task, &sibling.chat_id])
        .status()
        .unwrap();
    assert!(status.success());
    let record = std::fs::read_to_string(temp.path().join("fixture-record.json")).unwrap();
    let reopened = TaskStore::in_app_data(temp.path().into());
    assert!(reopened
        .dependency_record_matches(&binding, &task, &record)
        .unwrap());
    assert!(!reopened
        .dependency_record_matches(&sibling, &task, &record)
        .unwrap());
    assert!(evaluate(true, check(&saved, &live, Mode::ReadWrite)).is_err());
    live.get_mut(bot).unwrap().roots[0].writable = false;
    assert_eq!(
        evaluate(true, check(&saved, &live, Mode::ReadWrite)),
        Err(BLOCKED.into())
    );
    assert!(check(&saved, &live, Mode::ReadOnly).is_ok());
    assert!(check(&saved, &live, Mode::ReadWrite).is_err());
    live.get_mut(bot).unwrap().roots.clear();
    assert!(check(&saved, &live, Mode::ReadOnly).is_err());
    live.get_mut(bot).unwrap().roots.push(root.clone());
    saved.grants[0].writable = false;
    assert!(check(&saved, &live, Mode::ReadWrite).is_err());
    live.get_mut(bot).unwrap().roots.push(root);
    assert!(check(&saved, &live, Mode::ReadOnly).is_err());
    live.get_mut(bot).unwrap().roots.pop();
    let nested = selected.join("nested");
    std::fs::create_dir(&nested).unwrap();
    live.get_mut("other").unwrap().roots[0].path = nested.to_str().unwrap().into();
    assert!(check(&saved, &live, Mode::ReadOnly).is_err());
    live.remove("other");
    std::fs::remove_dir(&nested).unwrap();
    saved.grants.clear();
    assert!(check(&saved, &live, Mode::ReadOnly).is_err());
    std::fs::remove_dir(&selected).unwrap();
    assert!(check(&snapshot, &live, Mode::ReadOnly).is_err());
}

#[test]
fn host_write_reservation_tracks_folder_and_checked_contents() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let base = PathBuf::from(base.to_str().unwrap().trim_start_matches(r"\\?\"));
    let shared = base.join("shared");
    let independent = base.join("independent");
    for dir in [&shared, &independent] {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("note.txt"), "first").unwrap();
    }
    let registrations = [("a", &shared), ("b", &shared), ("c", &independent)]
        .map(|(bot, dir)| (bot.to_owned(), dir.to_str().unwrap().to_owned()));
    let mut live: HashMap<_, _> = registrations
        .iter()
        .map(|(bot, path)| {
            (
                bot.clone(),
                Policy {
                    roots: vec![Root {
                        path: path.clone(),
                        writable: true,
                    }],
                    ask: true,
                },
            )
        })
        .collect();
    let service = Service::default();
    let check = |bot: &str, dir: &Path, policies: &HashMap<String, Policy>, mode| {
        let snapshot = Snapshot {
            primary_folder: Some(dir.into()),
            grants: vec![FolderGrant {
                directory: dir.into(),
                writable: true,
            }],
            model_id: String::new(),
            credential_target: None,
            system_prompt: String::new(),
            ask_permission: true,
            context_window: 8192,
            output_limit: 512,
        };
        resolve(bot, &snapshot, &registrations, policies, mode)
    };
    let acquire = |bot, dir: &Path, policies: &HashMap<String, Policy>, expected: &str| {
        reserve(
            &service,
            check(bot, dir, policies, Mode::ReadWrite)?,
            &dir.join("note.txt"),
            expected,
        )
    };
    let first = acquire("a", &shared, &live, "first").unwrap();
    assert!(acquire("b", &shared, &live, "first").is_err());
    assert!(check("b", &shared, &live, Mode::ReadOnly).is_ok());
    assert!(acquire("c", &independent, &live, "first").is_ok());
    assert!(acquire("c", &shared, &live, "first").is_err());
    drop(first);
    std::fs::write(shared.join("note.txt"), "second").unwrap();
    assert!(acquire("b", &shared, &live, "first").is_err());
    assert!(acquire("b", &shared, &live, "second").is_ok());
    live.get_mut("b").unwrap().roots[0].writable = false;
    assert!(acquire("b", &shared, &live, "second").is_err());
}
