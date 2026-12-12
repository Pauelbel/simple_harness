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

#[test]
fn registered_text_sender_serializes_model_calls_and_releases_failures() -> Result<()> {
    use std::sync::mpsc;
    use std::time::Duration;
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let new_bot = || {
        store
            .register_new_bot(|| Ok(Some(dir.path().into())))
            .unwrap()
            .unwrap()
    };
    let first = new_bot();
    let other = new_bot();
    let second = store.register_sibling_chat(&first)?;
    let forged = ChatBinding {
        bot_id: other.bot_id.clone(),
        chat_id: first.chat_id.clone(),
    };
    let send =
        |binding: &ChatBinding, id: &str, model: &dyn Fn() -> std::result::Result<(), String>| {
            store.run_text_attempt(
                binding,
                id,
                "test message",
                "fixture",
                "",
                None,
                || false,
                |_, _| model(),
            )
        };
    assert!(send(&forged, "foreign", &|| panic!(
        "invalid owner reached model"
    ))
    .is_err());
    std::thread::scope(|scope| {
        let (started, first_active) = mpsc::sync_channel(0);
        let (release, wait) = mpsc::channel();
        let send_ref = &send;
        let binding = &first;
        let a = scope.spawn(move || {
            send_ref(binding, "a", &|| {
                started.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                Err("model failed".into())
            })
        });
        first_active.recv_timeout(Duration::from_secs(5)).unwrap();
        let (entered, next) = mpsc::channel();
        let binding = &second;
        let b = scope.spawn(move || {
            send_ref(binding, "b", &|| {
                entered.send(()).unwrap();
                Ok(())
            })
        });
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while store.queued(&first.bot_id).unwrap().is_empty() {
            assert!(std::time::Instant::now() < end);
            std::thread::yield_now();
        }
        send(&other, "c", &|| Ok(())).unwrap();
        assert!(next.try_recv().is_err());
        release.send(()).unwrap();
        assert!(a.join().unwrap().is_err());
        b.join().unwrap().unwrap();
        next.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    assert!(store
        .run_text_attempt(
            &first,
            "stop",
            "text",
            "fixture",
            "",
            None,
            || true,
            |_, _| -> std::result::Result<(), String> { panic!("cancelled call") }
        )
        .is_err());
    send(&first, "after", &|| Ok(()))?;
    assert!(send(&first, "after", &|| panic!("duplicate call")).is_err());
    let db = store.open()?;
    let rows: i64 = db.query_row(
        "SELECT count(*) FROM tasks WHERE status IN ('queued','running')",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(rows, 0);
    let raw: String = db.query_row(
        "SELECT snapshot FROM tasks WHERE request_id='after'",
        [],
        |r| r.get(0),
    )?;
    let saved: Snapshot = serde_json::from_str(&raw)?;
    assert!(saved.grants.is_empty());
    assert!(saved.credential_target.is_none());
    Ok(())
}

#[test]
fn permission_boundary_preserves_attempts_updates_and_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let settings = settings(dir.path());
    let chats = ["a".into(), "b".into(), "c".into()];
    let owner = BotContext {
        bot_id: "bot",
        chat_ids: &chats,
        snapshot: &settings,
    };
    let enqueue = |chat, request, text| {
        store.enqueue(
            &owner,
            &Message {
                request_id: request,
                chat_id: chat,
                text,
            },
        )
    };
    let a = enqueue("a", "1", "first")?;
    let b = enqueue("b", "2", "second")?;
    let c = enqueue("c", "3", "third")?;
    let first = store.claim("bot")?.unwrap();
    assert_eq!(first.task_id, a);
    let run = store.current_run("bot", &a)?.unwrap();
    assert_eq!(enqueue("a", "4", "update")?, a);
    let request = store.wait_for_permission(run, "before neutral operation")?;
    assert!(store.wait_for_permission(run, "stale").is_err());
    assert_eq!(enqueue("a", "4", "update")?, a);
    assert_eq!(store.claim("bot")?.unwrap().task_id, b);
    let reopened = TaskStore::in_app_data(dir.path().into());
    reopened.decide(request, None)?;
    reopened.decide(request, None)?;
    assert!(reopened.decide(request, Some("late denial")).is_err());
    assert!(reopened.current_run("bot", &a)?.is_none());
    assert!(reopened.claim("bot")?.is_none());
    reopened.finish("bot", &b, Outcome::Completed)?;
    let resumed = reopened.claim("bot")?.unwrap();
    assert_eq!(resumed.task_id, a);
    assert_eq!(
        resumed.last_permission,
        Some(PermissionDecision::Approved {
            checkpoint: "before neutral operation".into()
        })
    );
    let second = reopened.current_run("bot", &a)?.unwrap();
    assert_ne!(run, second);
    assert!(reopened.finish_run(run, Outcome::Failed).is_err());
    assert!(reopened.finish_run(second, Outcome::Completed).is_err());
    assert!(reopened.take_updates(run).is_err());
    assert_eq!(reopened.take_updates(second)?, vec!["update"]);
    assert!(reopened.take_updates(second)?.is_empty());
    let next = reopened.wait_for_permission(second, "check current permissions")?;
    reopened.decide(next, Some("access revoked"))?;
    reopened.decide(next, Some("access revoked"))?;
    assert!(reopened.decide(next, None).is_err());
    let fallback = reopened.claim("bot")?.unwrap();
    assert_eq!(fallback.task_id, a);
    assert_eq!(
        fallback.last_permission,
        Some(PermissionDecision::Denied {
            checkpoint: "check current permissions".into(),
            reason: "access revoked".into()
        })
    );
    let third = reopened.current_run("bot", &a)?.unwrap();
    assert_eq!(
        reopened
            .wait_for_permission(third, "check current permissions")
            .unwrap_err()
            .to_string(),
        "access revoked"
    );
    // The neutral alternative is a text-only completion. It needs no grant.
    reopened.finish_run(third, Outcome::Completed)?;
    assert_eq!(reopened.claim("bot")?.unwrap().task_id, c);
    let reason: String = reopened.open()?.query_row(
        "SELECT reason FROM permission_requests WHERE id=?1",
        [next],
        |r| r.get(0),
    )?;
    assert_eq!(reason, "access revoked");
    Ok(())
}

#[test]
fn registered_update_is_delivered_once_at_model_return() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let binding = store
        .register_new_bot(|| Ok(Some(dir.path().into())))?
        .unwrap();
    let sibling = store.register_sibling_chat(&binding)?;
    let update = uuid::Uuid::new_v4().to_string();
    let mut calls = 0;
    store.run_text_attempt(
        &binding,
        "live",
        "initial",
        "local",
        "",
        None,
        || false,
        |updates, _| {
            calls += 1;
            if calls == 1 {
                assert!(updates.is_empty());
                assert_eq!(
                    store.registered_status(&binding).unwrap(),
                    Some(("live".into(), "running".into(), 1))
                );
                assert!(store
                    .append_registered_update(&sibling, "live", &update, "extra")
                    .is_err());
                for _ in 0..2 {
                    store
                        .append_registered_update(&binding, "live", &update, "extra")
                        .unwrap();
                }
            } else {
                assert_eq!(updates, ["extra"]);
            }
            Ok(())
        },
    )?;
    assert_eq!(calls, 2);
    assert!(store.registered_status(&binding)?.is_none());
    assert!(store
        .append_registered_update(&binding, "live", &uuid::Uuid::new_v4().to_string(), "late")
        .is_err());
    Ok(())
}

#[test]
fn reconciles_interrupted_local_marker_without_replay() -> Result<()> {
    // Only the child process terminates abruptly. The parent owns the temporary profile.
    if let Some(directory) = std::env::var_os("HARNESS_TEST_MARKER_DIRECTORY") {
        let directory = PathBuf::from(directory);
        let store = TaskStore::in_app_data(directory.clone());
        let task = store.claim("fixture")?.unwrap();
        let run = store.current_run("fixture", &task.task_id)?.unwrap();
        store.host_effect(
            run,
            "marker",
            || Ok(()),
            |_| unreachable!(),
            |effect| {
                if std::env::var_os("HARNESS_TEST_AFTER_WRITE").is_some() {
                    use std::io::Write;
                    let mut marker = fs::File::create_new(directory.join("marker"))?;
                    marker.write_all(effect.as_bytes())?;
                    marker.sync_all()?;
                }
                std::process::exit(42)
            },
        )?;
        unreachable!();
    }
    for after_write in [false, true] {
        let dir = tempfile::tempdir()?;
        let store = TaskStore::in_app_data(dir.path().into());
        let snapshot = settings(dir.path());
        let owner = BotContext {
            bot_id: "fixture",
            chat_ids: &["chat".into()],
            snapshot: &snapshot,
        };
        let id = store.enqueue(
            &owner,
            &Message {
                request_id: "local",
                chat_id: "chat",
                text: "marker",
            },
        )?;
        let marker = dir.path().join("marker");
        let mut child = std::process::Command::new(std::env::current_exe()?);
        child
            .args([
                "--exact",
                "task_store::tests::reconciles_interrupted_local_marker_without_replay",
            ])
            .env("HARNESS_TEST_MARKER_DIRECTORY", dir.path())
            .env_remove("HARNESS_TEST_AFTER_WRITE");
        if after_write {
            child.env("HARNESS_TEST_AFTER_WRITE", "1");
        }
        assert_eq!(child.status()?.code(), Some(42));
        let store = TaskStore::in_app_data(dir.path().into());
        let db = store.open()?;
        db.execute("UPDATE tasks SET status='queued' WHERE task_id=?1", [&id])?;
        store.claim("fixture")?;
        let run = store.current_run("fixture", &id)?.unwrap();
        assert!(store
            .host_effect(
                run,
                "marker",
                || Err("Access revoked".into()),
                |_| unreachable!(),
                |_| unreachable!()
            )
            .is_err());
        let mut writes = 0;
        let value = store.host_effect(
            run,
            "marker",
            || Ok(()),
            |effect| {
                if !marker.try_exists()? {
                    return Ok(None);
                }
                if fs::read_to_string(&marker)? == effect {
                    Ok(Some(effect.to_string()))
                } else {
                    Err("Unknown marker".into())
                }
            },
            |effect| {
                writes += 1;
                fs::write(&marker, effect)?;
                Ok(effect.to_string())
            },
        )?;
        assert_eq!(writes, usize::from(!after_write));
        assert_eq!(fs::read_to_string(marker)?, value);
        assert!(store
            .host_effect(
                run,
                "ambiguous",
                || Ok(()),
                |_| unreachable!(),
                |_| Err("No receipt".into())
            )
            .is_err());
        assert_eq!(
            store
                .host_effect(
                    run,
                    "ambiguous",
                    || unreachable!(),
                    |_| unreachable!(),
                    |_| unreachable!()
                )
                .unwrap_err()
                .to_string(),
            "effect_unknown"
        );
        assert_eq!(
            store.host_effect(
                run,
                "marker",
                || unreachable!(),
                |_| unreachable!(),
                |_| unreachable!()
            )?,
            value
        );
    }
    Ok(())
}

#[test]
fn resumes_only_the_bound_saved_call_on_the_next_slot() -> Result<()> {
    use std::sync::mpsc;
    use std::time::Duration;
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let a = store
        .register_new_bot(|| Ok(Some(dir.path().into())))?
        .unwrap();
    let b = store.register_sibling_chat(&a)?;
    let prepare = |request: &str| -> Result<SaveCall> {
        store.run_text_attempt(
            &a,
            request,
            "message",
            "fixture",
            "",
            None,
            || false,
            |_, _| Ok(serde_json::json!({"content":"neutral sample"})),
        )?;
        store.request_save(&a, request)?;
        Ok(store.save_call(&a, request)?.unwrap())
    };
    let call = prepare("first")?;
    assert!(store
        .resolve_save(&b, "first", call.request, call.attempt, Some(true))
        .is_err());
    assert!(store
        .resolve_save(&a, "first", call.request, call.attempt + 1, Some(true))
        .is_err());
    let effects = || -> Result<Vec<String>> {
        let db = store.open()?;
        let mut query =
            db.prepare("SELECT result FROM host_effects WHERE step='save_task_result'")?;
        let rows = query
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    };
    std::thread::scope(|scope| -> Result<()> {
        let (started, active) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let store_ref = &store;
        let sibling = scope.spawn(move || {
            store_ref.run_text_attempt(
                &b,
                "second",
                "message",
                "fixture",
                "",
                None,
                || false,
                |_, _| {
                    started.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    Ok(())
                },
            )
        });
        active.recv_timeout(Duration::from_secs(5))?;
        let approval =
            scope.spawn(|| store.resolve_save(&a, "first", call.request, call.attempt, Some(true)));
        for _ in 0..100 {
            if store.save_call(&a, "first")?.unwrap().status == "approved" {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(store.save_call(&a, "first")?.unwrap().status, "approved");
        assert!(effects()?.is_empty());
        assert!(store
            .resolve_save(&a, "first", call.request, call.attempt, Some(true))
            .is_err());
        release.send(())?;
        sibling.join().unwrap()?;
        approval.join().unwrap()?;
        Ok(())
    })?;
    assert_eq!(effects()?, ["neutral sample"]);
    let denied = prepare("denied")?;
    let reopened = TaskStore::in_app_data(dir.path().into());
    reopened.pause_interrupted()?;
    assert_eq!(
        reopened.save_call(&a, "denied")?.unwrap().request,
        denied.request
    );
    let error = reopened
        .resolve_save(&a, "denied", denied.request, denied.attempt, Some(false))
        .unwrap_err();
    assert_eq!(
        reopened.save_call(&a, "denied")?.unwrap().reason,
        Some(error.to_string())
    );
    assert!(reopened
        .resolve_save(&a, "first", call.request, call.attempt, Some(true))
        .is_err());
    assert_eq!(effects()?, ["neutral sample"]);
    // Simulate death immediately after the durable decision, before a worker claims it.
    let pending = prepare("approved before restart")?;
    store.decide(pending.request, None)?;
    assert!(reopened.pause_interrupted()?);
    let saved = reopened.save_call(&a, "approved before restart")?.unwrap();
    assert_eq!(saved.status, "waiting_permission");
    assert_eq!(saved.decision.as_deref(), Some("approved"));
    assert_eq!(effects()?, ["neutral sample"]);
    assert!(reopened
        .resolve_save(
            &a,
            "approved before restart",
            saved.request,
            saved.attempt,
            Some(true)
        )
        .is_err());
    reopened.resolve_save(
        &a,
        "approved before restart",
        saved.request,
        saved.attempt,
        None,
    )?;
    assert_eq!(effects()?, ["neutral sample", "neutral sample"]);
    Ok(())
}

#[test]
fn text_step_limit_pauses_and_explicit_recovery_adopts_new_budget() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let binding = store
        .register_new_bot(|| Ok(Some(dir.path().into())))?
        .unwrap();
    store.open()?.execute(
        "INSERT INTO bot_text_limits(bot,steps) VALUES(?,1)",
        [&binding.bot_id],
    )?;
    let request = uuid::Uuid::new_v4().to_string();
    let mut calls = 0;
    let first = store.run_text_attempt(
        &binding,
        &request,
        "[]",
        "local",
        "",
        None,
        || false,
        |_, _| {
            calls += 1;
            store
                .append_registered_update(
                    &binding,
                    &request,
                    &uuid::Uuid::new_v4().to_string(),
                    "follow up",
                )
                .map_err(|e| e.to_string())?;
            Ok("intermediate")
        },
    );
    assert!(first.is_err());
    assert_eq!(calls, 1);
    let reopened = TaskStore::in_app_data(dir.path().into());
    let checkpoint = reopened.recovery_detail(&binding)?.unwrap();
    assert_eq!(checkpoint.limit_reason.as_deref(), Some("steps"));
    assert!(!checkpoint.completed);
    assert!(reopened
        .recover_text::<String>(
            &binding,
            &request,
            true,
            || false,
            |_, _, _, _| panic!("unchanged budget ran")
        )
        .is_err());
    reopened.open()?.execute(
        "UPDATE bot_text_limits SET steps=2 WHERE bot=?",
        [&binding.bot_id],
    )?;
    let final_result = reopened.recover_text(
        &binding,
        &request,
        true,
        || false,
        |_, _, updates, _| {
            assert_eq!(updates, &[String::from("follow up")]);
            Ok("finished")
        },
    )?;
    assert_eq!(final_result, Some("finished"));
    Ok(())
}

#[test]
fn timed_unknown_outcome_cannot_be_replayed_and_token_cap_blocks_first_call() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = TaskStore::in_app_data(dir.path().into());
    let b = store
        .register_new_bot(|| Ok(Some(dir.path().into())))?
        .unwrap();
    store
        .open()?
        .execute("INSERT INTO bot_token_limit VALUES(?,20)", [&b.bot_id])?;
    assert!(store
        .run_text_attempt::<()>(
            &b,
            "capped",
            "[]",
            "profile",
            "",
            None,
            || false,
            |_, _| panic!("unverified charge")
        )
        .is_err());
    assert_eq!(
        store.recovery_detail(&b)?.unwrap().limit_reason.as_deref(),
        Some("tokens")
    );
    store.recover_text::<()>(&b, "capped", false, || false, |_, _, _, _| panic!())?;
    let db = store.open()?;
    db.execute("DELETE FROM bot_token_limit WHERE bot=?", [&b.bot_id])?;
    db.execute(
        "INSERT INTO bot_text_limits(bot,seconds) VALUES(?,1)",
        [&b.bot_id],
    )?;
    assert!(store
        .run_text_attempt::<()>(
            &b,
            "timed",
            "[]",
            "profile",
            "",
            None,
            || false,
            |_, deadline| {
                assert!(deadline.is_some());
                Err(TEXT_DEADLINE.into())
            }
        )
        .is_err());
    assert_eq!(
        store.recovery_detail(&b)?.unwrap().limit_reason.as_deref(),
        Some("time_unknown")
    );
    assert!(store
        .recover_text::<()>(
            &b,
            "timed",
            true,
            || false,
            |_, _, _, _| panic!("duplicate request")
        )
        .is_err());
    Ok(())
}

#[test]
fn catalog_phase_counts_steps_and_survives_a_limit() -> Result<()> {
    for limit in [1, 2] {
        let dir = tempfile::tempdir()?;
        let store = TaskStore::in_app_data(dir.path().into());
        let binding = store
            .register_new_bot(|| Ok(Some(dir.path().into())))?
            .unwrap();
        let mut db = store.open()?;
        db.execute(
            "INSERT INTO bot_text_limits(bot,steps) VALUES(?,?)",
            params![binding.bot_id, limit],
        )?;
        let tx = db.transaction()?;
        tx.execute("INSERT INTO local_text_skill_versions VALUES('v','owner',1,'fixture','visible','private body')", [])?;
        tx.execute(
            "INSERT INTO text_skill_heads VALUES('owner','fixture','v','revision')",
            [],
        )?;
        let id = TaskStore::enqueue_text(&tx, &binding, "fixture", "[]", "local", "", None)?;
        tx.commit()?;
        db.execute("UPDATE tasks SET status='running' WHERE task_id=?", [&id])?;
        let run = store.current_run(&binding.bot_id, &id)?.unwrap();
        let approval = store.wait_for_permission(
            run,
            r#"{"scope":"search_published_skills","query":"fixture"}"#,
        )?;
        store.decide(approval, None)?;
        let mut calls = 0;
        let result = store.dispatch_text_steps(
            db,
            &binding,
            id.clone(),
            TextClaim::ApprovedCatalog,
            || false,
            |_, _, phase| {
                calls += 1;
                match phase {
                    None => Ok(TextStep::CatalogSearch {
                        call_id: "fixture-id".into(),
                        query: "fixture".into(),
                    }),
                    Some(saved) => {
                        assert_eq!(saved.call_id, "fixture-id");
                        assert_eq!(
                            serde_json::from_str::<serde_json::Value>(&saved.metadata).unwrap(),
                            serde_json::json!([{"id":"v","name":"fixture","description":"visible"}])
                        );
                        Ok(TextStep::Final("done"))
                    }
                }
            },
        );
        assert_eq!(calls, limit);
        assert_eq!(result.ok(), (limit == 2).then_some("done"));
        let reopened = TaskStore::in_app_data(dir.path().into()).open()?;
        let saved = catalog_checkpoint(&reopened, &id)?.unwrap();
        assert_eq!(saved.call_id, "fixture-id");
        assert_eq!(saved.query, "fixture");
        let completed: bool = reopened.query_row(
            "SELECT result IS NOT NULL FROM text_progress WHERE task_id=?",
            [&id],
            |r| r.get(0),
        )?;
        assert_eq!(completed, limit == 2);
        if limit == 1 {
            reopened.execute(
                "UPDATE bot_text_limits SET steps=2 WHERE bot=?",
                [&binding.bot_id],
            )?;
            reopened.execute(
                "UPDATE local_text_skill_versions SET description='changed' WHERE id='v'",
                [],
            )?;
            drop(reopened);
            let fresh = TaskStore::in_app_data(dir.path().into());
            let mut resumed = 0;
            let answer = fresh.recover_text_phase(
                &binding,
                "fixture",
                true,
                || false,
                |_, _, _, _, phase| {
                    resumed += 1;
                    let saved = phase.expect("saved search");
                    assert_eq!(saved.call_id, "fixture-id");
                    assert_eq!(saved.query, "fixture");
                    assert!(
                        saved.metadata.contains("visible") && !saved.metadata.contains("changed")
                    );
                    Ok("done")
                },
            )?;
            assert_eq!(answer, Some("done"));
            assert_eq!(resumed, 1);
        }
    }
    Ok(())
}
