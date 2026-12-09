//! Cancels one network request without aborting unrelated turns.
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

type Abort = Box<dyn FnOnce() + Send>;
enum State {
    Running(Option<Abort>),
    Cancelled(Instant),
}

#[derive(Default)]
pub struct Cancellations(Mutex<HashMap<String, State>>);

impl Cancellations {
    pub fn begin(&self, id: &str) -> Result<Run<'_>, String> {
        if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
            return Err("Неизвестный запуск.".into());
        }
        let mut runs = self.0.lock().unwrap_or_else(|e| e.into_inner());
        runs.retain(|_, state| !matches!(state, State::Cancelled(t) if t.elapsed() > Duration::from_secs(30)));
        if let Some(state) = runs.get(id) {
            return Err(match state {
                State::Cancelled(_) => "Запуск остановлен.",
                State::Running(_) => "Такой запуск уже выполняется.",
            }
            .into());
        }
        if runs.len() >= 128 {
            return Err("Слишком много запусков.".into());
        }
        runs.insert(id.into(), State::Running(None));
        Ok(Run {
            owner: self,
            id: id.into(),
        })
    }

    pub fn cancel(&self, id: &str) {
        if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
            return;
        }
        let mut runs = self.0.lock().unwrap_or_else(|e| e.into_inner());
        runs.retain(|_, state| !matches!(state, State::Cancelled(t) if t.elapsed() > Duration::from_secs(30)));
        if runs.len() >= 128 && !runs.contains_key(id) {
            return;
        }
        if let Some(State::Running(Some(abort))) =
            runs.insert(id.into(), State::Cancelled(Instant::now()))
        {
            drop(runs);
            abort();
        }
    }

    pub fn cancel_all(&self) {
        let mut runs = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let ids: Vec<_> = runs.keys().cloned().collect();
        for id in ids {
            if let Some(State::Running(Some(abort))) =
                runs.insert(id, State::Cancelled(Instant::now()))
            {
                abort();
            }
        }
    }
}

pub struct Run<'a> {
    owner: &'a Cancellations,
    id: String,
}
impl Run<'_> {
    pub fn stopped(&self) -> bool {
        !matches!(
            self.owner
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&self.id),
            Some(State::Running(_))
        )
    }
    pub fn set_abort(&self, abort: Abort) {
        let mut runs = self.owner.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(State::Running(slot)) = runs.get_mut(&self.id) {
            *slot = Some(abort);
        } else {
            drop(runs);
            abort();
        }
    }
}
impl Drop for Run<'_> {
    fn drop(&mut self) {
        self.owner
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    const A: &str = "00000000-0000-0000-0000-000000000001";
    const B: &str = "00000000-0000-0000-0000-000000000002";

    #[test]
    fn cancellation_before_launch_and_during_stream_does_not_stop_another_run() {
        let pool = Cancellations::default();
        pool.cancel(B);
        assert!(pool.begin(B).is_err());
        let run = pool.begin(A).unwrap();
        assert!(pool.begin(A).is_err());
        let flag = Arc::new(AtomicBool::new(false));
        let check = flag.clone();
        run.set_abort(Box::new(move || check.store(true, Ordering::SeqCst)));
        pool.cancel(A);
        assert!(flag.load(Ordering::SeqCst));
    }
}
