use super::*;
#[test]
fn wheel_is_project_local_and_can_be_reused_after_install() {
    let project = tempfile::tempdir().unwrap();
    let full = fs::canonicalize(project.path()).unwrap();
    let path = clean(full.to_str().unwrap().trim_start_matches(r"\\?\")).unwrap();
    let name = "fixture-1.0-py3-none-any.whl";
    let data = b"PK\x03\x04fixture";
    assert!(install(&path, name, data, &|_| false).is_err());
    install(&path, name, data, &|_| true).unwrap();
    install(&path, name, data, &|_| true).unwrap();
    assert!(install(&path, name, b"new", &|_| true).is_err());
    let stage = tempfile::tempdir().unwrap();
    copy_packages(&path, stage.path(), &|_| true).unwrap();
    assert_eq!(fs::read(stage.path().join(name)).unwrap(), data);
}

#[test]
fn legacy_python_calls_refused_before_file_access() {
    use super::super::call::Call;
    for raw in [
        json!({"name":"prepare_python","arguments":{"path":"unused"}}),
        json!({"name":"run_python","arguments":{"path":"unused","code":"pass","input":""}}),
        json!({"name":"install_python_wheel","arguments":{"path":"unused","url":"unused","sha256":"unused"}}),
    ] {
        let call:Call=serde_json::from_value(raw).unwrap();
        assert!(call.check_runtime_gate().is_err());
    }
}

#[test]
fn draft_review_rechecks_exact_source_folder_and_cancellation() {
    use std::cell::Cell;
    for case in ["same","changed","moved","cancelled","denied"] {
        let reviewed=Cell::new(false);
        let current=|| {
            let changed=reviewed.get();
            let folder=if changed && case=="moved" {"other"} else {"fixture"};
            let body=if changed && case=="changed" {"pass # edited"} else {"pass"};
            Ok((PathBuf::from(folder),body.to_string(),hex_digest(body.as_bytes())))
        };
        let result=verify_review(current,|folder,body,digest|{
            assert_eq!(folder,Path::new("fixture"));
            assert_eq!(body,"pass");
            assert_eq!(digest,hex_digest(b"pass"));
            reviewed.set(true);
            case!="denied"
        },||reviewed.get() && case=="cancelled");
        assert_eq!(result.is_ok(),case=="same");
    }
}

#[test]
fn managed_worker_returns_only_complete_declared_json() {
    let schema=json!({"type":"integer"});
    let mut response=json!({"ok":true,"stdout":"7","truncated":[false,false]});
    assert_eq!(managed_output(&response.to_string(),&schema).unwrap(),json!(7));
    response["truncated"]=json!([true,false]);
    assert!(managed_output(&response.to_string(),&schema).is_err());
    response["truncated"]=json!([false,false]);
    response["stdout"]=json!("7.5");
    assert!(managed_output(&response.to_string(),&schema).is_err());
}
