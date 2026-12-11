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
