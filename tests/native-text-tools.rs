use super::*;
use serde_json::json;

#[test]
fn malformed_or_unbounded_tools_cannot_be_saved() {
    let fixture = tempfile::tempdir().unwrap();
    let folder = fs::canonicalize(fixture.path()).unwrap();
    let folder = clean(folder.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
    let path = folder.join("bad.tool.json");
    for step in [
        json!({"op":"open_file","path":"outside"}),
        json!({"op":"replace","from":"x","to":"x".repeat(8193)}),
    ] {
        let content =
            json!({"description":"Test","steps":[step],"example":{"input":"x","expected":"x"}})
                .to_string();
        let call = Call::WriteFile {
            path: path.display().to_string(),
            content,
        };
        assert!(execute(&call, &path, None, &Default::default(), &|_| true).is_err());
        assert!(!path.exists());
    }
}

#[test]
fn authored_tool_runs_its_example_before_use_and_appears_in_discovery() {
    let fixture = tempfile::tempdir().unwrap();
    let folder = fs::canonicalize(fixture.path()).unwrap();
    let folder = clean(folder.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
    let path = folder.join("tasks.tool.json");
    let mut recipe = json!({"description":"Extract tasks","steps":[{"op":"keep_lines","contains":"TODO"},{"op":"sort_lines"}],
        "example":{"input":"TODO B\nskip\nTODO A","expected":"TODO A\nTODO B"}});
    let run = |name, path: &Path, args: serde_json::Value| {
        let call: Call = serde_json::from_value(json!({"name":name,"arguments":args}))
            .map_err(|e| e.to_string())?;
        execute(&call, path, None, &Default::default(), &|_| true)
    };
    fs::write(&path, recipe.to_string()).unwrap();
    assert_eq!(
        run(
            "run_text_tool",
            &path,
            json!({"path":path,"input":"TODO Q\nX"})
        )
        .unwrap(),
        "TODO Q"
    );
    let args = json!({"path":folder,"query":"tasks"});
    assert!(run("find_text_tools", &folder, args.clone())
        .unwrap()
        .contains("tasks.tool.json"));
    let find: Call =
        serde_json::from_value(json!({"name":"find_text_tools","arguments":args})).unwrap();
    assert!(
        !execute(&find, &folder, None, &Default::default(), &|_| false)
            .unwrap()
            .contains("tasks.tool.json")
    );
    recipe["example"]["expected"] = json!("wrong");
    fs::write(&path, recipe.to_string()).unwrap();
    assert!(run(
        "run_text_tool",
        &path,
        json!({"path":path,"input":"TODO Q"})
    )
    .is_err());
    assert!(
        !execute(&find, &folder, None, &Default::default(), &|_| true)
            .unwrap()
            .contains("tasks.tool.json")
    );
}
