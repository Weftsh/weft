//! A team's marketplace services on this server (decisions 0214 and 2051). One thread asks what is to run here when
//! the routing table says that it changed (`told`), and says how each service stands until that is heard (`saying`).
//! Whoever runs a service (`running`, a thread for each) waits for neither call, and starts it again as one rule says
//! (`restarting`). Beside that it backs the service up, or restores it, when it is asked to (`work`), by
//! starting it anew where it reads a backup only then (`starting_anew`). Once it is not to run any more it stops it, and
//! removes a deleted one (`stopping`). One that fills the disk is stopped too (`filling`).

mod backing_up;
mod doing;
mod filling;
mod folders;
#[cfg(test)]
mod gates;
mod health;
mod image;
pub(crate) mod ports;
mod restarting;
mod restoring;
mod running;
pub(crate) mod saying;
mod starting_anew;
mod stopping;
pub(crate) mod told;
mod work;

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use weft_ports::Runtime;

use crate::Agent;

/// The longest wait before a call that failed goes again.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(crate) struct Services {
    pub(crate) told: told::Told,
    pub(crate) saying: saying::Saying,
    threads: running::Threads,
    put_away: stopping::PutAway,
    /// Each service's turn, which a start takes and what the disk floor does to it.
    turns: crate::apps::Turns,
}

/// Whether this server can run services, asked of its runtime each time: an update of the runtime service changes it.
pub(crate) struct CanRun {
    /// Not kept by this: what runs plain processes ends them as the agent lets go of it, and a client outlives that.
    runtime: Weak<dyn Runtime + Send + Sync>,
    /// What the runtime answered last.
    answered: Mutex<Result<(), String>>,
}

impl CanRun {
    pub(crate) fn new(runtime: &Arc<dyn Runtime + Send + Sync>) -> Self {
        Self { runtime: Arc::downgrade(runtime), answered: Mutex::new(Ok(())) }
    }

    /// Why it cannot is said in the agent's log at the first call, and each other answer once.
    pub(crate) fn now(&self) -> bool {
        let Some(runtime) = self.runtime.upgrade() else { return false };
        let answer = runtime.runs_services();
        let can = answer.is_ok();
        let mut answered = self.answered.lock().unwrap_or_else(PoisonError::into_inner);
        if *answered != answer {
            match &answer {
                Ok(()) => tracing::info!("this server can run services now"),
                Err(reason) => tracing::info!(%reason, "this server runs no services"),
            }
            *answered = answer;
        }
        can
    }
}

/// When a call that failed goes again: after 1, 2, 4 seconds and so on.
#[derive(Debug, Default)]
struct Again {
    failed: u32,
    /// At once when none.
    at: Option<Instant>,
}

impl Again {
    fn is_due(&self, now: Instant) -> bool {
        self.at.is_none_or(|at| now >= at)
    }

    fn failed(&mut self, now: Instant) {
        let wait = Duration::from_secs(1).saturating_mul(2_u32.saturating_pow(self.failed));
        self.failed = self.failed.saturating_add(1);
        self.at = Some(now + wait.min(LONGEST_WAIT));
    }
}

impl Agent {
    /// One look, as the agent takes every second on a thread of its own: makes each of the two calls that is due. It reads
    /// `clock` again after a call, which may take long: a wait begins once the call is over.
    pub(crate) fn tend_services(&self, clock: impl Fn() -> Instant) {
        let Services { told, saying, put_away, .. } = &*self.services;
        let to_run = self.asked_routes().and_then(|table| table.services?.to_run);
        if let Some(to_run) = to_run.filter(|to_run| told.is_due(to_run, clock())) {
            match self.client.services() {
                Ok(services) => {
                    stopping::say_named_as_both(&services);
                    told.heard(to_run, services);
                    put_away.told_again();
                }
                Err(error) => {
                    told.failed(clock());
                    tracing::warn!(error = %error.message, "which services to run was not answered, asking again within a minute");
                }
            }
        }
        let (words, all) = saying.due(told.last().as_deref(), clock());
        if words.is_empty() {
            return;
        }
        match self.client.say_services(words.clone()) {
            Ok(()) => saying.heard(&words, all, clock()),
            Err(error) => {
                saying.failed(clock());
                tracing::warn!(error = %error.message, "how the services stand was not sent, trying again within a minute");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_that_failed_goes_again_after_twice_as_long_each_time_and_a_minute_at_most() {
        let (mut again, mut now) = (Again::default(), Instant::now());
        assert!(again.is_due(now), "the first goes at once");
        for wait in [1, 2, 4, 8, 16, 32, 60, 60] {
            again.failed(now);
            let due = now + Duration::from_secs(wait);
            assert!(!again.is_due(due - Duration::from_millis(1)), "sooner than {wait} s");
            assert!(again.is_due(due), "later than {wait} s");
            now = due;
        }
        again.failed = u32::MAX;
        again.failed(now);
        assert!(again.is_due(now + LONGEST_WAIT));
    }
}
