use crate::transport::{http_client, read_response};
use std::net::SocketAddrV4;

// The host owns the listener address. The decision callback stands in for
// the owner's one-shot dialog and receives the exact URL before any I/O.
async fn read_fixture(
    listener: SocketAddrV4,
    requested: &str,
    confirm: impl FnOnce(&str) -> bool,
) -> Result<String, String> {
    let exact = format!("http://{listener}/report");
    if *listener.ip() != std::net::Ipv4Addr::LOCALHOST || requested != exact || !confirm(&exact) {
        return Err("Адрес не разрешён.".into());
    }
    let response = http_client(true, 2)?
        .get(exact)
        .send()
        .await
        .map_err(|_| "Запрос прерван.")?;
    if response.status() != reqwest::StatusCode::OK
        || response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            != Some("text/plain")
        || response
            .headers()
            .contains_key(reqwest::header::CONTENT_ENCODING)
    {
        return Err("Ответ отклонён.".into());
    }
    String::from_utf8(read_response(response, 4096, "Локальный отчёт").await?)
        .map_err(|_| "Требуется UTF-8.".into())
}

#[test]
fn only_confirmed_bounded_plain_text() {
    use std::{
        io::{Read, Write},
        net::{SocketAddr, TcpListener},
        thread,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let SocketAddr::V4(addr) = server.local_addr().unwrap() else {
        unreachable!()
    };
    let url = format!("http://{addr}/report");
    let run = |requested: &str, decision: bool| {
        tauri::async_runtime::block_on(read_fixture(addr, requested, |shown| {
            assert_eq!(shown, url);
            decision
        }))
    };
    assert!(run(&url, false).is_err());
    assert!(run(&format!("{url}/other"), true).is_err());
    server.set_nonblocking(true).unwrap();
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    server.set_nonblocking(false).unwrap();
    let worker = thread::spawn(move || {
        for response in [
            "HTTP/1.1 302 Found\r\nLocation: /private\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Encoding: gzip\r\nContent-Length: 0\r\n\r\n".to_owned(),
            format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n1001\r\n{}\r\n","a".repeat(4097)),
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\nok".to_owned(),
        ] {
            let (mut socket,_)=server.accept().unwrap();
            socket.set_read_timeout(Some(std::time::Duration::from_secs(4))).unwrap();
            let mut header=Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                let mut byte=[0]; socket.read_exact(&mut byte).unwrap(); header.push(byte[0]); assert!(header.len()<4096);
            }
            let header=String::from_utf8(header).unwrap().to_lowercase();
            assert!(header.starts_with("get /report http/1.1\r\n"));
            assert!(!header.contains("cookie:") && !header.contains("authorization:"));
            socket.write_all(response.as_bytes()).unwrap();
            if response.contains("chunked") {
                // No terminating chunk: rejection must close the connection before EOF.
                assert_eq!(socket.read(&mut [0]).unwrap(),0);
            }
        }
    });
    assert_eq!(run(&url, true).unwrap_err(), "Ответ отклонён.");
    assert_eq!(run(&url, true).unwrap_err(), "Ответ отклонён.");
    assert_eq!(run(&url, true).unwrap_err(), "Ответ отклонён.");
    assert!(run(&url, true).unwrap_err().contains("слишком большой"));
    assert_eq!(run(&url, true).unwrap(), "ok");
    worker.join().unwrap();
}
