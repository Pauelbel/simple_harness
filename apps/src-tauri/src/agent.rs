//! One private child per turn. Rust owns network access and the process lifetime.
use crate::models::{request_with_messages, ChatMessage, ModelAction, ModelReply};
#[path = "agent_cancel.rs"]
mod cancel;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Emitter, Manager};

const FAILED: &str = "Ядро агента не ответило. Повторите отправку.";
const STOPPED: &str = "Приложение завершает работу.";
const MAX_FRAME: u64 = 1024 * 1024;
const MAX_MODEL_STEPS: usize = 9;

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
    pub fn cancel(&self, id: &str) {
        self.1.cancel(id);
    }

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
    Event {
        session: String,
        kind: String,
        tool: Option<String>,
        #[serde(rename = "callId")]
        call_id: Option<String>,
    },
    Model {
        messages: Vec<Value>,
    },
    Tool {
        name: String,
        arguments: Value,
    },
    Result {
        content: String,
    },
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
    let run = stream
        .as_ref()
        .and_then(|stream| stream.run_id.as_deref())
        .map(|id| tasks.1.begin(id))
        .transpose()?;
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
    let options = stream.as_ref().and_then(|stream| {
        stream
            .bot_id
            .as_deref()
            .zip(stream.run_id.as_deref())
            .zip(stream.max_input)
            .map(|((bot, id), input)| {
                (
                    bot.to_owned(),
                    id.to_owned(),
                    input,
                    stream.max_tokens.unwrap_or(4096),
                )
            })
    });
    let schema = if let Some((bot, _, _, _)) = &options {
        if server.is_local_http() && images.is_empty() {
            crate::bot_files::schema(&app, bot)?
        } else {
            vec![]
        }
    } else {
        vec![]
    };
    let names: Vec<_> = schema
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str())
        .collect();
    // Reserve room for the tool schemas and the provider envelope before adding a goal review.
    let review_budget = if !schema.is_empty() && stream.as_ref().is_some_and(|s| s.review_goal) {
        options.as_ref().map_or(0, |(_, _, maximum, _)| {
            maximum.saturating_sub(json!(schema).to_string().len() + 2048)
        })
    } else {
        0
    };
    write_frame(
        &mut input,
        &json!({"session": session, "messages": messages, "tools":names, "goalReviewBudget":review_budget, "maxModelSteps": if schema.is_empty() {1} else {MAX_MODEL_STEPS}}),
    )?;
    let server = Arc::new(server);
    let temperature = stream.as_ref().and_then(|s| s.temperature);
    let mut provider = Some((Arc::clone(&server), model.clone(), images, stream));
    let mut model_steps = 0;
    let mut tool_steps = 0;
    let mut changed = HashSet::new();
    let mut requested = false;
    let mut reasoning = None;
    let mut pending_call = None;
    loop {
        if run.as_ref().is_some_and(|run| run.stopped()) {
            return Err("Запуск остановлен.".into());
        }
        let mut line = Vec::new();
        (&mut output)
            .take(MAX_FRAME)
            .read_until(b'\n', &mut line)
            .map_err(|_| FAILED)?;
        if line.last() != Some(&b'\n') {
            return Err(FAILED.into());
        }
        match serde_json::from_slice(&line).map_err(|_| FAILED)? {
            Frame::Event {
                session: id,
                kind,
                tool,
                call_id,
            } if id == session => {
                let _ = app.emit_to(
                    "main",
                    "agent-progress",
                    json!({"session": id, "runId":options.as_ref().map(|(_,run,_,_)|run),"kind": kind, "tool":tool,"callId":call_id}),
                );
            }
            Frame::Model { messages } if !schema.is_empty() && model_steps < MAX_MODEL_STEPS => {
                requested = true;
                model_steps += 1;
                let (_, _, maximum, reserve) = options.as_ref().ok_or(FAILED)?;
                let (maximum, reserve) = (*maximum, *reserve);
                let schemas = schema.clone();
                let server = Arc::clone(&server);
                let name = model.clone().ok_or("Сначала выберите модель.")?;
                let handle = tauri::async_runtime::spawn(async move {
                    crate::models::tool_requests::request(
                        &server,
                        &name,
                        &messages,
                        &schemas,
                        reserve,
                        maximum,
                        model_steps == MAX_MODEL_STEPS,
                        temperature,
                    )
                    .await
                });
                let abort = handle.inner().abort_handle();
                run.as_ref()
                    .ok_or(FAILED)?
                    .set_abort(Box::new(move || abort.abort()));
                let frame = tauri::async_runtime::block_on(handle)
                    .map_err(|_| "Запуск остановлен.".to_owned())??;
                reasoning = frame["reasoning"].as_str().map(str::to_owned);
                pending_call = frame.get("call").cloned();
                write_frame(&mut input, &frame)?;
            }
            Frame::Tool { name, arguments }
                if !schema.is_empty() && tool_steps < MAX_MODEL_STEPS - 1 =>
            {
                tool_steps += 1;
                let (bot, id, _, _) = options.as_ref().ok_or(FAILED)?;
                let token = format!("{id}:{tool_steps}");
                let approved_call = pending_call.take().ok_or(FAILED)?;
                if approved_call["name"] != name || approved_call["arguments"] != arguments {
                    return Err(FAILED.into());
                }
                let call = json!({"name":name,"arguments":arguments});
                let mutation = matches!(
                    name.as_str(),
                    "write_file" | "edit_file" | "create_directory"
                );
                let result = if mutation && !changed.insert(call.to_string()) {
                    Err("То же изменение уже запрашивалось в этом запуске.".into())
                } else {
                    crate::bot_files::execute(&app, bot, &token, call, &|| {
                        run.as_ref().is_some_and(|run| run.stopped())
                    })
                };
                let status = if result.is_ok() {
                    "completed"
                } else {
                    "rejected"
                };
                let _ = app.emit_to(
                    "main",
                    "bot-file-result",
                    json!({"runId":id,"callId":approved_call["id"],"token":token,"operation":name,"status":status}),
                );
                let content = result.unwrap_or_else(|e| format!("Действие не выполнено: {e}"));
                write_frame(&mut input, &json!({"result":content}))?;
            }
            Frame::Model { messages } if !requested => {
                let messages: Vec<ChatMessage> = messages
                    .into_iter()
                    .map(serde_json::from_value)
                    .collect::<Result<_, _>>()
                    .map_err(|_| FAILED)?;
                requested = true;
                let (server, model, images, stream) = provider.take().ok_or(FAILED)?;
                let answer = if let Some(run) = &run {
                    let handle = tauri::async_runtime::spawn(async move {
                        request_with_messages(
                            ModelAction::Reply,
                            &server,
                            model.as_deref(),
                            Some(&messages),
                            &images,
                            stream.as_ref(),
                        )
                        .await
                    });
                    let abort = handle.inner().abort_handle();
                    run.set_abort(Box::new(move || abort.abort()));
                    tauri::async_runtime::block_on(handle)
                        .map_err(|_| "Запуск остановлен.".to_owned())??
                } else {
                    tauri::async_runtime::block_on(request_with_messages(
                        ModelAction::Reply,
                        &server,
                        model.as_deref(),
                        Some(&messages),
                        &images,
                        stream.as_ref(),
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
