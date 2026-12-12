//! Decode OpenAI-compatible server-sent events. Never commit an interrupted reply.
use super::{Progress, Result};
use serde_json::{json, Value};

const BROKEN: &str = "Модель прервала поток ответа.";
const LARGE: &str = "Слишком длинный ответ модели.";

#[derive(Default)]
pub(super) struct Completion {
    line: Vec<u8>,
    bytes: usize,
    content: String,
    reasoning: String,
    finished: bool,
    done: bool,
    usage: Option<super::TokenUsage>,
}

impl Completion {
    pub(super) fn push(&mut self, chunk: &[u8], mut emit: impl FnMut(Value)) -> Result<()> {
        self.bytes += chunk.len();
        if self.bytes > 4 * 1024 * 1024 {
            return Err(LARGE.into());
        }
        for row in chunk.split_inclusive(|c| *c == b'\n') {
            self.line.extend_from_slice(row);
            if self.line.len() > 256 * 1024 {
                return Err(LARGE.into());
            }
            if !row.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.line).map_err(|_| BROKEN)?.trim();
            if let Some(data) = line.strip_prefix("data:") {
                if data.trim() == "[DONE]" {
                    self.done = true;
                    break;
                }
                let json: Value = serde_json::from_str(data).map_err(|_| BROKEN)?;
                if !json["error"].is_null() {
                    return Err(BROKEN.into());
                }
                if let Some(usage) = super::TokenUsage::reported(&json["usage"]) {
                    let prior = self.usage.get_or_insert_with(Default::default);
                    if usage.prompt_tokens.is_some() {
                        prior.prompt_tokens = usage.prompt_tokens;
                    }
                    if usage.completion_tokens.is_some() {
                        prior.completion_tokens = usage.completion_tokens;
                    }
                }
                let choice = &json["choices"][0];
                let delta = &choice["delta"];
                let content = delta["content"].as_str().unwrap_or_default();
                let reasoning = super::reasoning(delta).unwrap_or_default();
                self.content.push_str(content);
                self.reasoning.push_str(reasoning);
                if self.content.len() + self.reasoning.len() > 256 * 1024 {
                    return Err(LARGE.into());
                }
                if !content.is_empty() || !reasoning.is_empty() {
                    emit(json!({"content": content, "reasoning": reasoning}));
                }
                self.finished |= !choice["finish_reason"].is_null();
            }
            self.line.clear();
        }
        Ok(())
    }

    pub(super) fn finish(&self) -> Result<Value> {
        if !self.finished && !self.done {
            return Err(BROKEN.into());
        }
        Ok(json!({"usage":self.usage,"choices": [{"message": {
            "content": self.content, "reasoning_content": self.reasoning,
        }}]}))
    }
}

pub(super) async fn read(mut response: reqwest::Response, progress: &Progress) -> Result<Value> {
    let mut completion = Completion::default();
    while let Some(chunk) = response.chunk().await.map_err(|_| BROKEN)? {
        completion.push(&chunk, |part| {
            let _ = progress.send(part);
        })?;
        if completion.done {
            break;
        }
    }
    if !completion.done && !completion.line.is_empty() {
        completion.push(b"\n", |part| {
            let _ = progress.send(part);
        })?;
    }
    completion.finish()
}
