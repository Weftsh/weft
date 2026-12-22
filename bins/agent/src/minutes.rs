//! What each app did by the minute, for the control plane (decision 0054): the router's counts from its load
//! report, with what the app's processes used, read from the runtime on each turn: the CPU time they used
//! since the last turn, and the most memory they held when read. A minute is sent each time it changes, and
//! forgotten once the router has.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use weft_contracts::{AgentMinute, RouterLoad, Upstreams};
use weft_domain::MinuteTotals;
use weft_ports::ProcessStatus;

use super::Apps;

const MINUTE_MS: u64 = 60_000;
/// Minutes kept: the one in progress and the four before it, as the router reports them.
const KEPT_MINUTES: u64 = 5;

/// One app (`<project>/<revision>`) in one minute (its start, in milliseconds since the epoch).
type Key = (u64, String);

#[derive(Debug, Default)]
pub(crate) struct Ledger {
    /// Each running process's CPU time when last read, in milliseconds.
    cpu: BTreeMap<String, u64>,
    /// What each app used in each minute: CPU time, and the most memory held when read.
    used: BTreeMap<Key, (u64, u64)>,
    /// What was last sent of each app's minute.
    sent: BTreeMap<Key, MinuteTotals>,
}

/// `<project>/<revision>` of a process `<project>.<revision>.<service>[.<replica>]`.
fn app_of(id: &str) -> Option<String> {
    let mut parts = id.split('.');
    let (project, revision) = (parts.next()?, parts.next()?);
    parts.next().map(|_| Upstreams::key(project, revision))
}

impl Apps {
    /// The minutes to send now: each one the router counted, or an app ran in, that changed since it was last
    /// sent, the minute in progress included. Nothing without the router's report (`load`).
    pub(crate) fn minutes_to_send(&self, load: Option<&RouterLoad>) -> Vec<AgentMinute> {
        let now = self.now().as_millis();
        let current = now - now % MINUTE_MS;
        let mut ledger = self.minutes.lock().unwrap_or_else(PoisonError::into_inner);
        self.read_usage(&mut ledger, current);
        // Without a fresh report from the router, a minute's requests are not known: what the apps used is kept
        // for when they are.
        let Some(load) = load else { return Vec::new() };
        let mut minutes: BTreeMap<Key, MinuteTotals> = BTreeMap::new();
        for counted in &load.minutes {
            minutes.insert((counted.minute, counted.app.clone()), counted.totals);
        }
        for (key, (cpu_ms, memory_mb)) in &ledger.used {
            let totals = minutes.entry(key.clone()).or_default();
            totals.cpu_ms = Some(*cpu_ms);
            totals.memory_mb = Some(*memory_mb);
        }
        let oldest = current.saturating_sub((KEPT_MINUTES - 1) * MINUTE_MS);
        ledger.used.retain(|(minute, _), _| *minute >= oldest);
        ledger.sent.retain(|(minute, _), _| *minute >= oldest);
        let changed = minutes
            .into_iter()
            .filter(|(key, totals)| key.0 >= oldest && ledger.sent.get(key) != Some(totals));
        changed
            .filter_map(|((minute, app), totals)| {
                let (project, revision) = app.split_once('/')?;
                Some(AgentMinute {
                    project: project.to_owned(),
                    revision: revision.to_owned(),
                    minute,
                    totals,
                })
            })
            .collect()
    }

    /// Remembers what the control plane took, so it is not sent again unless it changes.
    pub(crate) fn minutes_sent(&self, minutes: &[AgentMinute]) {
        let mut ledger = self.minutes.lock().unwrap_or_else(PoisonError::into_inner);
        for sent in minutes {
            ledger.sent.insert((sent.minute, Upstreams::key(&sent.project, &sent.revision)), sent.totals);
        }
    }

    /// Adds what each running process used since it was last read to its app's minute `current`.
    fn read_usage(&self, ledger: &mut Ledger, current: u64) {
        // Not told what runs, it counts nothing now: what was used meanwhile is counted once it is.
        let Some(listed) = self.listed() else { return };
        let mut cpu = BTreeMap::new();
        let mut used: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for (id, status) in listed {
            let (ProcessStatus::Running, Some(app)) = (status, app_of(&id)) else { continue };
            let Some(usage) = self.runtime.usage(&id) else { continue };
            // A process seen for the first time is counted from now on; one whose time went back was started
            // again, and all of its time is new.
            let before = ledger.cpu.get(&id).copied();
            let spent = match before {
                Some(before) if usage.cpu_ms >= before => usage.cpu_ms - before,
                Some(_) => usage.cpu_ms,
                None => 0,
            };
            cpu.insert(id, usage.cpu_ms);
            let app = used.entry(app).or_default();
            app.0 = app.0.saturating_add(spent);
            app.1 = app.1.saturating_add(usage.memory_mb);
        }
        ledger.cpu = cpu;
        for (app, (spent, memory_mb)) in used {
            let minute = ledger.used.entry((current, app)).or_default();
            minute.0 = minute.0.saturating_add(spent);
            minute.1 = minute.1.max(memory_mb);
        }
    }
}

#[cfg(test)]
#[path = "minutes_tests.rs"]
mod tests;
