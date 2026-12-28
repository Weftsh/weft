//! What this server has of each app a move asks about (`moves::Here`), and the apps a move keeps from running here,
//! which the reconcile loop leaves stopped and a wake leaves frozen (decision 0071).

use std::collections::BTreeSet;
use std::sync::PoisonError;

use weft_application::wanted_processes;
use weft_ports::ProcessStatus;

use super::Apps;
use crate::moves::Here;

impl Apps {
    /// Keeps the apps a move keeps from running here, as the latest routing table says.
    pub(crate) fn hold_back(&self, keys: BTreeSet<String>) {
        *self.held_back.lock().unwrap_or_else(PoisonError::into_inner) = keys;
    }

    /// Whether a move keeps `key` from running here.
    pub(crate) fn held_back(&self, key: &str) -> bool {
        self.held_back.lock().unwrap_or_else(PoisonError::into_inner).contains(key)
    }

    /// The process ids of `key`'s processes that run. `None` when the runtime cannot tell, which is said of a move as
    /// neither running nor stopped: it waits for one or the other.
    fn running_of(&self, key: &str) -> Option<BTreeSet<String>> {
        let Some((project, revision)) = key.split_once('/') else { return Some(BTreeSet::new()) };
        let prefix = format!("{project}.{revision}.");
        let runs = |(id, status): (String, ProcessStatus)| {
            (id.starts_with(&prefix) && status == ProcessStatus::Running).then_some(id)
        };
        Some(self.listed()?.into_iter().filter_map(runs).collect())
    }
}

impl Here for Apps {
    fn built(&self, key: &str) -> bool {
        // While its job runs, what goes with its build is still being kept.
        !self.builds(key)
            && key.split_once('/').is_some_and(|(project, revision)| self.spec(project, revision).is_some())
    }

    fn stopped(&self, key: &str) -> bool {
        // Whoever has its turn may be about to start it: a wake that began before the move kept it from waking here.
        let Some(_turn) = self.turns.of_if_free(key) else { return false };
        // The router beside it has let go of it: it holds what comes for the app, and sends it nothing.
        let let_go = self.read_load().is_some_and(|load| !load.routed.contains(key));
        let_go
            && !self.listening().values().any(|(listening, _)| listening == key)
            && self.running_of(key).is_some_and(|running| running.is_empty())
    }

    fn holding(&self, id: &str) -> bool {
        self.read_load().is_some_and(|load| load.holding.contains(id))
    }

    fn running(&self, key: &str) -> bool {
        let Some((project, revision)) = key.split_once('/') else { return false };
        if self.is_frozen(project, revision) {
            return true;
        }
        let Some(spec) = self.spec(project, revision) else { return false };
        if spec.web().is_some() {
            return self.listening().values().any(|(listening, _)| listening == key);
        }
        let Some(running) = self.running_of(key) else { return false };
        let wanted = wanted_processes([(project, revision, &spec)], |_, _| 1);
        // A static site has no process: it runs wherever its files are, which the router serves.
        wanted.iter().all(|process| running.contains(&process.id))
    }
}
