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

    /// The process ids of `key`'s processes the runtime has, and whether each runs.
    fn processes_of(&self, key: &str) -> Vec<(String, bool)> {
        let Some((project, revision)) = key.split_once('/') else { return Vec::new() };
        let prefix = format!("{project}.{revision}.");
        let processes = self.runtime.processes().into_iter().filter(|(id, _)| id.starts_with(&prefix));
        processes.map(|(id, status)| (id, status == ProcessStatus::Running)).collect()
    }
}

impl Here for Apps {
    fn built(&self, key: &str) -> bool {
        key.split_once('/').is_some_and(|(project, revision)| self.spec(project, revision).is_some())
    }

    fn stopped(&self, key: &str) -> bool {
        // The router beside it has let go of it: it holds what comes for the app, and sends it nothing.
        let let_go = self.read_load().is_some_and(|load| !load.routed.contains(key));
        let_go
            && !self.listening().values().any(|(listening, _)| listening == key)
            && self.processes_of(key).iter().all(|(_, running)| !running)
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
        let running: BTreeSet<String> =
            self.processes_of(key).into_iter().filter(|(_, running)| *running).map(|(id, _)| id).collect();
        let wanted = wanted_processes([(project, revision, &spec)], |_, _| 1);
        // A static site has no process: it runs wherever its files are, which the router serves.
        wanted.iter().all(|process| running.contains(&process.id))
    }
}
