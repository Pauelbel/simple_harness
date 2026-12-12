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
