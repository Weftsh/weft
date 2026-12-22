//! Spreading each app's requests over its replicas, and saying how busy they were (decision 0035): every request
//! goes to the replica with the fewest in flight, counted until its answer has been sent, and every second the
//! router writes what it saw for the agent beside it (`<data>/load.json`): each app's busiest moment since the
//! last report, what is in flight at each replica, and the generation of the upstreams it was sending to, so
//! the agent stops a replica only once the router has let go of it (`specs/tla/Replicas.tla`). A request is
//! counted as matched to its app from the moment the router reads its route until it is sent to a replica, so
//! the agent keeps an app published while a request may still go to it. Each answer a replica gives is timed to
//! its head, so the agent can learn how many requests one replica takes before it answers slower (decision 0170).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_contracts::RouterLoad;
use weft_domain::{Answers, Latencies};

#[derive(Debug, Default)]
pub(crate) struct Load {
    counts: Mutex<Counts>,
}

#[derive(Debug, Default)]
struct Counts {
    /// Requests in flight, by replica address.
    by_address: BTreeMap<String, u32>,
    /// The app each replica with requests in flight serves, by its address.
    app_at: BTreeMap<String, String>,
    /// Requests in flight, by app.
    by_app: BTreeMap<String, u32>,
    /// What each app did since the last report.
    window: Window,
    /// The windows of the reports before, each with when it closed, newest last: the agent looks less often
    /// than the router reports.
    recent: VecDeque<(u64, Window)>,
    /// Requests matched to each app and not yet sent to a replica.
    matched: BTreeMap<String, u32>,
    /// Turns taken, so replicas tied for the fewest in flight take requests in turn.
    turn: usize,
}

/// What each app did in one window.
#[derive(Debug, Default)]
struct Window {
    /// Its busiest moment.
    peaks: BTreeMap<String, u32>,
    /// The most requests one of its replicas had in flight at once.
    busiest: BTreeMap<String, u32>,
    /// How long its replicas took to start each answer, in microseconds.
    answers: BTreeMap<String, Latencies>,
}

/// How far back a report reaches, in milliseconds: ten of the router's one-second windows, and as many more as
/// were reported in that time (a router stopping reports once more, and the features report ten times a second).
const SPAN_MS: u64 = 10_000;

/// The most windows a report keeps, however often the router reports.
const MOST_WINDOWS: usize = 1_000;

/// One request matched to an app, until it is sent to a replica or answered without one.
#[derive(Debug)]
pub(crate) struct Matched {
    load: Arc<Load>,
    app: String,
    sent: AtomicBool,
}

/// One request in flight at a replica, until dropped (when its answer has been sent).
#[derive(Debug)]
pub(crate) struct InFlight {
    load: Arc<Load>,
    app: String,
    address: String,
    sent: Instant,
}

impl Load {
    fn counts(&self) -> MutexGuard<'_, Counts> {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a request as matched to `app` until the returned guard is sent on or dropped. The caller holds
    /// the routing table's lock, so a report sees either this request or a table the router read after it.
    pub(crate) fn matching(self: &Arc<Self>, app: &str) -> Matched {
        *self.counts().matched.entry(app.to_owned()).or_default() += 1;
        Matched { load: Arc::clone(self), app: app.to_owned(), sent: AtomicBool::new(false) }
    }

    /// The replica among `addresses` with the fewest requests in flight (in turn, on a tie), counted as
    /// having one more until the returned guard is dropped, and no longer as matched. The caller holds the
    /// upstreams' lock, so a report sees either this request in flight or upstreams the router read after it.
    pub(crate) fn send(
        self: &Arc<Self>,
        matched: &Matched,
        addresses: &[String],
    ) -> Option<(String, InFlight)> {
        let mut counts = self.counts();
        let app = matched.app.as_str();
        let start = counts.turn % addresses.len().max(1);
        counts.turn = counts.turn.wrapping_add(1);
        let address = addresses
            .iter()
            .cycle()
            .skip(start)
            .take(addresses.len())
            .min_by_key(|a| counts.by_address.get(*a).copied().unwrap_or(0))?
            .clone();
        if !matched.sent.swap(true, Ordering::SeqCst) {
            forget(&mut counts.matched, app);
        }
        let at_replica = {
            let at_replica = counts.by_address.entry(address.clone()).or_default();
            *at_replica += 1;
            *at_replica
        };
        counts.app_at.insert(address.clone(), app.to_owned());
        let now = {
            let in_app = counts.by_app.entry(app.to_owned()).or_default();
            *in_app += 1;
            *in_app
        };
        raise(&mut counts.window.peaks, app, now);
        raise(&mut counts.window.busiest, app, at_replica);
        let sent = Instant::now();
        let guard = InFlight { load: Arc::clone(self), app: app.to_owned(), address: address.clone(), sent };
        Some((address, guard))
    }

