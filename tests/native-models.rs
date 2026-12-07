use super::*;
use std::{io::Read, time::Duration};

#[test]
fn loopback_only_no_ipv4_shorthand_paths_credentials_invalid_port_or_other_schemes() {
    assert_eq!(
        normalize_endpoint("http://localhost:11434/v1/").unwrap(),
        "http://127.0.0.1:11434/v1"
    );
    assert_eq!(
        normalize_endpoint("http://127.0.0.1").unwrap(),
        "http://127.0.0.1/v1"
    );
    for url in [
        "https://127.0.0.1",
        "http://127.1",
        "http://127.0.0.1:0",
        "http://127.0.0.1:65536",
        "http://evil.example",
        "http://localhost@evil.example/v1",
        "http://user:pw@localhost",
        "http://localhost/foo",
        "http://localhost/v1?a=1",
    ] {
        assert!(normalize_endpoint(url).is_err(), "{url}");
    }
}

#[test]
fn chat_payload_is_bounded_and_only_forwards_dialogue_text() {
    let message = |role: &str, content: &str| ChatMessage {
        role: role.to_owned(),
        content: content.to_owned(),
    };
    let valid = [message("system", "Стиль"), message("user", "Привет!")];
    assert!(check_messages(&valid).is_ok());
    assert!(check_messages(&[]).is_err());
    assert!(check_messages(&[message("assistant", "Ответ")]).is_err());
    assert!(check_messages(&[message("tool", "command"), message("user", "go")]).is_err());
    assert!(check_messages(&[message("user", &"ю".repeat(96001))]).is_err());
    assert!(
        serde_json::from_str::<ChatMessage>(r#"{"role":"user","content":"Hi","tools":[]}"#)
            .is_err()
    );
}

#[test]
fn native_loopback_probes_only_fixed_routes_and_recovers_from_http_502() {
    use std::{io::Write, net::TcpListener, thread};
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for (route, status, body) in [
            (
                "GET /v1/models ",
                "200 OK",
                r#"{"data":[{"id":"fixture"},{"id":"fixture"}]}"#,
            ),
            ("POST /v1/chat/completions ", "502 Bad Gateway", "{}"),
            (
                "POST /v1/chat/completions ",
                "200 OK",
                r#"{"choices":[{"finish_reason":"length","message":{"content":""}}]}"#,
            ),
            (
                "POST /v1/chat/completions ",
                "200 OK",
                r#"{"choices":[{"message":{"content":"Готово"}}]}"#,
            ),
        ] {
            let (mut client, _) = server.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = [0; 4096];
            let size = client.read(&mut request).unwrap();
            assert!(String::from_utf8_lossy(&request[..size]).starts_with(route));
            write!(
                client,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    tauri::async_runtime::block_on(async {
        assert!(
            matches!(model_request(ModelAction::List, &origin, None).await.unwrap(), ModelReply::List(names) if names == ["fixture"])
        );
        assert!(model_request(ModelAction::Probe, &origin, Some("fixture"))
            .await
            .err()
            .unwrap()
            .contains("502"));
        assert!(
            matches!(model_request(ModelAction::Probe, &origin, Some("fixture")).await.unwrap(), ModelReply::Probe(reply) if reply == "Готово")
        );
    });
    worker.join().unwrap();
}

#[test]
fn reasoning_is_optional_and_separate_from_the_visible_reply() {
    for message in [
        serde_json::json!({"content": "Ответ", "reasoning_content": "Пояснение"}),
        serde_json::json!({"content": "Ответ", "reasoning": "Пояснение"}),
        serde_json::json!({"content": "<think> Пояснение </think>Ответ"}),
    ] {
        let (answer, reasoning) = split_answer(&message).unwrap();
        assert_eq!(answer, "Ответ");
        assert_eq!(reasoning.as_deref(), Some("Пояснение"));
    }
    let ordinary = serde_json::json!({"content":"Тег <think> в коде"});
    assert_eq!(
        split_answer(&ordinary).unwrap(),
        ("Тег <think> в коде".into(), None)
    );
    assert!(split_answer(&serde_json::json!({"content":"<think>без ответа"})).is_err());
}

#[test]
fn streamed_completion_handles_fragmented_utf8_and_requires_a_finish() {
    let mut parser = stream::Completion::default();
    let mut preview = Vec::new();
    let raw = concat!(
        ": keepalive\n\n",
        "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Мысль\"}}]}\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"Ответ\"}}]}\n\n",
    );
    for byte in raw.as_bytes() {
        parser.push(&[*byte], |part| preview.push(part)).unwrap();
    }
    assert_eq!(preview[0]["reasoning"], "Мысль");
    assert_eq!(preview[1]["content"], "Ответ");
    assert!(parser.finish().is_err());
    parser.push(b"data: [DONE]\n\n", |_| {}).unwrap();
    let result = parser.finish().unwrap();
    let (answer, details) = split_answer(&result["choices"][0]["message"]).unwrap();
    assert_eq!(answer, "Ответ");
    assert_eq!(details.as_deref(), Some("Мысль"));
    assert!(stream::Completion::default()
        .push(b"data: broken\n\n", |_| {})
        .is_err());
}

#[test]
fn compatible_servers_require_https_outside_loopback_and_keep_custom_paths() {
    use super::server::Server;
    for (input, expected) in [
        ("https://api.example.org", "https://api.example.org/v1"),
        (
            "https://api.example.org/proxy/v1/",
            "https://api.example.org/proxy/v1",
        ),
        ("http://localhost:1234/v1", "http://127.0.0.1:1234/v1"),
        (
            "http://127.0.0.1:4532/compat",
            "http://127.0.0.1:4532/compat",
        ),
    ] {
        let target = Server::compatible(input, None).unwrap();
        assert_eq!(target.endpoint(), expected);
    }
    for invalid in [
        "http://example.org/v1",
        "https://name:pw@example.org",
        "https://example.org?a=b",
        "https://example.org/#key",
        "file:///untrusted",
        "http://127.0.0.1:0",
        "http://127.1",
        "http://127.0.0.1@evil.example/",
        "https://example.org/../secret",
    ] {
        assert!(Server::compatible(invalid, None).is_err(), "{invalid}");
    }
    assert!(Server::compatible("https://api.example.org", Some("x\ny".into())).is_err());
    assert!(Server::local("https://api.example.org").is_err());
}
