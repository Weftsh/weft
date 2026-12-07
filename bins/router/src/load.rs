//! Spreading each app's requests over its replicas, and saying how busy they were (decision 0035): every request
//! goes to the replica with the fewest in flight, counted until its answer has been sent, and every second the
//! router writes what it saw for the agent beside it (`<data>/load.json`): each app's busiest moment since the
//! last report, what is in flight at each replica, and the generation of the upstreams it was sending to, so
//! the agent stops a replica only once the router has let go of it (`specs/tla/Replicas.tla`). A request is
//! counted as matched to its app from the moment the router reads its route until it is sent to a replica, so
//! the agent keeps an app published while a request may still go to it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use weft_contracts::RouterLoad;

#[derive(Debug, Default)]
pub(crate) struct Load {
    counts: Mutex<Counts>,
}

#[derive(Debug, Default)]
struct Counts {
    /// Requests in flight, by replica address.
    by_address: BTreeMap<String, u32>,
    /// Requests in flight, by app.
    by_app: BTreeMap<String, u32>,
    /// Each app's busiest moment since the last report.
    peaks: BTreeMap<String, u32>,
    /// The peaks of the reports before, newest last: the agent looks less often than the router reports.
    recent: VecDeque<BTreeMap<String, u32>>,
    /// Requests matched to each app and not yet sent to a replica.
    matched: BTreeMap<String, u32>,
    /// Turns taken, so replicas tied for the fewest in flight take requests in turn.
    turn: usize,
}

/// How many one-second windows a report's peaks reach back over.
const WINDOWS: usize = 10;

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
        *counts.by_address.entry(address.clone()).or_default() += 1;
        let now = {
            let in_app = counts.by_app.entry(app.to_owned()).or_default();
            *in_app += 1;
            *in_app
        };
        let peak = counts.peaks.entry(app.to_owned()).or_default();
        *peak = (*peak).max(now);
        let guard = InFlight { load: Arc::clone(self), app: app.to_owned(), address: address.clone() };
        Some((address, guard))
    }

    /// The busiest moment of each app over the last `WINDOWS` reports, what is in flight now, and the apps it
    /// may still send to: `routed` (its table's) and those with requests matched. Each report starts a new
    /// window, from what is in flight.
    pub(crate) fn report(&self, generation: u64, at: u64, routed: BTreeSet<String>) -> RouterLoad {
        let mut counts = self.counts();
        let mut routed = routed;
        routed.extend(counts.matched.keys().cloned());
        let window = std::mem::take(&mut counts.peaks);
        counts.peaks = counts.by_app.iter().filter(|(_, n)| **n > 0).map(|(k, n)| (k.clone(), *n)).collect();
        counts.recent.push_back(window);
        if counts.recent.len() > WINDOWS {
            counts.recent.pop_front();
        }
        let mut peaks: BTreeMap<String, u32> = BTreeMap::new();
        for (app, peak) in counts.recent.iter().flatten() {
            let most = peaks.entry(app.clone()).or_default();
            *most = (*most).max(*peak);
        }
        let in_flight =
            counts.by_address.iter().filter(|(_, n)| **n > 0).map(|(a, n)| (a.clone(), *n)).collect();
        RouterLoad { generation, at, peaks, in_flight, routed, minutes: Vec::new(), apps: BTreeMap::new() }
    }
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
        forget(&mut counts.by_app, &self.app);
    }
}

impl Drop for Matched {
    fn drop(&mut self) {
        let mut counts = self.load.counts();
        if !self.sent.swap(true, Ordering::SeqCst) {
            forget(&mut counts.matched, &self.app);
        }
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
mod tests {
    use super::*;

    fn addresses() -> Vec<String> {
        vec!["127.0.0.1:3001".to_owned(), "127.0.0.1:3002".to_owned()]
    }

    #[test]
    fn sends_each_request_to_the_replica_with_the_fewest_in_flight() {
        let load = Arc::new(Load::default());
        let send = |addresses: &[String]| load.send(&load.matching("prj/rev"), addresses);
        let (first, a) = send(&addresses()).unwrap();
        let (second, b) = send(&addresses()).unwrap();
        assert_ne!(first, second, "the second request goes to the idle replica");
        drop(a);
        let (third, _c) = send(&addresses()).unwrap();
        assert_eq!(third, first, "the replica whose request finished is the idle one again");
        drop(b);
        assert!(send(&[]).is_none());
    }

    #[test]
    fn takes_turns_between_replicas_with_nothing_in_flight() {
        let load = Arc::new(Load::default());
        let mut sent: Vec<String> = Vec::new();
        for _ in 0..4 {
            let (address, _done) = load.send(&load.matching("prj/rev"), &addresses()).unwrap();
            sent.push(address);
        }
        assert_eq!(sent, [addresses(), addresses()].concat(), "one after the other, not always the first");
    }

    #[test]
    fn reports_an_app_as_routed_while_a_request_matched_to_it_is_not_yet_sent() {
        let load = Arc::new(Load::default());
        let table = BTreeSet::from(["prj/new".to_owned()]);
        let matched = load.matching("prj/old");
        assert!(load.report(1, 1_000, table.clone()).routed.contains("prj/old"), "it may still go there");
        let (_, at_replica) = load.send(&matched, &addresses()).unwrap();
        let report = load.report(2, 2_000, table.clone());
        assert!(!report.routed.contains("prj/old"), "sent: now it is counted in flight instead");
        assert_eq!(report.in_flight.values().sum::<u32>(), 1);
        drop((matched, at_replica));
        let unsent = load.matching("prj/old");
        drop(unsent);
        assert_eq!(load.report(3, 3_000, table).routed, BTreeSet::from(["prj/new".to_owned()]));
    }

    #[test]
    fn reports_each_apps_busiest_moment_and_what_is_still_in_flight() {
        let load = Arc::new(Load::default());
        let send = || load.send(&load.matching("prj/rev"), &addresses());
        let held: Vec<_> = (0..3).filter_map(|_| send()).collect();
        let (_, last) = send().unwrap();
        drop(last);
        let report = load.report(7, 1_000, BTreeSet::new());
        assert_eq!((report.generation, report.peaks["prj/rev"]), (7, 4));
        assert_eq!(report.in_flight.values().sum::<u32>(), 3);
        drop(held);
        let next = load.report(8, 2_000, BTreeSet::new());
        assert_eq!(next.peaks.get("prj/rev"), Some(&4), "a spike is reported for ten seconds");
        assert!(next.in_flight.is_empty());
        for second in 0..9 {
            load.report(9 + second, 3_000, BTreeSet::new());
        }
        assert!(
            load.report(20, 13_000, BTreeSet::new()).peaks.is_empty(),
            "then a quiet app reports nothing"
        );
    }

    /// The router writes its report every second, and a test or a second router task may write it at the same
    /// moment: no write may find its own file taken from under it.
    #[test]
    fn writes_the_report_from_several_threads_at_once() {
        let dir = weft_testkit::TempDir::new("load-write");
        let report = Load::default().report(1, 1_000, BTreeSet::new());
        std::thread::scope(|scope| {
            let writers: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| (0..200).map(|_| write(dir.path(), &report)).collect::<Vec<_>>()))
                .collect();
            for writer in writers {
                for written in writer.join().unwrap() {
                    written.unwrap();
                }
            }
        });
        assert!(dir.path().join("load.json").exists());
    }
}
