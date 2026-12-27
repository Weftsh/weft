//! Requests that keep arriving at an app until a step ends them, and waiting for the router to report what they did.
//!
//! The runner polls every scenario from one task, so a step of another scenario that blocks holds up this one's next
//! look, for seconds on a busy machine, while requests, the router and its reports go on beside it. The router
//! remembers ten seconds. A step that sent so many requests and looked once they were answered found nothing left of
//! them (#1549), and the agent, whose turn is a later step, would have too. So whoever waits for a report keeps its
//! requests arriving until after the turn that reads it.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tokio::time::Instant;
use weft_contracts::RouterLoad;

/// A request's status and body.
type Answer = (u16, String);

/// Clients that each send a request, and the next one 10 ms after its answer, until they are told to stop: by a step,
/// or by their scenario's end.
#[derive(Debug)]
pub(crate) struct Traffic {
    stop: Arc<AtomicBool>,
    answered: Arc<AtomicU64>,
    clients: Vec<tokio::task::JoinHandle<Vec<Answer>>>,
    answers: Vec<Answer>,
}

impl Traffic {
    /// `clients` of them, each sending with `send`, which is given the client's number.
    pub(super) fn keep<F, S>(clients: u32, send: F) -> Self
    where
        F: Fn(u32) -> S + Clone + Send + 'static,
        S: Future<Output = Answer> + Send,
    {
        let (stop, answered) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let client = |n| {
            let (stop, answered, send) = (Arc::clone(&stop), Arc::clone(&answered), send.clone());
            tokio::spawn(async move {
                let mut answers = Vec::new();
                while !stop.load(Ordering::SeqCst) {
                    answers.push(send(n).await);
                    answered.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                answers
            })
        };
        let clients = (0..clients).map(client).collect();
        Self { stop, answered, clients, answers: Vec::new() }
    }

    /// How many requests were answered so far.
    pub(super) fn answered(&self) -> u64 {
        self.answered.load(Ordering::SeqCst)
    }

    /// Sends no more: those in flight are still answered.
    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Stops, waits for the requests in flight, and gives what every request was answered.
    pub(super) async fn end(&mut self) -> &[Answer] {
        self.stop();
        for client in self.clients.drain(..) {
            self.answers.extend(client.await.unwrap());
        }
        &self.answers
    }
}

impl Drop for Traffic {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Waits until the router's report in `load` is one that `enough` accepts. When none is `within` that long, it fails
/// with `sent`, what the reports held meanwhile, and the longest it went without looking.
pub(super) async fn reported(
    load: &Path,
    within: Duration,
    sent: impl Fn() -> String,
    enough: impl Fn(&RouterLoad) -> bool,
) {
    let since = Instant::now();
    let (mut looked, mut longest) = (since, Duration::ZERO);
    let mut held: Vec<(Duration, String)> = Vec::new();
    loop {
        longest = longest.max(looked.elapsed());
        looked = Instant::now();
        let report = read(load);
        if enough(&report) {
            return;
        }
        let (at, says) = (since.elapsed(), in_short(&report));
        // One a second at most: the features' router reports ten times as often.
        if held.last().is_none_or(|(then, said)| *said != says && at - *then >= Duration::from_secs(1)) {
            held.push((at, says));
        }
        assert!(
            at < within,
            "{}; the router reported {}; the longest between two looks was {:.1} s",
            sent(),
            held.iter().map(|(at, says)| format!("[{:.1} s: {says}]", at.as_secs_f64())).collect::<String>(),
            longest.as_secs_f64()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// What the router last reported of its apps' load, as the agent reads it: nothing before its first report.
fn read(load: &Path) -> RouterLoad {
    std::fs::read(load).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn in_short(report: &RouterLoad) -> String {
    let peaks = report.peaks.values().map(|peak| format!("{peak} in flight at most"));
    let answers = report.answers.values().map(|a| {
        let (answered, ms, busiest) = (a.answered, a.median_us / 1_000, a.busiest_replica);
        format!("{answered} answered, the middle one in {ms} ms, {busiest} at one replica")
    });
    let said: Vec<String> = peaks.chain(answers).collect();
    if said.is_empty() { "nothing".to_owned() } else { said.join(", ") }
}

#[cfg(test)]
#[path = "traffic_tests.rs"]
mod tests;
