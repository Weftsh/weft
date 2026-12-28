//! The threads the agent starts beside its loops and goes on without: a build or a cache on its way to the team's
//! bucket, a cron's call or run, a background job's delivery. Each ends by itself. An agent that stops is a process
//! that ends, which cuts them off; a scenario's agent stops in a process that goes on, so whoever takes its folder away
//! waits for them first. One still keeping a build made the folder of an ended scenario again.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// Those of one agent that may still be running.
#[derive(Debug, Clone, Default)]
pub struct Beside(Arc<Mutex<Vec<JoinHandle<()>>>>);

impl Beside {
    /// Runs `work`, which ends by itself, on a thread of its own.
    pub fn start(&self, work: impl FnOnce() + Send + 'static) {
        self.hold([std::thread::spawn(work)]);
    }

    /// Remembers `started` for as long as they run.
    pub(crate) fn hold(&self, started: impl IntoIterator<Item = JoinHandle<()>>) {
        let mut threads = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        threads.retain(|thread| !thread.is_finished());
        threads.extend(started);
    }

    /// Hands over those still running, to wait for.
    pub fn under_way(&self) -> Vec<JoinHandle<()>> {
        let mut threads = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        threads.retain(|thread| !thread.is_finished());
        threads
    }
}

impl crate::Agent {
    /// The threads it started and goes on without.
    pub fn threads_beside(&self) -> Beside {
        self.beside.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn hands_over_the_threads_still_running_and_forgets_those_that_ended() {
        let (beside, (go, told)) = (Beside::default(), channel::<()>());
        let ended = std::thread::spawn(|| ());
        while !ended.is_finished() {
            std::thread::yield_now();
        }
        beside.hold([ended]);
        assert!(beside.under_way().is_empty(), "it had ended");
        beside.start(move || told.recv().unwrap());
        let running = beside.under_way();
        assert_eq!(running.len(), 1);
        go.send(()).unwrap();
        running.into_iter().for_each(|thread| thread.join().unwrap());
        assert!(beside.under_way().is_empty(), "handed over once");
    }
}
