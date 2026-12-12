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

#[test]
#[ignore = "requires the verified WASI fixture on a disposable Windows VM"]
fn vertical_worker_fixture() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let harness = std::env::current_exe().unwrap();
    let harness = harness.parent().unwrap();
    let temp = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let dir = temp.path().join("assigned");
    std::fs::create_dir(&dir).unwrap();
    let full = dir.canonicalize().unwrap();
    let dir = clean(full.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
    let target = dir.join("input.json");
    let input = r#"{"version":1,"value":"fixture"}"#;
    std::fs::write(&target, input).unwrap();
    let store = TaskStore::in_app_data(temp.path().into());
    let binding = store
        .register_new_bot(|| Ok(Some(dir.clone())))
        .unwrap()
        .unwrap();
    let snapshot = Snapshot {
        primary_folder: Some(dir.clone()),
        grants: vec![FolderGrant {
            directory: dir.clone(),
            writable: true,
        }],
        model_id: String::new(),
        credential_target: None,
        system_prompt: String::new(),
        ask_permission: true,
        context_window: 8192,
        output_limit: 512,
    };
    let task = store
        .enqueue(
            &BotContext {
                bot_id: &binding.bot_id,
                chat_ids: &[binding.chat_id.clone()],
                snapshot: &snapshot,
            },
            &Message {
                request_id: "vertical",
                chat_id: &binding.chat_id,
                text: "fixture",
            },
        )
        .unwrap();
    let service = Service::default();
    let policy_file = temp.path().join("bot-file-grants.json");
    let set_policy = |writable: bool| {
        let policy = Policy {
            roots: vec![Root {
                path: dir.to_str().unwrap().into(),
                writable,
            }],
            ask: true,
        };
        std::fs::write(
            &policy_file,
            serde_json::to_vec(&HashMap::from([(binding.bot_id.clone(), policy)])).unwrap(),
        )
        .unwrap();
    };
    let acquire = |owner: &ChatBinding| {
        let (saved, registrations) = store
            .folder_inputs(owner, &task)
            .map_err(|_| BLOCKED.to_owned())?;
        let policies = decode_current(&std::fs::read(&policy_file).unwrap())?;
        let folder = resolve(
            &owner.bot_id,
            &saved,
            &registrations,
            &policies,
            Mode::ReadWrite,
        )?;
        reserve(&service, folder, &target, input)
    };
    set_policy(false);
    assert!(acquire(&binding).is_err());
    set_policy(true);
    assert!(acquire(&store.register_sibling_chat(&binding).unwrap()).is_err());
    let lease = acquire(&binding).unwrap();
    assert!(acquire(&binding).is_err());
    let mut child = Command::new(harness.join("runtime/python.exe"))
        .args(["-I", "-B"])
        .arg(harness.join("check.py"))
        .arg("--exercise")
        .current_dir(temp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(rows.len(), 6);
    assert_eq!(
        rows[0],
        serde_json::json!({"type":"result", "version":1, "value":"fixture"})
    );
    for (row, code) in rows[1..].iter().zip([
        "invalid_result",
        "worker_error",
        "host_timeout",
        "unexpected_result",
        "invalid_input",
    ]) {
        assert_eq!(row["type"], "error");
        assert_eq!(row["code"], code);
        assert!(row["message"].as_str().is_some_and(|s| !s.is_empty()));
    }
    assert_eq!(std::fs::read_to_string(target).unwrap(), input);
    drop(lease);
    let claimed=store.claim(&binding.bot_id).unwrap().unwrap();
    assert_eq!(claimed.task_id,task);
    let db=store.open().unwrap();
    let attempt:i64=db.query_row("SELECT id FROM task_runs WHERE task_id=? AND status='running'",[&task],|r|r.get(0)).unwrap();
    let source=r#"# script-contract: {"version":1,"script_version":"1.0.0","input_schema":{"type":"string"},"output_schema":{"type":"string"},"dependencies":{},"permissions":[]}
import json, sys
print(json.dumps(json.load(sys.stdin).upper()))"#;
    db.execute("INSERT INTO bot_script_drafts(bot_id,body) VALUES(?,?)",rusqlite::params![binding.bot_id,source]).unwrap();
    let current=||{
        let (snapshot,registrations)=store.folder_inputs(&binding,&task).map_err(|_|BLOCKED.to_owned())?;
        resolve(&binding.bot_id,&snapshot,&registrations,&decode_current(&std::fs::read(&policy_file).unwrap())?,Mode::ReadOnly)
    };
    let invoke=|allow:bool|super::super::python::reviewed_worker(&store,&binding,&task,attempt,
        &harness.join("runtime"),&serde_json::json!("fixture"),current,
        |path,body,digest,input|allow && path==dir && body==source &&
            digest==crate::validation::hex_digest(source.as_bytes()) && input==&serde_json::json!("fixture"),
        ||false);
    assert!(invoke(false).is_err());
    assert_eq!(invoke(true).unwrap(),serde_json::json!("FIXTURE"));

}
