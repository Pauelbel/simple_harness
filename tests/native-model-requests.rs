use super::*;
use crate::models::{
    request_with_messages, server::Server, ChatMessage, ChatStream, ModelAction, ModelReply,
    Progress,
};
use std::{
    future::pending,
    task::{Context, Waker},
};
const A: &str = "00000000-0000-0000-0000-000000000001";
const B: &str = "00000000-0000-0000-0000-000000000002";

#[test]
fn cancel_is_scoped_and_exit_also_stops_unlabelled_requests() {
    let pool = Requests::default();
    let mut cx = Context::from_waker(Waker::noop());
    let mut first = pin!(pool.run::<()>(Some(A), pending()));
    let mut second = pin!(pool.run::<()>(Some(B), pending()));
    let mut background = pin!(pool.run::<()>(None, pending()));
    assert!(first.as_mut().poll(&mut cx).is_pending());
    assert!(second.as_mut().poll(&mut cx).is_pending());
    assert!(background.as_mut().poll(&mut cx).is_pending());
    pool.cancel(A);
    assert_eq!(
        first.as_mut().poll(&mut cx),
        Poll::Ready(Err(STOPPED.into()))
    );
    assert!(second.as_mut().poll(&mut cx).is_pending());
    pool.shutdown();
    assert_eq!(
        second.as_mut().poll(&mut cx),
        Poll::Ready(Err(STOPPED.into()))
    );
    assert_eq!(
        background.as_mut().poll(&mut cx),
        Poll::Ready(Err(STOPPED.into()))
    );
}

#[test]
fn an_early_cancel_prevents_dispatch_and_finished_ids_can_be_reused() {
    let pool = Requests::default();
    tauri::async_runtime::block_on(async {
        pool.cancel(B);
        assert_eq!(
            pool.run::<()>(Some(B), async { panic!() })
                .await
                .unwrap_err(),
            STOPPED
        );
        for value in [1, 2] {
            assert_eq!(pool.run(Some(A), async { Ok(value) }).await, Ok(value));
        }
    });
}

#[test]
fn direct_stream_sends_image_and_options_and_cancels_the_http_request() {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::Arc,
        thread,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = Server::local(&format!("http://{}", server.local_addr().unwrap())).unwrap();
    let image = "data:image/png;base64,iVBORw0KGgo=";
    let worker = thread::spawn(move || {
        for cancel in [false, true] {
            let (mut client, _) = server.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&client);
            let mut size = 0;
            for line in reader.by_ref().lines() {
                let line = line.unwrap().to_ascii_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(value) = line.strip_prefix("content-length: ") {
                    size = value.parse().unwrap();
                }
            }
            let mut data = vec![0; size];
            reader.read_exact(&mut data).unwrap();
            let body: serde_json::Value = serde_json::from_slice(&data).unwrap();
            assert_eq!(body["stream"], true);
            assert_eq!(body["max_tokens"], 256);
            assert_eq!(body["temperature"], 0.2);
            assert!(body.get("tools").is_none());
            assert_eq!(body["messages"][0]["content"][0]["text"], "Вопрос");
            assert_eq!(body["messages"][0]["content"][1]["image_url"]["url"], image);
            let event = concat!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Ответ\"}}]}\n\n"
            );
            client.write_all(event.as_bytes()).unwrap();
            if cancel {
                match client.read(&mut [0]) {
                    Ok(0) => (),
                    Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => (),
                    other => panic!("Connection stayed open after cancellation: {other:?}"),
                }
            } else {
                client.write_all(b"data: [DONE]\n\n").unwrap();
            }
        }
    });
    let pool = Arc::new(Requests::default());
    for cancel in [false, true] {
        let control = pool.clone();
        let stream = ChatStream {
            progress: Progress::new(move |message| {
                assert_eq!(
                    message.deserialize::<serde_json::Value>().unwrap()["content"],
                    "Ответ"
                );
                if cancel {
                    control.cancel(A);
                }
                Ok(())
            }),
            run_id: Some(A.into()),
            max_tokens: Some(256),
            temperature: Some(0.2),
        };
        let messages: Vec<ChatMessage> =
            serde_json::from_str(r#"[{"role":"user","content":"Вопрос"}]"#).unwrap();
        let images = [image.to_owned()];
        let request = request_with_messages(
            ModelAction::Reply,
            &origin,
            Some("fixture"),
            Some(&messages),
            &images,
            Some(&stream),
        );
        let result = tauri::async_runtime::block_on(pool.run(stream.run_id.as_deref(), request));
        if cancel {
            assert_eq!(result.err().as_deref(), Some(STOPPED));
        } else {
            assert!(matches!(result, Ok(ModelReply::Answer { content, .. }) if content == "Ответ"));
        }
    }
    worker.join().unwrap();
}
