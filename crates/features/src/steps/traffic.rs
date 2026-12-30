//! Requests that keep arriving at an app until a step ends them, and waiting for the router to report what they did.
//!
//! The runner polls every scenario from one task, so a step of another scenario that blocks holds up this one's next
//! look, for seconds on a busy machine, while requests, the router and its reports go on beside it. The router
//! remembers ten seconds. A step that sent so many requests and looked once they were answered found nothing left of
//! them (#1549), and the agent, whose turn is a later step, would have too. So whoever waits for a report keeps its
//! requests arriving until after the turn that reads it.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;
use weft_contracts::RouterLoad;

use super::time_that_ran::Limit;

/// A request's status and body.
type Answer = (u16, String);

/// Clients that each send a request, and the next one 10 ms after its answer, until they are told to stop: by a step,
/// or by their scenario's end.
#[derive(Debug)]
pub(crate) struct Traffic {
    stop: Arc<AtomicBool>,
    answers: Arc<Mutex<Vec<Answer>>>,
    clients: Vec<tokio::task::JoinHandle<()>>,
}

impl Traffic {
    /// `clients` of them, each sending with `send`, which is given the client's number.
    pub(super) fn keep<F, S>(clients: u32, send: F) -> Self
    where
        F: Fn(u32) -> S + Clone + Send + 'static,
        S: Future<Output = Answer> + Send,
    {
        let (stop, answers) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
        let client = |n| {
            let (stop, answers, send) = (Arc::clone(&stop), Arc::clone(&answers), send.clone());
            tokio::spawn(async move {
                while !stop.load(Ordering::SeqCst) {
                    let answer = send(n).await;
                    answers.lock().unwrap().push(answer);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
        };
        let clients = (0..clients).map(client).collect();
        Self { stop, answers, clients }
    }

    /// How many requests were answered so far.
    pub(super) fn answered(&self) -> u64 {
        self.answers.lock().unwrap().len() as u64
    }

    /// Sends no more: those in flight are still answered.
    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Stops, waits for the requests in flight, and gives what every request was answered.
    pub(super) async fn end(&mut self) -> Vec<Answer> {
        self.stop();
        for client in self.clients.drain(..) {
            client.await.unwrap();
        }
        self.answers.lock().unwrap().clone()
    }
}

impl Drop for Traffic {
    fn drop(&mut self) {
        self.stop();
    }
}

/// How many requests were answered so far, and how many of them with each status: `40 answered {502: 40}`.
pub(super) fn by_status(answers: &Mutex<Vec<Answer>>) -> String {
    let answers = answers.lock().unwrap();
    let mut counts = BTreeMap::<u16, usize>::new();
    for (status, _) in answers.iter() {
        *counts.entry(*status).or_default() += 1;
    }
    format!("{} answered {counts:?}", answers.len())
}

/// Waits for `more` answers that `counts` accepts, `wanted` in words, to requests sent one after another. Each has
/// `within` from the one before it, and never all of them together: with little of a processor twenty were answered in a
/// few seconds each, nineteen of them in the minute they had, and the step said that they had stopped (#1957). When one
/// has not come in that time the step fails, with what was answered and what `waiting` says of the one that was not. It
/// does not say that requests stopped being answered: those that `counts` refuses may still be.
pub(super) async fn answers_go_on(
    answers: &Mutex<Vec<Answer>>,
    (more, wanted): (usize, &str),
    within: Duration,
    counts: impl Fn(&Answer) -> bool,
    waiting: impl Fn() -> String,
) {
    let counted = || answers.lock().unwrap().iter().filter(|answer| counts(answer)).count();
    let before = counted();
    let (mut came, mut limit) = (before, Limit::of(within));
    while came < before + more {
        tokio::time::sleep(Duration::from_millis(10)).await;
        // Judged before the look, so that however long this step was held up, one look is taken after the limit.
        let over = limit.is_over();
        let now = counted();
        if now > came {
            came = now;
            limit = Limit::of(within);
            continue;
        }
        assert!(
            !over,
            "{} of {wanted} came, and {within:?} went by without one more of them; {}; {}",
            came - before,
            by_status(answers),
            waiting()
        );
    }
}

/// Waits until the router's report in `load` is one that `enough` accepts. When none is `within` that long, it fails
/// with `sent`, what `traffic` was answered, what the reports held meanwhile, and the longest it went without looking.
pub(super) async fn reported(
    load: &Path,
    within: Duration,
    (sent, traffic): (&str, &Traffic),
    enough: impl Fn(&RouterLoad) -> bool,
) {
    let limit = Limit::of(within);
    // Only told: when the router reported what, and the longest between two looks.
    // ast-grep-ignore: step-limit-counts-a-halt
    let since = Instant::now();
    let (mut looked, mut longest) = (since, Duration::ZERO);
    let mut held: Vec<(Duration, String)> = Vec::new();
    loop {
        longest = longest.max(looked.elapsed());
        // Only told, as above.
        // ast-grep-ignore: step-limit-counts-a-halt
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
            !limit.is_over(),
            "{sent}, {}; the router reported {}; the longest between two looks was {:.1} s",
            by_status(&traffic.answers),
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
