use super::*;
use std::path::Path;

fn settings(folder: &Path) -> Snapshot {
    Snapshot {
        model_id: "fixture-model".into(),
        credential_target: Some([21; 32]),
        system_prompt: "fixture prompt".into(),
        primary_folder: Some(folder.into()),
        grants: vec![FolderGrant {
            directory: folder.into(),
            writable: false,
        }],
        ask_permission: true,
        context_window: 8192,
        output_limit: 512,
    }
}

#[test]
fn reopen_preserves_order_snapshot_and_request_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let mut snapshot = settings(dir.path());
    let chats = ["one".into(), "two".into()];
    let owner = BotContext {
        bot_id: "bot",
        chat_ids: &chats,
        snapshot: &snapshot,
    };
    let first = Message {
        request_id: "first",
        chat_id: "one",
        text: "hello",
    };
    let id = store.enqueue(&owner, &first)?;
    assert_eq!(id, store.enqueue(&owner, &first)?);
    assert!(store
        .enqueue(
            &owner,
            &Message {
                text: "different",
                ..first
            }
        )
        .is_err());
    let second = store.enqueue(
        &owner,
        &Message {
            request_id: "second",
            chat_id: "two",
            ..first
        },
    )?;
    let saved = store.queued("bot")?;
    assert_eq!(saved.len(), 2);
    assert_eq!((&saved[0].task_id, &saved[1].task_id), (&id, &second));
    assert!(saved[0].position < saved[1].position);
    assert_eq!(saved[0].snapshot, snapshot);
    snapshot.model_id = "changed".into();
    let changed = BotContext {
        bot_id: "bot",
        chat_ids: &chats,
        snapshot: &snapshot,
    };
    assert!(store.enqueue(&changed, &first).is_err());
    store.enqueue(
        &changed,
        &Message {
            request_id: "third",
            ..first
        },
    )?;
    drop(store);
    let reopened = TaskStore::in_app_data(dir.path().into()).queued("bot")?;
    assert_eq!(reopened[..2], saved);
    assert_eq!(reopened[2].snapshot, snapshot);
    Ok(())
}

#[test]
fn invalid_owner_or_folder_leaves_no_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let mut snapshot = settings(dir.path());
    let chats = ["own".into()];
    let message = Message {
        request_id: "id",
        chat_id: "own",
        text: "hello",
    };
    let owner = BotContext {
        bot_id: "bot",
        chat_ids: &chats,
        snapshot: &snapshot,
    };
    assert!(store
        .enqueue(
            &owner,
            &Message {
                chat_id: "foreign",
                ..message
            }
        )
        .is_err());
    for folder in [None, Some(dir.path().join("missing"))] {
        snapshot.primary_folder = folder;
        let owner = BotContext {
            bot_id: "bot",
            chat_ids: &chats,
            snapshot: &snapshot,
        };
        assert!(store.enqueue(&owner, &message).is_err());
    }
    assert!(store.queued("bot")?.is_empty());
    Ok(())
}

#[test]
fn concurrent_duplicate_has_one_winner() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let snapshot = settings(dir.path());
    let chats = ["own".into()];
    let owner = BotContext {
        bot_id: "bot",
        chat_ids: &chats,
        snapshot: &snapshot,
    };
    let message = Message {
        request_id: "id",
        chat_id: "own",
        text: "hello",
    };
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let send = || {
            barrier.wait();
            store.enqueue(&owner, &message).unwrap()
        };
        let other = scope.spawn(send);
        assert_eq!(send(), other.join().unwrap());
    });
    assert_eq!(store.queued("bot")?.len(), 1);
    Ok(())
}

