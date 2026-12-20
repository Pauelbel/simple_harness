//! A cancelled HTTP future is dropped in its own command. Hiding the window
//! leaves streams running, while a full exit wakes every pending request.
use super::Result;
use std::{
    collections::HashMap,
    future::{poll_fn, Future},
    pin::pin,
    sync::Mutex,
    task::Poll,
    time::{Duration, Instant},
};
use tauri::async_runtime::{channel, Sender};

const STOPPED: &str = "Ответ остановлен.";

#[derive(Default)]
struct Pending {
    active: HashMap<String, Sender<()>>,
    // The cancel command can arrive before attachment loading finishes.
    early: HashMap<String, Instant>,
    sequence: u64,
    closing: bool,
}

#[derive(Default)]
pub(crate) struct Requests(Mutex<Pending>);

struct Guard<'a>(&'a Requests, String);

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.pending().active.remove(&self.1);
    }
}

fn valid(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

impl Requests {
    fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn cancel(&self, id: &str) {
        if !valid(id) {
            return;
        }
        let mut pending = self.pending();
        if let Some(stop) = pending.active.get(id) {
            let _ = stop.try_send(());
        } else {
            pending
                .early
                .retain(|_, t| t.elapsed() < Duration::from_secs(30));
            if pending.early.len() < 128 {
                pending.early.insert(id.into(), Instant::now());
            }
        }
    }

    pub fn shutdown(&self) {
        let mut pending = self.pending();
        pending.closing = true;
        pending.active.clear();
    }

    pub async fn run<T>(
        &self,
        id: Option<&str>,
        request: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let (stop, mut cancelled) = channel(1);
        let _guard = {
            let mut pending = self.pending();
            if pending.closing {
                return Err("Приложение завершает работу.".into());
            }
            let key = if let Some(id) = id {
                if !valid(id) || pending.active.contains_key(id) {
                    return Err("Некорректный или повторный идентификатор запроса.".into());
                }
                if pending
                    .early
                    .remove(id)
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
                {
                    return Err(STOPPED.into());
                }
                id.to_owned()
            } else {
                pending.sequence += 1;
                format!("internal-{}", pending.sequence)
            };
            if pending.active.len() >= 8 {
                return Err("Дождитесь окончания текущих запросов.".into());
            }
            pending.active.insert(key.clone(), stop);
            Guard(self, key)
        };
        let mut request = pin!(request);
        poll_fn(|cx| {
            if cancelled.poll_recv(cx).is_ready() {
                return Poll::Ready(Err(STOPPED.into()));
            }
            request.as_mut().poll(cx)
        })
        .await
    }
}

#[cfg(test)]
#[path = "../../../tests/native-model-requests.rs"]
mod tests;
