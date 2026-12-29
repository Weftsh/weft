//! The revision a job builds here (`specs/tla/AppsWhileBuilding.tla`): its processes start before any routing table
//! names them, while the loop that keeps house goes on, starting what crashed and stopping what no table routes. That
//! loop leaves this revision as it is, until a table read after the job's report says whether it is routed.

use std::collections::BTreeSet;
use std::sync::{MutexGuard, PoisonError};

use weft_contracts::{RoutingTable, Upstreams};
use weft_ports::ProcessStatus;

use super::turns::Look;
use super::{Apps, split_id};
use crate::stopped::Stop;

impl Apps {
    /// A job starts building `key` (`<project>/<revision>`): said before anything of it runs.
    pub(crate) fn building(&self, key: String) {
        *self.building.lock().unwrap_or_else(PoisonError::into_inner) = Some(key);
    }

    /// Whether the build of `key` is production's: said before its processes start, which no table names yet.
    pub(crate) fn built_as(&self, key: String, production: bool) {
        *self.built_as.lock().unwrap_or_else(PoisonError::into_inner) = Some((key, production));
    }

    /// Whether the last build here was `key`'s, as production's or as a preview's.
    pub(super) fn builds_as_production(&self, key: &str) -> Option<bool> {
        let built = self.built_as.lock().unwrap_or_else(PoisonError::into_inner);
        built.as_ref().filter(|(built, _)| built == key).map(|(_, production)| *production)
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

    /// Keeps which projects are stopped, as `table` says, for the wakes and the word that nothing of one is left.
    pub(super) fn follow_stops(&self, table: &RoutingTable) {
        *self.stops.lock().unwrap_or_else(PoisonError::into_inner) = Stop::all_of(table);
    }

    /// The stops of projects the last table named.
    pub(crate) fn stops(&self) -> BTreeSet<Stop> {
        self.stops.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Those of them whose project has nothing left here: no process, crashed or being ended, nothing frozen, no turn
    /// under way, no build, nor a command cron (`cron_runs`). None where the runtime cannot tell what runs. The stops
    /// are read before the rest (`stopped`).
    pub(crate) fn nothing_left(&self, cron_runs: impl Fn(&str) -> bool) -> BTreeSet<Stop> {
        let mut stops = self.stops();
        // After the look of a pass that is under way, which hands what it ends on to those apps' turns.
        let look = self.turns.look();
        let Some(listed) = self.listed() else { return BTreeSet::new() };
        let listed = listed.iter().filter_map(|(id, _)| super::app_of(id));
        let mut left: BTreeSet<String> = listed.chain(look.busy().iter().cloned()).collect();
        left.extend(self.frozen_apps());
        left.extend(self.being_built());
        stops.retain(|stop| !left.iter().any(|key| stop.bars(key)) && !cron_runs(&stop.project));
        stops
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