#[test]
fn fifo_claims_are_exclusive_and_finish_only_releases_the_matching_slot() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let snapshot = settings(dir.path());
    let chats = ["one".into(), "two".into()];
    let owner = BotContext {
        bot_id: "A",
        chat_ids: &chats,
        snapshot: &snapshot,
    };
    let first = Message {
        request_id: "first",
        chat_id: "one",
        text: "hello",
    };
    let first_id = store.enqueue(&owner, &first)?;
    let changed = Snapshot {
        model_id: "new-model".into(),
        ..snapshot.clone()
    };
    let current = BotContext {
        snapshot: &changed,
        ..owner
    };
    // The client retained the original envelope when the acknowledgement was lost.
    assert_eq!(store.enqueue(&owner, &first)?, first_id);
    let second = store.enqueue(
        &current,
        &Message {
            request_id: "second",
            chat_id: "two",
            ..first
        },
    )?;
    let other = store.enqueue(
        &BotContext {
            bot_id: "B",
            ..owner
        },
        &Message {
            request_id: "third",
            ..first
        },
    )?;
    let barrier = std::sync::Barrier::new(2);
    let claimed = std::thread::scope(|scope| {
        let claim = || {
            barrier.wait();
            store.claim("A").unwrap()
        };
        let worker = scope.spawn(claim);
        [claim(), worker.join().unwrap()]
    });
    let mut winners = claimed.into_iter().flatten();
    let winner = winners.next().unwrap();
    assert_eq!(winner.task_id, first_id);
    assert_eq!(winner.snapshot, snapshot);
    assert!(winners.next().is_none());
    assert_eq!(store.claim("B")?.unwrap().task_id, other);
    assert!(store.finish("B", &first_id, Outcome::Failed).is_err());
    assert!(store.claim("A")?.is_none());
    store.finish("A", &first_id, Outcome::Failed)?;
    let next = store.claim("A")?.unwrap();
    assert_eq!(next.task_id, second);
    assert_eq!(next.snapshot, changed);
    assert!(store.finish("A", &first_id, Outcome::Completed).is_err());
    let reopened = TaskStore::in_app_data(dir.path().into());
    assert!(reopened.claim("A")?.is_none());
    reopened.finish("A", &second, Outcome::Cancelled)?;
    assert!(reopened.claim("A")?.is_none());
    reopened.finish("B", &other, Outcome::Completed)?;
    let fourth = reopened.enqueue(
        &current,
        &Message {
            request_id: "fourth",
            ..first
        },
    )?;
    assert_eq!(reopened.claim("A")?.unwrap().task_id, fourth);
    Ok(())
}

#[test]
fn migration_preserves_the_p11_row_and_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bot-tasks.sqlite3");
    fs::write(&path, include_bytes!("fixtures/p11/bot-tasks.sqlite3"))?;
    let old = Connection::open(&path)?;
    let expected = old.query_row(
        "SELECT position,task_id,bot_id,chat_id,request_id,message,snapshot FROM tasks",
        [],
        |row| Ok(read_task(row).unwrap()),
    )?;
    assert_eq!(expected.snapshot.model_id, "fixture-p11");
    drop(old);
    let store = TaskStore::in_app_data(dir.path().into());
    assert_eq!(store.queued("legacy")?, [expected]);
    let task = store.claim("legacy")?.unwrap();
    store.finish("legacy", &task.task_id, Outcome::Completed)?;
    assert!(store.claim("legacy")?.is_none());
    Ok(())
}

#[test]
fn native_registration_keeps_folder_and_membership_without_creating_work() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    assert!(store.register_new_bot(|| Ok(None))?.is_none());
    assert!(store
        .register_new_bot(|| Err("invalid selection".into()))
        .is_err());
    assert!(!store.0.exists());
    let a = store
        .register_new_bot(|| Ok(Some(dir.path().into())))?
        .unwrap();
    let b = store
        .register_new_bot(|| Ok(Some(dir.path().into())))?
        .unwrap();
    let store = TaskStore::in_app_data(dir.path().into());
    assert!(store.registered_bot(&a.bot_id)?);
    assert!(!store.registered_bot("old-bot")?);
    let sibling = store.register_sibling_chat(&a)?;
    assert_ne!(sibling.chat_id, a.chat_id);
    assert_eq!(sibling.bot_id, a.bot_id);
    for bot_id in [b.bot_id, "legacy".into()] {
        assert!(store
            .register_sibling_chat(&ChatBinding {
                bot_id,
                chat_id: a.chat_id.clone()
            })
            .is_err());
    }
    let db = store.open()?;
    let folder: String = db.query_row(
        "SELECT primary_folder FROM registered_bots JOIN registered_chats USING(bot_id) WHERE chat_id=?1",
        [sibling.chat_id], |row| row.get(0)
    )?;
    assert_eq!(Path::new(&folder), dir.path());
    assert_eq!(
        db.query_row("SELECT count(*) FROM registered_chats", [], |r| r
            .get::<_, i64>(0))?,
        3
    );
    assert!(store.claim(&a.bot_id)?.is_none());
    Ok(())
}
