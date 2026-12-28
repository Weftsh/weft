//! What the agent says of its apps beside its claims (decision 0043): their minutes, what they wrote to disk and what
//! they are doing. Whoever has something new of them asks for it to be sent and goes on, waiting for no answer. Each kind
//! has one thread that sends it, so a call that is slow or never answered holds back neither a claim nor the other two,
//! and no older word comes after a newer one of its kind. Asked for while a call is under way, it goes once more after it,
//! with what there is to say then (`specs/tla/AgentReports.tla`).
//!
//! Nothing here goes by a clock: an agent that cannot take its routing table asks for none of the three, so that its
//! server reads offline (decision 1416).

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use crate::Agent;

/// What is sent, each with a line of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Report {
    /// What each app did by the minute (decision 0054).
    Minutes,
    /// What each app wrote to disk (decision 0082).
    Disk,
    /// What each app is doing (decision 0097).
    States,
}

impl Report {
    pub(crate) const ALL: [Self; 3] = [Self::Minutes, Self::Disk, Self::States];
}

/// The reports asked for and not begun, by kind.
#[derive(Debug, Default)]
pub(crate) struct Sending {
    minutes: Line,
    disk: Line,
    states: Line,
}

#[derive(Debug, Default)]
struct Line {
    asked: Mutex<Asked>,
    told: Condvar,
    /// Held while one is sent, so there is one at a time whoever sends it.
    under_way: Mutex<()>,
}

#[derive(Debug, Default)]
struct Asked {
    /// Asked for since the last one began.
    again: bool,
    /// How many loops may still ask.
    askers: usize,
}

impl Line {
    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until one is asked for, and takes that mark away: what is read after it is what there was to say then, or
    /// newer. False once nobody is left to ask.
    fn next(&self) -> bool {
        let waits = |asked: &mut Asked| !asked.again && asked.askers > 0;
        let mut asked = self.told.wait_while(self.asked(), waits).unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked.again)
    }
}

impl Sending {
    fn line(&self, report: Report) -> &Line {
        match report {
            Report::Minutes => &self.minutes,
            Report::Disk => &self.disk,
            Report::States => &self.states,
        }
    }

    /// Has `report` sent, after the one under way if there is one. Waits for neither.
    pub(crate) fn ask(&self, report: Report) {
        let line = self.line(report);
        line.asked().again = true;
        line.told.notify_all();
    }

    /// Keeps the senders there until it is dropped, and what was asked for by then is sent.
    pub(crate) fn asker(&self) -> Asker<'_> {
        for report in Report::ALL {
            self.line(report).asked().askers += 1;
        }
        Asker(self)
    }
}

/// A loop that may ask for a report.
#[derive(Debug)]
pub(crate) struct Asker<'a>(&'a Sending);

impl Drop for Asker<'_> {
    fn drop(&mut self) {
        for report in Report::ALL {
            let line = self.0.line(report);
            line.asked().askers -= 1;
            line.told.notify_all();
        }
    }
}

impl Agent {
    /// Sends `report` each time it is asked for, until nobody is left to ask. A call that failed is said, and what it held
    /// goes with the next one asked for.
    pub(crate) fn send_as_asked(&self, report: Report) {
        let line = self.sending.line(report);
        while line.next() {
            let _alone = line.under_way.lock().unwrap_or_else(PoisonError::into_inner);
            match report {
                Report::Minutes => self.ship_metrics(),
                Report::Disk => self.ship_disk(),
                Report::States => self.ship_states(),
            }
        }
    }

    /// Does `turn` with the senders beside it, and returns once what it asked for was sent.
    pub(crate) fn with_senders<T>(&self, turn: impl FnOnce() -> T) -> T {
        let asker = self.sending.asker();
        std::thread::scope(|scope| {
            for report in Report::ALL {
                scope.spawn(move || self.send_as_asked(report));
            }
            let _asks = asker;
            turn()
        })
    }

    /// Sends each app's minutes that changed since they were last taken (decision 0054). What the control plane does not
    /// take is sent again when next asked for, while the router still reports it.
    fn ship_metrics(&self) {
        let minutes = self.apps.minutes_to_send(self.apps.read_load().as_ref());
        if minutes.is_empty() {
            return;
        }
        match self.client.metrics(&minutes) {
            Ok(()) => self.apps.minutes_sent(&minutes),
            Err(error) => {
                tracing::warn!(error = %error.message, "metrics not sent, trying again next turn");
            }
        }
    }
}

#[cfg(test)]
#[path = "sending_tests.rs"]
mod tests;
