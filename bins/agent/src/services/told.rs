//! What the control plane last said this server is to run. It holds passwords, so it is kept in memory alone: never in a
//! file or a log line. An agent that starts was told nothing yet, and what was told stays until an answer was read.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use weft_contracts::AgentServices;

use super::Again;

#[derive(Debug, Default)]
pub(crate) struct Told(Mutex<Last>);

#[derive(Debug, Default)]
struct Last {
    /// None until the first answer: told nothing, a server changes nothing.
    services: Option<Arc<AgentServices>>,
    /// What the routing table said (`RoutedServices::to_run`) as `services` was asked for.
    by: Option<String>,
    /// What it said at the last question, answered or not, and when that goes again.
    asked: Option<String>,
    again: Again,
}

impl Told {
    fn held(&self) -> MutexGuard<'_, Last> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What this server is to run, as far as it was told.
    pub(crate) fn last(&self) -> Option<Arc<AgentServices>> {
        self.held().services.clone()
    }

    /// Whether to ask now that the routing table says `to_run`: a text not asked about yet at once, whatever failed before.
    pub(super) fn is_due(&self, to_run: &str, now: Instant) -> bool {
        let mut last = self.held();
        if last.by.as_deref() == Some(to_run) {
            return false;
        }
        if last.asked.as_deref() != Some(to_run) {
            last.asked = Some(to_run.to_owned());
            last.again = Again::default();
        }
        last.again.is_due(now)
    }

    /// `services` answered the question the table's `to_run` led to.
    pub(super) fn heard(&self, to_run: String, services: AgentServices) {
        let mut last = self.held();
        last.services = Some(Arc::new(services));
        last.by = Some(to_run);
        last.asked = None;
    }

    pub(super) fn failed(&self, now: Instant) {
        self.held().again.failed(now);
    }
}

#[cfg(test)]
#[path = "told_tests.rs"]
pub(crate) mod tests;
