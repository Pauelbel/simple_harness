use crate::transport::{http_client, read_response};
use crate::validation::label_ok;
use serde::{Deserialize, Serialize};

#[path = "model_keys.rs"]
pub(crate) mod keys;
#[path = "model_server.rs"]
pub(crate) mod server;
use server::Server;

#[path = "model_stream.rs"]
mod stream;
#[cfg(windows)]
#[path = "model_tools.rs"]
pub(crate) mod tool_requests;
pub type Progress = tauri::ipc::Channel<serde_json::Value>;

pub(crate) struct ChatStream {
    pub progress: Progress,
    pub run_id: Option<String>,
    pub max_tokens: Option<usize>,
    pub bot_id: Option<String>,
    pub review_goal: bool,
    pub max_input: Option<usize>,
    pub temperature: Option<f64>,
}

type Result<T> = std::result::Result<T, String>;
fn completion_body(
    model: &str,
    messages: &serde_json::Value,
    max_tokens: usize,
    stream: bool,
    temperature: Option<f64>,
) -> serde_json::Value {
    let mut body = serde_json::json!({"model":model, "messages":messages, "max_tokens":max_tokens, "stream":stream});
    if let Some(value) = temperature {
        body["temperature"] = serde_json::json!(value);
    }
    body
}
const BAD_ENDPOINT: &str = "Введите локальный адрес HTTP, например http://127.0.0.1:11434.";

