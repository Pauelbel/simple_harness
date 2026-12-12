use super::*;

#[test]
fn manual_memory_is_scoped_and_survives_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let open = || TaskStore::in_app_data(directory.path().into());
    let store = open();
    let register = || {
        store
            .register_new_bot(|| Ok(Some(directory.path().into())))
            .unwrap()
            .unwrap()
    };
    let first = register();
    let second = register();
    let sibling = store.register_sibling_chat(&first).unwrap();
    let search = |binding: &ChatBinding, query: &str| {
        operate(
            &open(),
            binding,
            Operation::Search {
                query: query.into(),
            },
        )
        .unwrap()
    };
    let add = |text: &str| Operation::Add { text: text.into() };
    operate(&store, &first, add("Синий фон")).unwrap();
    assert!(operate(&store, &first, add(" синий  ФОН ")).is_err());
    assert!(operate(&store, &first, add("password = hidden")).is_err());
    let rows = search(&sibling, "фон");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].chat, first.chat_id);
    assert!(search(&second, "фон").is_empty());
    let mixed = ChatBinding {
        bot_id: second.bot_id.clone(),
        chat_id: sibling.chat_id.clone(),
    };
    assert!(operate(&store, &mixed, add("чужое")).is_err());
    let id = rows[0].id.clone();
    assert!(operate(&store, &second, Operation::Delete { id: id.clone() }).is_err());
    operate(
        &store,
        &sibling,
        Operation::Edit {
            id: id.clone(),
            text: "Белый цвет".into(),
        },
    )
    .unwrap();
    assert!(search(&first, "фон").is_empty());
    assert_eq!(search(&first, "цвет")[0].id, id);
    operate(&store, &first, Operation::Delete { id }).unwrap();
    assert!(search(&sibling, "цвет").is_empty());
    assert!(search(&first, "").is_empty());
}

#[test]
fn approved_catalog_outcome_uses_private_memory_and_respects_edits() {
    let temp = tempfile::tempdir().unwrap();
    let store = TaskStore::in_app_data(temp.path().into());
    let register = || {
        store
            .register_new_bot(|| Ok(Some(temp.path().into())))
            .unwrap()
            .unwrap()
    };
    let a = register();
    let b = register();
    let sibling = store.register_sibling_chat(&a).unwrap();
    let search = |binding: &ChatBinding| {
        operate(
            &store,
            binding,
            Operation::Search {
                query: String::new(),
            },
        )
        .unwrap()
    };
    let record = |request: &str| extraction::after(&store, &a, request, false);
    let db = store.open().unwrap();
    for (request, rows) in [
        ("first", "[]"),
        ("second", "[]"),
        ("third", r#"[{"description":"PRIVATE"}]"#),
    ] {
        store
            .run_text_attempt(
                &a,
                request,
                "[]",
                "local",
                "",
                None,
                || false,
                |_, _| Ok("PRIVATE"),
            )
            .unwrap();
        let task: String = db
            .query_row(
                "SELECT task_id FROM tasks WHERE request_id=?",
                [request],
                |r| r.get(0),
            )
            .unwrap();
        let run: i64 = db
            .query_row("SELECT id FROM task_runs WHERE task_id=?", [&task], |r| {
                r.get(0)
            })
            .unwrap();
        db.execute(
            "INSERT INTO catalog_checkpoints VALUES(?,'call','PRIVATE',?)",
            params![task, rows],
        )
        .unwrap();
        db.execute("INSERT INTO task_checkpoints VALUES(?,json_object('scope','search_published_skills','query','PRIVATE'))",[run]).unwrap();
        db.execute(
            "INSERT INTO permission_requests(run_id,decision) VALUES(?,'approved')",
            [run],
        )
        .unwrap();
    }
    record("first");
    assert!(search(&a).is_empty());
    let memory = Connection::open(store.memory_path(&a).unwrap()).unwrap();
    memory
        .execute(
            "INSERT INTO extraction_config VALUES(1,'unused','fixture','rev')",
            [],
        )
        .unwrap();
    record("first");
    record("first");
    let rows = search(&sibling);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].text.contains("без совпадений"));
    assert!(rows[0].origin.as_ref().unwrap().contains("catalog_search"));
    assert!(search(&b).is_empty());
    operate(
        &store,
        &sibling,
        Operation::Edit {
            id: rows[0].id.clone(),
            text: "Правка владельца".into(),
        },
    )
    .unwrap();
    record("second");
    record("third");
    let rows = search(&a);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.text == "Правка владельца"));
    assert!(rows.iter().any(|r| r.text.contains("вернул совпадения")));
    assert!(rows.iter().all(|r| !r.text.contains("PRIVATE")));
}
