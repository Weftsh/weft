//! A project its team stopped, on this server (decision 1829; `specs/tla/ProjectStop.tla`). The pass over the apps ends
//! what no table routes (`reconciling`). Here is the rest: nothing of the project starts any more, and once nothing of it
//! is left the control plane is told, with the number the table gave the stop.
//!
//! Four things start something of an app: a pass over the apps, a visitor's wake, a build and a command cron. The answer
//! goes by the stops that the last pass took over with its table (`Apps::follow_stops`). A pass begins once the one before
//! has ended, so none is left that could start what an older table routed. Each of the others says first that it is under
//! way (an app's turn, `Apps::building`, a place in `cron_commands::Running`), and only then looks whether the project is
//! stopped. The answer goes the other way round: it reads the stops, and then who is under way. So whoever it does not find
//! looks at a table no older than the one it answers by, and starts nothing.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use weft_contracts::{EndedProject, RoutingTable};

use crate::Agent;
use crate::claimed::FOLLOWED_EVERY;
use crate::sending::Report;

/// How long a build that its last table bars goes on asking for a newer one while none can be read.
const ASKS_FOR: Duration = Duration::from_secs(60);
/// The least time between two of those.
const ASKS_AT_MOST_EVERY: Duration = Duration::from_millis(100);

/// Why such a build ended, on its deployment.
const REFUSED: &str =
    "the app was stopped, so this deployment does not start: deploy again once the app is started";

/// One stop of a project, as a routing table names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Stop {
    pub(crate) project: String,
    pub(crate) number: u64,
    /// The revision that is to start the project, which may run meanwhile.
    pub(crate) starts_with: Option<String>,
}

impl Stop {
    pub(crate) fn all_of(table: &RoutingTable) -> BTreeSet<Self> {
        let stop = |named: &weft_contracts::StoppedProject| Self {
            project: named.project.clone(),
            number: named.number,
            starts_with: named.starts_with.clone(),
        };
        table.stopped.iter().map(stop).collect()
    }

    /// Whether it keeps the app `key` (`<project>/<revision>`) from running.
    pub(crate) fn bars(&self, key: &str) -> bool {
        key.split_once('/').is_some_and(|(project, revision)| {
            project == self.project && self.starts_with.as_deref() != Some(revision)
        })
    }
}

/// The stops of which nothing was left here when this server looked. Nothing starts after that, so each is said with
/// every word from then on, for as long as the table names it.
#[derive(Debug, Default)]
pub(crate) struct Ended(Mutex<BTreeSet<Stop>>);

impl Agent {
    /// The stopped projects of which nothing is left here.
    pub(crate) fn ended(&self) -> Vec<EndedProject> {
        let stops = self.apps.stops();
        let mut ended = self.ended.0.lock().unwrap_or_else(PoisonError::into_inner);
        ended.retain(|stop| stops.contains(stop));
        if ended.len() < stops.len() {
            ended.extend(self.apps.nothing_left(|project| self.crons.running.any_of(project)));
        }
        ended
            .iter()
            .map(|stop| EndedProject { project: stop.project.as_str().into(), number: stop.number })
            .collect()
    }

    /// Has the control plane told once nothing is left of a stopped project, whatever the claim loop waits for. Not by an
    /// agent that cannot read its table, whose server is to read offline (decision 1416).
    pub(crate) fn say_what_ended(&self) {
        if self.table.is_read() && self.states.lacks(&self.ended()) {
            self.sending.ask(Report::States);
        }
    }

    /// Refuses the build of `revision` where its project is stopped, unless it is the one that is to start it. A build
    /// asks as it begins, before its result starts, and once that has stood its check.
    pub(crate) fn refuse_if_stopped(&self, project: &str, revision: &str) -> Result<(), String> {
        if self.is_barred(project, revision, ASKS_FOR) {
            return Err(REFUSED.to_owned());
        }
        Ok(())
    }

    /// Whether no command cron of `project` may start here now.
    pub(crate) fn stops_crons_of(&self, project: &str) -> bool {
        // No revision has this name: a cron is of what production ran, never of what is to start the app.
        self.is_barred(project, "", Duration::ZERO)
    }

    /// Whether `project` is stopped, for `revision`. Only a table read since this was asked says that it is: the last one
    /// may be from before the app was started again, or before this revision was noted as the one to start it. With none
    /// to be read for `patience`, the last one is believed.
    fn is_barred(&self, project: &str, revision: &str, patience: Duration) -> bool {
        let key = weft_contracts::Upstreams::key(project, revision);
        let bars = || {
            let table = self.asked_routes().unwrap_or_default();
            Stop::all_of(&table).iter().any(|stop| stop.bars(&key))
        };
        let asked = Instant::now();
        while bars() {
            if self.read_again().is_ok() {
                return bars();
            }
            if asked.elapsed() >= patience {
                return true;
            }
            std::thread::sleep(self.config.poll.clamp(ASKS_AT_MOST_EVERY, FOLLOWED_EVERY));
        }
        false
    }
}

#[cfg(test)]
#[path = "stopped_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "stopped_ending_tests.rs"]
mod ending_tests;

#[cfg(test)]
#[path = "stopped_crons_tests.rs"]
mod crons_tests;
