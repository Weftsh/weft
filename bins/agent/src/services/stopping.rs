//! What becomes of a service that is here and that this server is not told to run (decision 2051): the agent's last steps
//! in `specs/tla/ServiceRuns.tla`. One the control plane names as deleted goes with its data, and nothing else leads to
//! a service's data. One that is only not named is stopped, keeps all it has, and runs again once it is named.
//!
//! The runtime takes one call at a time for each service. So a stop waits for a start under way, also one that an earlier
//! agent asked for, which a look at what runs would not see. After the folder is gone it is stopped once more: with no
//! folder no start can come any more, and only then is it said to be gone.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use weft_contracts::AgentServices;

use super::Again;
use super::folders::ServiceFolder;
use super::running::Running;
use crate::Agent;

/// The services not to run that were dealt with since this server was told last, by id, and whether each was removed. One
/// that was only stopped, by what was told before, does not hide that it is named as deleted since.
#[derive(Debug, Default)]
pub(super) struct PutAway(Mutex<BTreeMap<String, bool>>);

impl PutAway {
    fn held(&self) -> MutexGuard<'_, BTreeMap<String, bool>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Another answer was heard: what it names as deleted is said to be gone once more, also where nothing of it is
    /// here, or the control plane would never forget it.
    pub(super) fn told_again(&self) {
        self.held().clear();
    }
}

/// How far a service is with that, as its thread knows it.
#[derive(Debug, Default)]
pub(super) struct Going {
    again: Again,
    /// Why it could not be done yet, which the log has once.
    stuck: Option<String>,
}

/// Says of each service that `told` names both as one to run and as deleted that it runs on.
pub(super) fn say_named_as_both(told: &AgentServices) {
    for id in told.deleted.iter().filter(|id| is_to_run(told, id)) {
        tracing::error!(service = id, "a service is named both as one to run and as deleted: it runs on");
    }
}

fn is_to_run(told: &AgentServices, id: &str) -> bool {
    told.services.iter().any(|service| service.id == id)
}

impl Agent {
    /// The services not to run, by what this server was `told`, that something is still to be done about: the deleted
    /// ones, and those that have a folder here.
    pub(super) fn to_put_away(&self, told: &AgentServices) -> Vec<String> {
        let mut unnamed = ServiceFolder::all(&self.config.data_dir);
        unnamed.retain(|id| !is_to_run(told, id) && !told.deleted.contains(id));
        // One whose container came late, from a start an earlier agent asked for, is stopped then. Where the runtime
        // cannot say what runs, it is asked again in a second.
        let listed = if unnamed.is_empty() { None } else { self.apps.runtime().processes().ok() };
        let has_come = |id: &String| listed.iter().flatten().any(|(of, _)| of == id);
        let done = self.services.put_away.held();
        unnamed.retain(|id| !done.contains_key(id) || has_come(id));
        let deleted = told.deleted.iter().filter(|id| !is_to_run(told, id) && done.get(*id) != Some(&true));
        deleted.cloned().chain(unnamed).collect()
    }
}

impl Running {
    /// Stops the service, which is not to run, and removes it where it `is_deleted`. False once that is done and said.
    pub(super) fn put_away(&mut self, is_deleted: bool, clock: impl Fn() -> Instant) -> bool {
        if !self.going.again.is_due(clock()) {
            return true;
        }
        let was_here = self.folder.path().exists();
        let is_over = match self.stopped() {
            // Its command would run in the container of the next start, or write in the folder as it goes.
            Ok(()) if !self.works.let_go() => return true,
            Ok(()) if is_deleted => self.removed(),
            stopped => stopped,
        };
        match is_over {
            Ok(()) => self.is_away(is_deleted, was_here),
            Err(reason) => self.is_stuck(reason, clock()),
        }
    }

    fn is_stuck(&mut self, reason: String, now: Instant) -> bool {
        self.going.again.failed(now);
        if self.going.stuck.as_ref() != Some(&reason) {
            tracing::warn!(service = self.id, %reason, "a service that is not to run is still here, trying again within a minute");
            self.going.stuck = Some(reason);
        }
        true
    }

    fn is_away(&mut self, is_deleted: bool, was_here: bool) -> bool {
        self.going = Going::default();
        // Noted before it is said: an answer that comes in between has it done once more, and never left out.
        self.services.put_away.held().insert(self.id.clone(), is_deleted);
        if !is_deleted {
            self.services.saying.forget(&self.id);
            tracing::warn!(
                service = self.id,
                "a service this server is not told to run is stopped, and keeps its data"
            );
            return false;
        }
        self.services.saying.removed(&self.id);
        if was_here {
            tracing::info!(service = self.id, "a deleted service is gone from this server, with its data");
        }
        false
    }

    /// Has no container of it left, and the router send nobody there. A backup or a restore under way is let go of
    /// first; the runtime stops its command before the service.
    fn stopped(&self) -> Result<(), String> {
        self.works.let_go();
        self.apps.runtime().stop(&self.id).map_err(|e| e.to_string())?;
        self.apps.service_ports().ended(&self.id)
    }

    /// Removes all that is here of it, its data too: only for one that is named as deleted, and is `stopped`.
    fn removed(&self) -> Result<(), String> {
        self.folder.remove()?;
        self.apps.runtime().stop(&self.id).map_err(|e| e.to_string())?;
        self.apps.service_ports().removed(&self.id)
    }
}

#[cfg(test)]
#[path = "stopping_tests.rs"]
mod tests;
