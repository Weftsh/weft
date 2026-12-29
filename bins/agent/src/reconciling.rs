//! Keeping house: running what the routing table points at and nothing else. It looks at every app in one step and stops
//! and starts each in a turn of its own (`turns`; `specs/tla/AppTurns.tla`), so no app waits for another that is slow to
//! listen or to stop.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::PoisonError;

use weft_application::{WantedProcess, plan_processes, wanted_processes};
use weft_contracts::{RoutingTable, Upstreams};
use weft_domain::DeploySpec;
use weft_ports::ProcessStatus;

use super::down::of_apps;
use super::spreads::{self, spread_here};
use super::{Apps, app_of, split_id};

impl Apps {
    /// Runs what the routing table points at and nothing else, leaving frozen and stopped apps, the revision being
    /// built, and every app whose turn is taken now, as they are. Returns what went wrong, for the log; a process that
    /// cannot start is tried again next time. Its caller holds `keeping` (`keep_routed`).
    pub(super) fn reconcile(&self, table: &RoutingTable) -> Vec<String> {
        let look = self.turns.look();
        let routed: BTreeSet<(&str, &str)> =
            table.every_route().map(|r| (r.project.as_str(), r.revision.as_str())).collect();
        let mut problems = Vec::new();
        let keys = routed.iter().map(|(project, revision)| Upstreams::key(project, revision));
        let keys = keys.chain(self.being_built()).chain(look.busy().iter().cloned()).collect();
        for kept in [&self.frozen, &self.filled] {
            if let Err(reason) = kept.keep_only(&keys) {
                problems.push(reason);
            }
        }
        let frozen =
            |id: &str| split_id(id).is_some_and(|(project, revision, _)| self.is_frozen(project, revision));
        let forget = |id: &str| self.runtime.forget_snapshot(id).map_err(|e| e.to_string());
        problems.extend(self.snapshots.clean_up(frozen, |id| look.leaves(id), forget));
        // An app moving here runs once it has arrived, and one leaving stops once the router lets go of it.
        let held_back = crate::moves::held_back(table);
        // A revision built on another server has no deploy spec here, and nothing to run here.
        let specs: Vec<(&str, &str, DeploySpec)> = routed
            .into_iter()
            .filter(|(project, revision)| {
                !self.is_frozen(project, revision) && !self.is_stopped(project, revision)
            })
            .filter(|(project, revision)| {
                let key = Upstreams::key(project, revision);
                !held_back.contains(&key) && !self.builds(&key)
            })
            .filter_map(|(project, revision)| Some((project, revision, self.spec(project, revision)?)))
            .collect();
        self.hold_back(held_back);
        self.follow_stops(table);
        let routed_keys: BTreeSet<String> = specs.iter().map(|(p, r, _)| Upstreams::key(p, r)).collect();
        let web_apps: BTreeSet<String> = specs
            .iter()
            .filter(|(_, _, spec)| spec.web().is_some())
            .map(|(p, r, _)| Upstreams::key(p, r))
            .collect();
        let load = self.read_load();
        self.scale(table, &web_apps, load.as_ref());
        let mut wanted =
            wanted_processes(specs.iter().map(|(p, r, spec)| (*p, *r, spec)), |p, r| self.replicas_of(p, r));
        // A spread's crons, workers and jobs run at its home (decision 0178).
        spreads::web_alone(&mut wanted, &spread_here(table));
        // Not told what runs, nothing is taken for gone: each app runs on, and is sent to, as it was.
        let Some(listed) = self.listed_with_services() else { return problems };
        problems.extend(self.services.settle(&listed).err());
        // From here on the apps alone: no table names a service, which would be stopped for it.
        let mut actual = of_apps(listed);
        // What is halfway through a turn is that turn's: it may not have run yet when this was listed.
        actual.retain(|(id, _)| !look.leaves(id));
        wanted.retain(|wanted| !look.leaves(&wanted.id));
        self.tell_of_memory(&actual, &wanted, &look);
        // What went is no longer sent to, while it starts again below.
        if self.follow_running(&actual, &look)
            && let Err(reason) = self.write_upstreams()
        {
            problems.push(reason);
        }
        let plan = plan_processes(&wanted, &self.beside_the_build(&actual));
        self.held.follow(table, &keys);
        problems.extend(self.hold(wanted.iter().filter(|w| !plan.start.contains(&w.id))));
        // Out of service the way `specs/tla/Replicas.tla` holds safe: unpublished, then stopped once drained.
        let mut stops: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        let drained = self.drained(load.as_ref(), &look);
        let let_go = plan.stop.iter().filter(|id| self.retire(id, &routed_keys, load.as_ref()));
        for id in let_go.chain(&drained) {
            stops.entry(app_of(id).unwrap_or_else(|| id.clone())).or_default().push(id);
        }
        self.crashes.lock().unwrap_or_else(PoisonError::into_inner).retain(|id, _| !plan.stop.contains(id));
        let starting = || wanted.iter().filter(|w| plan.start.contains(&w.id));
        problems.extend(self.follow_calls(table, &keys, starting().map(|w| w.revision.as_str())));
        problems.extend(self.write_upstreams().err());
        // An app takes its time to stop, and as long as it likes to listen: each only in its own turn.
        for turn in look.hand_on(stops.keys().cloned().collect()) {
            stops.get(turn.app()).into_iter().flatten().for_each(|id| self.stop(id));
        }
        problems.extend(starting().flat_map(|process| self.start_again(process)));
        problems
    }

    /// Starts a process the look found not running, unless its app was frozen, stopped or built since, or its turn is
    /// taken: the next look sees to it. What went wrong.
    fn start_again(&self, process: &WantedProcess) -> Vec<String> {
        let (project, revision) = (process.project.as_str(), process.revision.as_str());
        let key = Upstreams::key(project, revision);
        let Some(_turn) = self.turns.of_if_free(&key) else { return Vec::new() };
        if self.is_frozen(project, revision) || self.is_stopped(project, revision) || self.builds(&key) {
            return Vec::new();
        }
        let Some(listed) = self.listed() else { return Vec::new() };
        let was = listed.into_iter().find(|(id, _)| *id == process.id).map(|(_, status)| status);
        if was == Some(ProcessStatus::Running) || !self.may_restart(&process.id, was.is_some()) {
            return Vec::new();
        }
        let started = self.start(process).map_err(|reason| format!("{}: {reason}", process.id));
        started.err().into_iter().chain(self.write_upstreams().err()).collect()
    }
}
