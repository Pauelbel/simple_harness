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

fn bounded_request(
    server: &Server,
    model: &str,
    outbound: &[Value],
    tools: &[Value],
    deadline: Option<std::time::Instant>,
    stopped: &dyn Fn() -> bool,
) -> std::result::Result<Value, String> {
    let end =
        deadline.unwrap_or_else(|| std::time::Instant::now() + std::time::Duration::from_secs(120));
    if stopped() || std::time::Instant::now() >= end {
        return Err(TEXT_DEADLINE.into());
    }
    tauri::async_runtime::block_on(async {
        let mut pending = Box::pin(tool_requests::request(
            server, model, outbound, tools, 512, 8192, None,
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
            if let Ok(result) = tokio::time::timeout_at(poll.into(), pending.as_mut()).await {
                return result;
            }
        }
    })
}

impl CatalogCheckpoint {
    fn append_messages(&self, outbound: &mut Vec<Value>) {
        outbound.push(json!({"role":"assistant","content":null,"tool_calls":[{
                    "id":self.call_id,"type":"function","function":{"name":NAME,
                    "arguments":json!({"query":self.query}).to_string()}}]}));
        outbound.push(json!({"role":"tool","tool_call_id":self.call_id,"content":self.metadata}));
    }
    pub(crate) fn finish_catalog(
        &self,
        server: &Server,
        model: &str,
        mut messages: Vec<Value>,
        deadline: Option<std::time::Instant>,
        stopped: &dyn Fn() -> bool,
    ) -> std::result::Result<crate::models::ModelReply, String> {
        self.append_messages(&mut messages);
        let reply = bounded_request(server, model, &messages, &[], deadline, stopped)?;
        catalog_answer(reply)
    }
}
pub(crate) fn catalog_answer(
    reply: Value,
) -> std::result::Result<crate::models::ModelReply, String> {
    Ok(crate::models::ModelReply::Answer {
        content: reply["content"]
            .as_str()
            .ok_or("Нет итогового текста.")?
            .into(),
        reasoning: reply["reasoning"].as_str().map(str::to_owned),
        usage: None,
    })
}

impl TaskStore {
    pub(crate) fn claim_catalog_review(
        &self,
        db: &mut Connection,
        binding: &ChatBinding,
        id: &str,
        stopped: &dyn Fn() -> bool,
    ) -> Result<i64> {
        self.claim_text(db, binding, id, TextClaim::Queued, stopped)
    }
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
        delivered: &mut Vec<String>,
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
                    saved.append_messages(&mut outbound);
                } else {
                    tools.push(
                        json!({"type":"function","function":{"name":NAME,"parameters":{
                    "type":"object","additionalProperties":false,"required":["query"],
                    "properties":{"query":{"type":"string","enum":[scope]}}}}}),
                    );
                }
                delivered.extend_from_slice(updates);
                for update in updates {
                    let message = json!({"role":"user","content":update});
                    history.push(message.clone());
                    outbound.push(message);
                }
                let reply = bounded_request(server, model, &outbound, &tools, deadline, &stopped)?;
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