fn normalize_endpoint(server: &str) -> Result<String> {
    if server.len() > 256 {
        return Err(BAD_ENDPOINT.into());
    }
    let address = server
        .trim()
        .strip_prefix("http://")
        .ok_or(BAD_ENDPOINT)?
        .trim_end_matches('/');
    let address = address.strip_suffix("/v1").unwrap_or(address);
    let (host, port) = match address.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (address, None),
    };
    if host != "127.0.0.1" && !host.eq_ignore_ascii_case("localhost") {
        return Err(BAD_ENDPOINT.into());
    }
    let port = match port {
        None => String::new(),
        Some(port)
            if !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let number: u16 = port.parse().map_err(|_| BAD_ENDPOINT)?;
            if number == 0 {
                return Err(BAD_ENDPOINT.into());
            }
            format!(":{number}")
        }
        _ => return Err(BAD_ENDPOINT.into()),
    };
    Ok(format!("http://127.0.0.1{port}/v1"))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelAction {
    List,
    Probe,
    Reply,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChatMessage {
    pub(crate) role: String,
    pub(crate) content: String,
}

pub(crate) fn check_messages(messages: &[ChatMessage]) -> Result<()> {
    let valid = (1..=36).contains(&messages.len())
        && messages
            .last()
            .is_some_and(|m| m.role == "user" && !m.content.trim().is_empty())
        && messages
            .iter()
            .all(|m| matches!(m.role.as_str(), "user" | "assistant" | "system"))
        && messages
            .iter()
            .map(|m| m.content.encode_utf16().count())
            .sum::<usize>()
            <= 96_000;
    if valid {
        Ok(())
    } else {
        Err(
            "Нужно сообщение пользователя. Сократите длинную переписку или начните новый диалог."
                .into(),
        )
    }
}

#[derive(Clone, Copy, Default, Serialize)]
pub struct TokenUsage {
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
}

impl TokenUsage {
    fn reported(value: &serde_json::Value) -> Option<Self> {
        let count = |key: &str| value.get(key)?.as_u64()?.try_into().ok();
        let usage = Self {
            prompt_tokens: count("prompt_tokens"),
            completion_tokens: count("completion_tokens"),
        };
        (usage.prompt_tokens.is_some() || usage.completion_tokens.is_some()).then_some(usage)
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ModelReply {
    List(Vec<String>),
    Probe(String),
    Answer {
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<TokenUsage>,
        content: String,
        reasoning: Option<String>,
    },
}

#[cfg(any(test, feature = "models-candidate"))]
pub(crate) async fn model_request(
    action: ModelAction,
    server: &str,
    model: Option<&str>,
) -> Result<ModelReply> {
    request_with_messages(action, &Server::local(server)?, model, None, &[], None).await
}

pub(crate) async fn request_with_messages(
    action: ModelAction,
    server: &Server,
    model: Option<&str>,
    messages: Option<&[ChatMessage]>,
    images: &[String],
    stream: Option<&ChatStream>,
) -> Result<ModelReply> {
    request_before(action, server, model, messages, images, stream, None).await
}

pub(crate) async fn request_before(
    action: ModelAction,
    server: &Server,
    model: Option<&str>,
    messages: Option<&[ChatMessage]>,
    images: &[String],
    stream: Option<&ChatStream>,
    deadline: Option<std::time::Instant>,
) -> Result<ModelReply> {
    if deadline.is_some_and(|end| end <= std::time::Instant::now()) {
        return Err(crate::task_store::TEXT_DEADLINE.into());
    }
    let request = request_inner(action, server, model, messages, images, stream);
    match deadline {
        Some(end) => tokio::time::timeout_at(end.into(), request)
            .await
            .map_err(|_| crate::task_store::TEXT_DEADLINE.to_owned())?,
        None => request.await,
    }
}
async fn request_inner(
    action: ModelAction,
    server: &Server,
    model: Option<&str>,
    messages: Option<&[ChatMessage]>,
    images: &[String],
    stream: Option<&ChatStream>,
) -> Result<ModelReply> {
    let progress = stream.map(|s| &s.progress);
    let endpoint = server.endpoint();
    let client = http_client(
        true,
        if matches!(action, ModelAction::Reply) {
            120
        } else {
            30
        },
    )?;
    let value = match action {
        ModelAction::List => {
            model_json(
                server.authorize(client.get(format!("{endpoint}/models"))),
                None,
            )
            .await?
        }
        ModelAction::Probe | ModelAction::Reply => {
            let name = model
                .filter(|v| label_ok(v, 200))
                .ok_or("Сначала выберите модель.")?;
            let probe = [ChatMessage {
                role: "user".into(),
                content: "Ответь одним словом: готово.".into(),
            }];
            let (dialogue, tokens) = if matches!(action, ModelAction::Reply) {
                let dialogue = messages.unwrap_or_default();
                check_messages(dialogue)?;
                (
                    dialogue,
                    stream.and_then(|stream| stream.max_tokens).unwrap_or(4096),
                )
            } else {
                (probe.as_slice(), 256)
            };
            let mut dialogue = serde_json::json!(dialogue);
            if let Some(last) = dialogue
                .as_array_mut()
                .and_then(|rows| rows.last_mut())
                .filter(|_| !images.is_empty())
            {
                let mut parts = vec![serde_json::json!({"type":"text", "text": last["content"]})];
                parts.extend(
                    images.iter().map(
                        |url| serde_json::json!({"type":"image_url", "image_url":{"url":url}}),
                    ),
                );
                last["content"] = serde_json::Value::Array(parts);
            }
            let request = |max_tokens| {
                let body = completion_body(
                    name,
                    &dialogue,
                    max_tokens,
                    progress.is_some(),
                    stream.and_then(|s| s.temperature),
                );
                server
                    .authorize(client.post(format!("{endpoint}/chat/completions")))
                    .json(&body)
            };
            let first = model_json(request(tokens), progress).await?;
            let choice = &first["choices"][0];
            // Some local models use their first output tokens for reasoning.
            if matches!(action, ModelAction::Probe)
                && choice["finish_reason"] == "length"
                && choice["message"]["content"]
                    .as_str()
                    .is_none_or(|s| s.trim().is_empty())
            {
                model_json(request(1024), None).await?
            } else {
                first
            }
        }
    };
    match action {
        ModelAction::List => {
            let list = value["data"]
                .as_array()
                .ok_or("Сервер не вернул список моделей.")?;
            let mut ids = Vec::new();
            for id in list
                .iter()
                .filter_map(|row| row["id"].as_str())
                .filter(|id| label_ok(id, 200))
            {
                if !ids.iter().any(|v| v == id) {
                    ids.push(id.to_owned());
                }
                if ids.len() == 128 {
                    break;
                }
            }
            Ok(ModelReply::List(ids))
        }
        ModelAction::Probe | ModelAction::Reply => {
            let (reply, reasoning) = split_answer(&value["choices"][0]["message"])?;
            if matches!(action, ModelAction::Reply) {
                if reply.encode_utf16().count() > 24_000 {
                    return Err(
                        "Ответ модели слишком длинный. Попросите более короткий ответ.".into(),
                    );
                }
                Ok(ModelReply::Answer {
                    usage: TokenUsage::reported(&value["usage"]),
                    content: reply,
                    reasoning,
                })
            } else {
                Ok(ModelReply::Probe(reply.chars().take(500).collect()))
            }
        }
    }
}

fn reasoning(message: &serde_json::Value) -> Option<&str> {
    ["reasoning_content", "reasoning", "thinking"]
        .iter()
        .filter_map(|key| message[*key].as_str())
        .find(|s| !s.is_empty())
}

fn split_answer(message: &serde_json::Value) -> Result<(String, Option<String>)> {
    let mut text = message["content"].as_str().unwrap_or_default().trim();
    let mut details = reasoning(message).map(str::trim).filter(|s| !s.is_empty());
    if let Some(tagged) = text.strip_prefix("<think>") {
        let (thinking, answer) = tagged
            .split_once("</think>")
            .ok_or("Модель остановилась до итогового ответа. Попробуйте ещё раз.")?;
        details = details.or_else(|| Some(thinking.trim()).filter(|s| !s.is_empty()));
        text = answer.trim();
    }
    if text.is_empty() {
        return Err("Модель не вернула текст ответа.".into());
    }
    Ok((
        text.to_owned(),
        details.map(|s| s.chars().take(24_000).collect()),
    ))
}

async fn model_json(
    request: reqwest::RequestBuilder,
    progress: Option<&Progress>,
) -> Result<serde_json::Value> {
    let response = request
        .send()
        .await
        .map_err(|_| "Сервер модели недоступен. Проверьте адрес и подключение.")?;
    if let Some(channel) = progress {
        if response.status().is_success()
            && response
                .headers()
                .get("content-type")
                .and_then(|s| s.to_str().ok())
                .is_some_and(|s| s.starts_with("text/event-stream"))
        {
            return stream::read(response, channel).await;
        }
    }
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err("Сервер отклонил доступ. Проверьте ключ API и права на модель.".into());
    }
    let bytes = read_response(response, 256 * 1024, "Сервер модели").await?;
    serde_json::from_slice(&bytes).map_err(|_| "Сервер модели не вернул JSON.".into())
}

#[cfg(test)]
#[path = "../../../tests/native-models.rs"]
mod tests;

#[cfg(test)]
mod token_usage_tests {
    use super::TokenUsage;
    use serde_json::json;
    #[test]
    fn preserves_only_reported_nonnegative_integer_counts() {
        let usage =
            TokenUsage::reported(&json!({"prompt_tokens":0,"completion_tokens":12})).unwrap();
        assert_eq!(usage.prompt_tokens, Some(0));
        assert_eq!(usage.completion_tokens, Some(12));
        let partial =
            TokenUsage::reported(&json!({"prompt_tokens":"7","completion_tokens":2})).unwrap();
        assert_eq!(partial.prompt_tokens, None);
        assert!(TokenUsage::reported(&json!({"total_tokens":8,"completion_tokens":-1})).is_none());
    }
}
