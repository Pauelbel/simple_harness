// Host-only adapter. No command advertises this path until native owner review is verified.
use super::*;
use crate::models::{server::Server, tool_requests};
use serde_json::{json, Value};

const NAME: &str = "search_published_skills";

fn decode(
    reply: Value,
    scope: &str,
    continuing: bool,
) -> std::result::Result<TextStep<Value>, String> {
    let Some(call) = reply.get("call") else {
        if reply["content"].is_string() {
            return Ok(TextStep::Final(reply));
        }
        return Err("Нет текстового ответа.".into());
    };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Arguments {
        query: String,
    }
    let args: Arguments = serde_json::from_value(call["arguments"].clone())
        .map_err(|_| "Неверные аргументы поиска.")?;
    let id = call["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 120 && !s.chars().any(char::is_control))
        .ok_or("Неверный идентификатор поиска.")?;
    if continuing || call["name"] != NAME || args.query != scope {
        return Err("Вызов вне разрешённой области.".into());
    }
    Ok(TextStep::CatalogSearch {
        call_id: id.into(),
        query: args.query,
    })
}

impl TaskStore {
    // Called by the native owner of the running attempt before handing it off.
    // The normal registered route remains text-only until native acceptance.
    pub(crate) fn review_catalog_query(
        &self,
        app: &tauri::AppHandle,
        binding: &ChatBinding,
        task: &str,
        run: i64,
        query: &str,
        stopped: &dyn Fn() -> bool,
    ) -> Result<bool> {
        if query.trim().is_empty()
            || query.chars().count() > 160
            || query.chars().any(char::is_control)
        {
            return Err("Недопустимый запрос поиска.".into());
        }
        let valid = |db: &Connection| -> rusqlite::Result<i64> {
            db.query_row(
                include_str!("catalog_review.sql"),
                params![binding.bot_id, binding.chat_id, task, run],
                |r| r.get(0),
            )
        };
        valid(&self.open()?)?;
        let approved = crate::bot_files::confirm_catalog(app, &binding.bot_id, query, stopped);
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        valid(&tx)?;
        let detail: String = tx.query_row(
            "SELECT json_object('scope','search_published_skills','query',?)",
            [query],
            |r| r.get(0),
        )?;
        let request = Self::record_permission_request(&tx, run, &detail)?;
        let accepted = approved && !stopped();
        Self::record_decision(
            &tx,
            request,
            if accepted {
                None
            } else {
                Some("Поиск не подтверждён.")
            },
        )?;
        tx.commit()?;
        Ok(accepted)
    }

    pub(crate) fn dispatch_catalog_model(
        &self,
        db: Connection,
        binding: &ChatBinding,
        task: String,
        server: &Server,
        model: &str,
        messages: &[Value],
        stopped: impl Fn() -> bool,
    ) -> Result<Value> {
        let id = task.clone();
        let mut history = messages.to_vec();
        self.dispatch_text_steps(
            db,
            binding,
            task,
            TextClaim::ApprovedCatalog,
            &stopped,
            |updates, deadline, phase| {
                let read = self.open().map_err(|e| e.to_string())?;
                let scope = Self::catalog_scope(&read, binding, &id)
                    .map_err(|e| e.to_string())?
                    .ok_or("Нет разрешения владельца на поиск.")?;
                let mut outbound = history.clone();
                let mut tools = Vec::new();
                if let Some(saved) = phase {
                    if saved.query != scope {
                        return Err("Разрешение изменилось.".into());
                    }
                    outbound.push(json!({"role":"assistant","content":null,"tool_calls":[{
                    "id":saved.call_id,"type":"function","function":{"name":NAME,
                    "arguments":json!({"query":saved.query}).to_string()}}]}));
                    outbound.push(
                    json!({"role":"tool","tool_call_id":saved.call_id,"content":saved.metadata}),
                );
                } else {
                    tools.push(
                        json!({"type":"function","function":{"name":NAME,"parameters":{
                    "type":"object","additionalProperties":false,"required":["query"],
                    "properties":{"query":{"type":"string","enum":[scope]}}}}}),
                    );
                }
                for update in updates {
                    let message = json!({"role":"user","content":update});
                    history.push(message.clone());
                    outbound.push(message);
                }
                let end = deadline.unwrap_or_else(|| {
                    std::time::Instant::now() + std::time::Duration::from_secs(120)
                });
                if stopped() || std::time::Instant::now() >= end {
                    return Err(TEXT_DEADLINE.into());
                }
                let reply = tauri::async_runtime::block_on(async {
                    let mut pending = Box::pin(tool_requests::request(
                        server, model, &outbound, &tools, 512, 8192, None,
                    ));
                    loop {
                        if stopped() {
                            return Err("Запуск остановлен.".to_owned());
                        }
                        let now = std::time::Instant::now();
                        if now >= end {
                            return Err(TEXT_DEADLINE.to_owned());
                        }
                        let poll = end.min(now + std::time::Duration::from_millis(50));
                        if let Ok(result) =
                            tokio::time::timeout_at(poll.into(), pending.as_mut()).await
                        {
                            return result;
                        }
                    }
                })?;
                decode(reply, &scope, phase.is_some())
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_call_is_bound_to_owner_query_and_id() {
        let mut reply = json!({"call":{"id":"c-7","name":NAME,"arguments":{"query":"approved"}}});
        assert!(
            matches!(decode(reply.clone(),"approved",false),Ok(TextStep::CatalogSearch{call_id,..}) if call_id=="c-7")
        );
        assert!(decode(reply.clone(), "other", false).is_err());
        assert!(decode(reply.clone(), "approved", true).is_err());
        reply["call"]["arguments"]["owner"] = json!("other");
        assert!(decode(reply, "approved", false).is_err());
    }
}
