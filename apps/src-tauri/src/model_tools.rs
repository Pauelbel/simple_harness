//! OpenAI-compatible structured tools. Only the local model receives local file results.
use super::{http_client, label_ok, model_json, server::Server, split_answer, Result};
use serde_json::{json, Value};

pub(crate) async fn request(
    server: &Server,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    reserve: usize,
    maximum: usize,
) -> Result<Value> {
    if !server.endpoint().starts_with("http://127.0.0.1:")
        && !server.endpoint().starts_with("http://[::1]:")
    {
        return Err(
            "Файловые инструменты доступны только для локального HTTP-сервера модели.".into(),
        );
    }
    if !label_ok(model, 200)
        || messages.is_empty()
        || messages.len() > 54
        || tools.len() > 6
        || !(64..=4096).contains(&reserve)
        || !(512..=131072).contains(&maximum)
    {
        return Err("Неверные параметры вызова инструментов.".into());
    }
    let body = json!({"model":model,"messages":messages,"tools":tools,"max_tokens":reserve,"stream":false,"parallel_tool_calls":false});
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
