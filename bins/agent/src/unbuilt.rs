//! What this server serves of an app the control plane routes to a revision whose build is not here: a rollback to one
//! whose build was removed, say. A job builds it again here (decision 0036), and with another job running that may be an
//! hour away. Until its build is here the router and the apps are given the route with the revision it named before, so
//! visitors keep what they had; all else of the route, and every other part of the table, is as the control plane says
//! now. A build whose job still runs counts as not here: its processes may not be up (`specs/tla/AppsWhileBuilding.tla`).
//! Of a production, what it says of its apps (`app_states`) says so to the control plane, with why the build failed once
//! one has, for the deployment production points at to show.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use weft_contracts::{
    AssignedJob, HostRoute, ReportedApp, ReportedStandIn, RouteEnvironment, RouteMove, RoutingTable,
    Upstreams, Work,
};
use weft_domain::{REBUILD_ROUND, SaidReason, StandsInFor, Timestamp};

use crate::Agent;

/// What the control plane routes, where it differs from what is served.
#[derive(Debug, Default)]
pub(crate) struct Unbuilt {
    /// The routing table as the control plane last sent it.
    asked: Mutex<Option<RoutingTable>>,
    /// What was last served in place of what is routed, so each is said once.
    said: Mutex<BTreeSet<StandIn>>,
    /// The last builds here that failed, by project and revision.
    failed: Mutex<BTreeMap<(String, String), Failed>>,
}

/// Why a build failed, and when.
#[derive(Debug)]
struct Failed {
    why: SaidReason,
    at: Timestamp,
}

impl Unbuilt {
    /// Puts on each of `apps` that is production's in place of another which one that is, and why its build failed.
    pub(crate) fn say(&self, apps: &mut [ReportedApp]) {
        let failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        for wait in said.iter().filter(|wait| wait.production) {
            let why =
                failed.get(&(wait.project.clone(), wait.routed.clone())).map(|failed| failed.why.clone());
            let of_it = |app: &&mut ReportedApp| {
                app.project.as_str() == wait.project && app.revision.as_str() == wait.serves
            };
            for app in apps.iter_mut().filter(of_it) {
                let revision = wait.routed.as_str().into();
                app.stands_in_for = Some(ReportedStandIn { revision, failed: why.clone() });
            }
        }
    }

    /// Keeps why `job`, a build, failed, once the control plane was told of its end: what is served meanwhile is said
    /// with it from then on.
    pub(crate) fn ended(&self, job: &AssignedJob, outcome: &Result<(), String>, at: Timestamp) {
        let Work::Build { project, revision, ahead: false, .. } = &job.work else { return };
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (project.clone(), revision.clone());
        match outcome {
            Ok(()) => failed.remove(&key),
            Err(why) => failed.insert(key, Failed { why: StandsInFor::held(why), at }),
        };
    }

    /// Forgets why builds failed that nothing waits for now: at once where the build is here, and otherwise once
    /// `REBUILD_ROUND` has passed, by when the control plane may have it built again. Production pointed away and back
    /// at it sooner finds it as it was.
    fn forget(&self, waits: &BTreeSet<StandIn>, now: Timestamp, data_dir: &Path) {
        self.failed.lock().unwrap_or_else(PoisonError::into_inner).retain(|(project, revision), failed| {
            waits.iter().any(|wait| wait.project == *project && wait.routed == *revision)
                || (now.since(failed.at) < REBUILD_ROUND && !has_build(data_dir, project, revision))
        });
    }
}

/// The revision `serves` standing in for `routed`, whose build is not here.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct StandIn {
    project: String,
    routed: String,
    serves: String,
    /// Production's, not a preview's.
    production: bool,
}

/// Whether `data_dir` holds the build of `project`'s `revision`: its deploy spec is written once all of it is there.
pub(crate) fn has_build(data_dir: &Path, project: &str, revision: &str) -> bool {
    data_dir.join("builds").join(project).join(format!("{revision}.deploy.json")).is_file()
}

/// `asked` with each app this server cannot serve yet left on the revision it was served with in `before`.
fn servable(
    mut asked: RoutingTable,
    before: &RoutingTable,
    working: bool,
    built: impl Fn(&HostRoute) -> bool,
) -> (RoutingTable, BTreeSet<StandIn>) {
    let mut standing_in = BTreeSet::new();
    for route in asked.routes.iter_mut().chain(&mut asked.private) {
        // An app moving through is served, held or sent on as its move says (decision 0071).
        let served_here = route.moving.as_ref().is_none_or(RouteMove::serves_here);
        // Another of the app's servers takes its visitors, once no job keeps this one from getting the build next
        // (decision 0178).
        let sent_on = !working && route.servers.iter().any(|server| server.runs(&route.revision));
        if !served_here || sent_on || built(route) {
            continue;
        }
        if let Some(was) = before.every_route().find(|was| same_app(was, route) && built(was)) {
            let routed = std::mem::replace(&mut route.revision, was.revision.clone());
            let (project, serves) = (route.project.clone(), was.revision.clone());
            let production = route.environment == RouteEnvironment::Production;
            standing_in.insert(StandIn { project, routed, serves, production });
        }
    }
    (asked, standing_in)
}

/// Whether both route one app: a project's production, whatever its names, or a preview by its name.
pub(crate) fn same_app(was: &HostRoute, now: &HostRoute) -> bool {
    was.project == now.project
        && was.environment == now.environment
        && (was.host == now.host || now.environment == RouteEnvironment::Production)
}

impl Agent {
    /// The routing table as the control plane last sent it, which says what is to be built here and how far each move
    /// has got; the one on disk until this agent has read one.
    pub(crate) fn asked_routes(&self) -> Option<RoutingTable> {
        let asked = self.unbuilt.asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
        asked.or_else(|| self.last_routes())
    }

    /// Keeps `asked` as what the control plane now routes, and hands back what the router and the apps are given.
    /// `working` says a job runs: the build it makes is not here yet.
    pub(crate) fn take_routes(&self, asked: &RoutingTable, working: bool) -> RoutingTable {
        *self.unbuilt.asked.lock().unwrap_or_else(PoisonError::into_inner) = Some(asked.clone());
        let (served, standing_in) = self.servable(asked.clone(), working);
        self.unbuilt.forget(&standing_in, self.apps.now(), &self.config.data_dir);
        let said = std::mem::replace(
            &mut *self.unbuilt.said.lock().unwrap_or_else(PoisonError::into_inner),
            standing_in.clone(),
        );
        for new in standing_in.difference(&said) {
            let text = format!(
                "this server has no build of {}: it serves {} until it has built it",
                new.routed, new.serves
            );
            self.apps.note(&new.project, &new.routed, "routing", text);
        }
        served
    }

    /// `asked` for the crons, which run beside any job and are called here alone.
    pub(crate) fn routes_for_crons(&self, asked: RoutingTable) -> RoutingTable {
        self.servable(asked, true).0
    }

    fn servable(&self, asked: RoutingTable, working: bool) -> (RoutingTable, BTreeSet<StandIn>) {
        let before = self.last_routes().unwrap_or_default();
        servable(asked, &before, working, |route| {
            let key = Upstreams::key(&route.project, &route.revision);
            has_build(&self.config.data_dir, &route.project, &route.revision)
                && !(working && self.apps.builds(&key))
        })
    }
}

#[cfg(test)]
#[path = "unbuilt_tests.rs"]
mod tests;
