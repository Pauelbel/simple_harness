//! One private child per turn. Rust owns network access and the process lifetime.
use crate::models::{request_with_messages, ChatMessage, ModelAction, ModelReply};
#[path = "agent_cancel.rs"]
mod cancel;
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::Mutex,
};
use tauri::{AppHandle, Emitter, Manager};

const FAILED: &str = "Ядро агента не ответило. Повторите отправку.";
const STOPPED: &str = "Приложение завершает работу.";
const MAX_FRAME: u64 = 1024 * 1024;

#[derive(Default)]
struct Active {
    stopping: bool,
    children: HashMap<u32, Child>,
}

#[derive(Default)]
pub struct Tasks(Mutex<Active>, cancel::Cancellations);

fn stop(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

impl Tasks {
    pub fn cancel(&self, id: &str) { self.1.cancel(id); }

    pub fn shutdown(&self) {
        self.1.cancel_all();
        let mut active = self.0.lock().unwrap_or_else(|e| e.into_inner());
        active.stopping = true;
        let children = std::mem::take(&mut active.children);
        drop(active);
        for child in children.into_values() {
            stop(child);
        }
    }
}

struct Turn<'a> {
    tasks: &'a Tasks,
    pid: u32,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut active = self.tasks.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(child) = active.children.remove(&self.pid) {
            drop(active);
            stop(child);
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Frame {
    Event { session: String, kind: String },
    Model { messages: Vec<ChatMessage> },
    Result { content: String },
}

fn write_frame(pipe: &mut impl Write, data: &serde_json::Value) -> Result<(), String> {
    writeln!(pipe, "{data}").map_err(|_| FAILED.to_owned())
}

pub fn reply(
    app: AppHandle,
    server: crate::models::server::Server,
    model: Option<String>,
    messages: Vec<ChatMessage>,
    images: Vec<String>,
    stream: Option<crate::models::ChatStream>,
) -> Result<ModelReply, String> {
    crate::models::check_messages(&messages)?;
    let runtime = app
        .path()
        .resource_dir()
        .map_err(|_| FAILED)?
        .join("agent-runtime");
    let tasks = app.state::<Tasks>();
    let run = stream.as_ref().and_then(|stream| stream.run_id.as_deref())
        .map(|id| tasks.1.begin(id)).transpose()?;
    let mut active = tasks.0.lock().map_err(|_| STOPPED)?;
    if active.stopping {
        return Err(STOPPED.into());
    }
    if active.children.len() >= 8 {
        return Err("Дождитесь окончания текущих запросов.".into());
    }
    let mut child = Command::new(runtime.join("python.exe"))
        .current_dir(&runtime)
        .args(["-I", "-S", "-B", "-m", "core"])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Не удалось запустить встроенное ядро агента.")?;
    let mut input = child.stdin.take().expect("piped stdin");
    let mut output = BufReader::new(child.stdout.take().expect("piped stdout"));
    let turn = Turn {
        tasks: &tasks,
        pid: child.id(),
    };
    active.children.insert(turn.pid, child);
    drop(active);

    let session = turn.pid.to_string();
    write_frame(
        &mut input,
        &json!({"session": session, "messages": messages}),
    )?;
    let mut provider = Some((server, model, images, stream));
    let mut requested = false;
    let mut reasoning = None;
    loop {
        let mut line = Vec::new();
        (&mut output)
            .take(MAX_FRAME)
            .read_until(b'\n', &mut line)
            .map_err(|_| FAILED)?;
        if line.last() != Some(&b'\n') {
            return Err(FAILED.into());
        }
        match serde_json::from_slice(&line).map_err(|_| FAILED)? {
            Frame::Event { session: id, kind } if id == session => {
                let _ = app.emit_to(
                    "main",
                    "agent-progress",
                    json!({"session": id, "kind": kind}),
                );
            }
            Frame::Model { messages } if !requested => {
                requested = true;
                let (server, model, images, stream) = provider.take().ok_or(FAILED)?;
                let answer = if let Some(run) = &run {
                    let handle = tauri::async_runtime::spawn(async move {
                        request_with_messages(
                            ModelAction::Reply, &server, model.as_deref(), Some(&messages),
                            &images, stream.as_ref(),
                        ).await
                    });
                    let abort = handle.inner().abort_handle();
                    run.set_abort(Box::new(move || abort.abort()));
                    tauri::async_runtime::block_on(handle)
                        .map_err(|_| "Запуск остановлен.".to_owned())??
                } else {
                    tauri::async_runtime::block_on(request_with_messages(
                        ModelAction::Reply, &server, model.as_deref(), Some(&messages),
                        &images, stream.as_ref(),
                    ))?
                };
                let ModelReply::Answer {
                    content,
                    reasoning: details,
                } = answer
                else {
                    return Err(FAILED.into());
                };
                reasoning = details;
                write_frame(&mut input, &json!({"content": content}))?;
            }
            Frame::Result { content } if requested => {
                return Ok(ModelReply::Answer { content, reasoning })
            }
            _ => return Err(FAILED.into()),
        }
    }
}