    /// A replica of `app` started its answer `took` after the request was sent to it.
    fn answered(&self, app: &str, took: Duration) {
        let micros = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
        self.counts().window.answers.entry(app.to_owned()).or_default().record(micros);
    }

    /// The busiest moment of each app over the last ten seconds of reports, what its replicas answered then, what is
    /// in flight now, and the apps it may still send to: `routed` (its table's) and those with requests
    /// matched. Each report starts a new window, from what is in flight.
    pub(crate) fn report(&self, generation: u64, at: u64, routed: BTreeSet<String>) -> RouterLoad {
        let mut counts = self.counts();
        let mut routed = routed;
        routed.extend(counts.matched.keys().cloned());
        let mut fresh = Window::default();
        for (app, n) in counts.by_app.iter().filter(|(_, n)| **n > 0) {
            fresh.peaks.insert(app.clone(), *n);
        }
        for (address, n) in &counts.by_address {
            if let Some(app) = counts.app_at.get(address) {
                raise(&mut fresh.busiest, app, *n);
            }
        }
        let window = std::mem::replace(&mut counts.window, fresh);
        counts.recent.push_back((at, window));
        while let Some((closed, _)) = counts.recent.front() {
            if at.saturating_sub(*closed) < SPAN_MS && counts.recent.len() <= MOST_WINDOWS {
                break;
            }
            counts.recent.pop_front();
        }
        let mut peaks: BTreeMap<String, u32> = BTreeMap::new();
        let mut busiest: BTreeMap<String, u32> = BTreeMap::new();
        let mut timed: BTreeMap<String, Latencies> = BTreeMap::new();
        for (_, window) in &counts.recent {
            for (app, peak) in &window.peaks {
                raise(&mut peaks, app, *peak);
            }
            for (app, most) in &window.busiest {
                raise(&mut busiest, app, *most);
            }
            for (app, latencies) in &window.answers {
                timed.entry(app.clone()).or_default().merge(latencies);
            }
        }
        let answers = timed
            .into_iter()
            .map(|(app, latencies)| {
                let busiest_replica = busiest.get(&app).copied().unwrap_or(0);
                let answers = Answers {
                    answered: latencies.total(),
                    median_us: latencies.quantile(50),
                    busiest_replica,
                };
                (app, answers)
            })
            .collect();
        let in_flight =
            counts.by_address.iter().filter(|(_, n)| **n > 0).map(|(a, n)| (a.clone(), *n)).collect();
        let version = Some(weft_contracts::VERSION.into());
        RouterLoad { generation, at, peaks, in_flight, routed, answers, version, ..RouterLoad::default() }
    }
}

impl InFlight {
    /// The replica's answer has started: it took this long from the request being sent to it.
    pub(crate) fn answered(&self) {
        self.load.answered(&self.app, self.sent.elapsed());
    }
}

/// Raises `app`'s value in `map` to `value`, if it is lower.
fn raise(map: &mut BTreeMap<String, u32>, app: &str, value: u32) {
    let most = map.entry(app.to_owned()).or_default();
    *most = (*most).max(value);
}

/// One fewer of `key` in `map`, which forgets it at none.
fn forget(map: &mut BTreeMap<String, u32>, key: &str) {
    if let Some(n) = map.get_mut(key) {
        *n = n.saturating_sub(1);
        if *n == 0 {
            map.remove(key);
        }
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut guard = self.load.counts();
        // Through a plain reference, so both maps can be borrowed at once.
        let counts = &mut *guard;
        forget(&mut counts.by_address, &self.address);
        if !counts.by_address.contains_key(&self.address) {
            counts.app_at.remove(&self.address);
        }
        forget(&mut counts.by_app, &self.app);
    }
}

impl Matched {
    /// Counts the request as its app's no more: another site answers it (decision 0154), or nobody does.
    pub(crate) fn not_the_apps(&self) {
        let mut counts = self.load.counts();
        if !self.sent.swap(true, Ordering::SeqCst) {
            forget(&mut counts.matched, &self.app);
        }
    }
}

impl Drop for Matched {
    fn drop(&mut self) {
        self.not_the_apps();
    }
}

/// The minutes in the last report written in `data_dir`, by this router or the one before it; none if there is none.
pub(crate) fn last_minutes(data_dir: &Path) -> Vec<weft_contracts::RouterMinute> {
    let report = std::fs::read(data_dir.join("load.json")).ok();
    report
        .and_then(|json| serde_json::from_slice::<RouterLoad>(&json).ok())
        .map(|report| report.minutes)
        .unwrap_or_default()
}

/// Writes a report where the agent reads it, whole or not at all.
pub(crate) fn write(data_dir: &Path, report: &RouterLoad) -> std::io::Result<()> {
    let json = serde_json::to_vec(report).map_err(std::io::Error::other)?;
    crate::whole::write(&data_dir.join("load.json"), &json)
}

#[cfg(test)]
#[path = "load_tests.rs"]
mod tests;
