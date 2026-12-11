//! OpenAI-compatible structured tools. Only the local model receives local file results.
use super::{http_client, label_ok, model_json, server::Server, split_answer, Result};
use serde_json::{json, Value};

fn request_body(
    model: &str,
    messages: &[Value],
    tools: &[Value],
    reserve: usize,
    temperature: Option<f64>,
) -> Value {
    let mut body = super::completion_body(model, &json!(messages), reserve, false, temperature);
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["parallel_tool_calls"] = json!(false);
    }
    body
}

pub(crate) fn message_budget(
    model: &str,
    tools: &[Value],
    reserve: usize,
    maximum: usize,
    temperature: Option<f64>,
) -> Result<usize> {
    let overhead = request_body(model, &[], tools, reserve, temperature)
        .to_string()
        .len()
        - 2;
    maximum
        .checked_sub(overhead)
        .filter(|space| *space > 0)
        .ok_or_else(|| "Для инструментов требуется большее окно модели.".to_owned())
}

pub(crate) async fn request(
    server: &Server,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    reserve: usize,
    maximum: usize,
    temperature: Option<f64>,
) -> Result<Value> {
    if !server.is_local_http() {
        return Err(
            "Файловые инструменты доступны только для локального HTTP-сервера модели.".into(),
        );
    }
    if !label_ok(model, 200)
        || messages.is_empty()
        || messages.len() > 54
        || tools.len() > 12
        || !(64..=4096).contains(&reserve)
        || !(512..=131072).contains(&maximum)
    {
        return Err("Неверные параметры вызова инструментов.".into());
    }
    let body = request_body(model, messages, tools, reserve, temperature);
    if body.to_string().len() > maximum {
        return Err("Схемы и результаты инструментов не помещаются в рабочее окно.".into());
    }
    let client = http_client(true, 120)?;
    let value = model_json(
        server
            .authorize(client.post(format!("{}/chat/completions", server.endpoint())))
            .json(&body),
        None,
    )
    .await?;
    let message = &value["choices"][0]["message"];
    if let Some(calls) = message["tool_calls"]
        .as_array()
        .filter(|calls| !calls.is_empty())
    {
        if calls.len() != 1 {
            return Err("Модель должна запрашивать один инструмент за шаг.".into());
        }
        let call = &calls[0];
        let id = call["id"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 120)
            .ok_or("У вызова нет идентификатора.")?;
        let name = call["function"]["name"]
            .as_str()
            .ok_or("У вызова нет имени.")?;
        if !tools
            .iter()
            .any(|tool| tool["function"]["name"].as_str() == Some(name))
        {
            return Err("Модель запросила недоступный инструмент.".into());
        }
        let args = call["function"]["arguments"]
            .as_str()
            .filter(|s| s.len() <= 37000)
            .ok_or("Не удалось прочитать аргументы.")?;
        let args: Value =
            serde_json::from_str(args).map_err(|_| "Модель вернула неверный JSON аргументов.")?;
        if !args.is_object() {
            return Err("Аргументы инструмента должны быть объектом.".into());
        }
        return Ok(json!({"call":{"id":id,"name":name,"arguments":args}}));
    }
    let (content, reasoning) = split_answer(message)?;
    if content.len() > 48000 {
        return Err("Ответ модели слишком длинный.".into());
    }
    Ok(json!({"content":content,"reasoning":reasoning}))
}
