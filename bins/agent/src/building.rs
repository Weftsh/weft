//! The revision a job builds here (`specs/tla/AppsWhileBuilding.tla`): its processes start before any routing table
//! names them, while the loop that keeps house goes on, starting what crashed and stopping what no table routes. That
//! loop leaves this revision as it is, until a table read after the job's report says whether it is routed.

use std::sync::{MutexGuard, PoisonError};

use weft_contracts::Upstreams;
use weft_ports::ProcessStatus;

use super::turns::Look;
use super::{Apps, split_id};

impl Apps {
    /// A job starts building `key` (`<project>/<revision>`): said before anything of it runs.
    pub(crate) fn building(&self, key: String) {
        *self.building.lock().unwrap_or_else(PoisonError::into_inner) = Some(key);
    }

    pub(crate) fn being_built(&self) -> Option<String> {
        self.building.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn builds(&self, key: &str) -> bool {
        self.being_built().is_some_and(|building| building == key)
    }

    /// Held while no pass over the apps is under way: the next begins once it is let go of, and reads the table then.
    pub(crate) fn between_passes(&self) -> MutexGuard<'_, ()> {
        self.keeping.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The same, if none is under way now.
    pub(crate) fn between_passes_if_free(&self) -> Option<MutexGuard<'_, ()>> {
        crate::builds_here::if_free(&self.keeping)
    }

    /// Runs what the last routing table points at and nothing else, beside the revision being built. `settled` says
    /// that no job runs and the table was read since the last one, so nothing is being built any more. Both are said
    /// and read while nobody else keeps house, the table after what is being built: read before it, a table from before the job's
    /// report could be met with nothing to spare, and stop the revision visitors are about to be sent to.
    pub(crate) fn keep_routed(&self, settled: bool) -> Vec<String> {
        let _keeping = self.between_passes();
        if settled {
            *self.building.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        self.run_the_routed()
    }

    /// The same while a job may run, for the loop that sends what every app here prints: it waits for nobody else who
    /// keeps house, which takes as long as a crashed app takes to listen again. The apps are looked at again a second
    /// later.
    pub(crate) fn keep_routed_unless_busy(&self) -> Vec<String> {
        let Some(_keeping) = self.between_passes_if_free() else { return Vec::new() };
        self.run_the_routed()
    }

    /// Every app's turn, if nobody has one now and nobody keeps house: held, no process is started or stopped.
    pub(crate) fn turn_if_free(&self) -> Option<(MutexGuard<'_, ()>, Look<'_>)> {
        let keeping = self.between_passes_if_free()?;
        Some((keeping, self.turns.look_alone()?))
    }

    /// Its caller holds `keeping`.
    fn run_the_routed(&self) -> Vec<String> {
        crate::last_routes(&self.data_dir).map(|table| self.reconcile(&table)).unwrap_or_default()
    }

    /// `actual` without the processes of the revision being built, which are neither started nor stopped for a table
    /// that does not name them yet.
    pub(super) fn beside_the_build(
        &self,
        actual: &[(String, ProcessStatus)],
    ) -> Vec<(String, ProcessStatus)> {
        let of_the_build = |id: &str| {
            split_id(id).is_some_and(|(project, revision, _)| self.builds(&Upstreams::key(project, revision)))
        };
        actual.iter().filter(|(id, _)| !of_the_build(id)).cloned().collect()
    }
}

#[cfg(test)]
#[path = "building_tests.rs"]
mod tests;
