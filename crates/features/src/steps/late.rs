//! An agent told to stop, waited for a while at most, as a scenario ends or cuts its server off. One slower than
//! that goes on with its pass and keeps its apps.json, which makes its folder again if the scenario has removed it
//! (a features run at a load of 67 left one so): its folder goes once it has stopped, and the run waits for such
//! agents before it looks for folders left behind.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::server_data::Writes;
use super::time_that_ran::Limit;

/// The run's own: its scenarios share one process, and are waited for together at its end.
static OF_THE_RUN: Late = Late::new();

/// `Late::wait`, for an agent of the run.
pub(crate) fn wait<T: Send + 'static>(
    thread: JoinHandle<T>,
    folder: &Path,
    writes: Writes,
    within: Duration,
) {
    OF_THE_RUN.wait(thread, folder, writes, within);
}

/// `Late::ended`, for the agents of the run.
pub(crate) fn ended(within: Duration) -> Vec<PathBuf> {
    OF_THE_RUN.ended(within)
}

/// The agents that outlived their wait: each one's folder, and the thread that removes it once the agent stops. Each
/// test has one of its own, as under `cargo test` they share a process.
struct Late(Mutex<Vec<(PathBuf, JoinHandle<()>)>>);

impl Late {
    const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// Waits up to `within` for `thread`, the loop of the agent whose folder is `folder`, to end once told to stop.
    /// Past that, its folder goes once it has ended, if its server has gone by then (`writes`).
    fn wait<T: Send + 'static>(
        &self,
        thread: JoinHandle<T>,
        folder: &Path,
        writes: Writes,
        within: Duration,
    ) {
        let limit = Limit::of(within);
        // Only told, once it has stopped; the wait ends by the limit above.
        // ast-grep-ignore: step-limit-counts-a-halt
        let told = Instant::now();
        while !thread.is_finished() && !limit.is_over() {
            std::thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
            return;
        }
        eprintln!(
            "the agent of {} had not stopped {} s after it was told to: its folder goes once it has",
            folder.display(),
            within.as_secs()
        );
        let named = folder.to_owned();
        let folder = folder.to_owned();
        let reaper = std::thread::spawn(move || {
            let _ = thread.join();
            // A server cut off in its scenario keeps its folder until the scenario ends; that removal is its own.
            if writes.gone() {
                let _ = std::fs::remove_dir_all(&folder);
            }
            eprintln!(
                "the agent of {} stopped {:.1} s after it was told to",
                folder.display(),
                told.elapsed().as_secs_f64()
            );
        });
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push((named, reaper));
    }

    /// Waits up to `within` for every agent that outlived its wait to end; the folders of those that have not.
    fn ended(&self, within: Duration) -> Vec<PathBuf> {
        let limit = Limit::of(within);
        loop {
            let waiting: Vec<PathBuf> = {
                let mut late = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                let (finished, waiting): (Vec<_>, Vec<_>) =
                    std::mem::take(&mut *late).into_iter().partition(|(_, reaper)| reaper.is_finished());
                *late = waiting;
                for (_, reaper) in finished {
                    let _ = reaper.join();
                }
                late.iter().map(|(folder, _)| folder.clone()).collect()
            };
            if waiting.is_empty() || limit.is_over() {
                return waiting;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
#[path = "late_tests.rs"]
mod tests;
