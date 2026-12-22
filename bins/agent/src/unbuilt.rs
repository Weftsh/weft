//! What this server serves of an app the control plane routes to a revision whose build is not here: a promote of a
//! preview built on another server, say, or a rollback to a revision whose build was removed. A job builds it here
//! (decision 0036), and with another job running that may be an hour away. Until its build is here the router and the apps
//! are given the route with the revision it named before, so visitors keep what they had, and its processes, crons and
//! jobs go on; all else of the route, and every other part of the table, is as the control plane says now: who may see
//! it, its firewall, its domains, and whether it is served at all. A build whose job still runs counts as not here: its
//! processes may not be up (`specs/tla/AppsWhileBuilding.tla`, `specs/tla/Promotion.tla`). What production waits for is
//! `standing_in`'s to follow.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use weft_contracts::{HostRoute, InternalApp, RouteEnvironment, RouteMove, RoutingTable, Upstreams};
use weft_domain::{ProjectId, RevisionId};

use crate::Agent;

/// What the control plane routes, where it differs from what is served.
#[derive(Debug, Default)]
pub(crate) struct Unbuilt {
    /// The routing table as the control plane last sent it.
    asked: Mutex<Option<RoutingTable>>,
    /// What was last served in place of what is routed, so each is said once.
    said: Mutex<BTreeSet<StandIn>>,
}

/// The revision `serves` standing in for `routed`, whose build is not here.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct StandIn {
    pub(crate) project: String,
    pub(crate) routed: String,
    pub(crate) serves: String,
    pub(crate) production: bool,
    /// The app is leaving this server, which stops what serves and builds nothing more of it.
    pub(crate) leaving: bool,
}

/// Whether `data_dir` holds the build of `project`'s `revision`: its deploy spec is written once all of it is there.
pub(crate) fn has_build(data_dir: &Path, project: &str, revision: &str) -> bool {
    data_dir.join("builds").join(project).join(format!("{revision}.deploy.json")).is_file()
}

/// `asked` with each app this server cannot serve yet left on the revision it was served with in `before`, where that
/// one `can_stand_in`.
pub(crate) fn servable(
    mut asked: RoutingTable,
    before: &RoutingTable,
    working: bool,
    built: impl Fn(&HostRoute) -> bool,
    can_stand_in: impl Fn(&HostRoute) -> bool,
) -> (RoutingTable, BTreeSet<StandIn>) {
    let mut standing_in = BTreeSet::new();
    for route in asked.routes.iter_mut().chain(&mut asked.private) {
        if elsewhere(route) || (!working && sent_on(route)) || built(route) {
            continue;
        }
        if let Some(was) = before.every_route().find(|was| same_app(was, route) && can_stand_in(was)) {
            standing_in.insert(StandIn {
                project: route.project.clone(),
                routed: std::mem::replace(&mut route.revision, was.revision.clone()),
                serves: was.revision.clone(),
                production: route.environment == RouteEnvironment::Production,
                leaving: matches!(route.moving, Some(RouteMove::Leaving { .. })),
            });
        }
    }
    for stand_in in &standing_in {
        calls_as(&mut asked, stand_in);
    }
    (asked, standing_in)
}

/// Whether `route`'s app is not here: it has yet to arrive, or has left, and its router sends it on (decision 0071).
/// One that is leaving is here until it has stopped.
fn elsewhere(route: &HostRoute) -> bool {
    let leaving = matches!(route.moving, Some(RouteMove::Leaving { .. }));
    !leaving && route.moving.as_ref().is_some_and(|part| !part.serves_here())
}

/// Whether another of the app's servers takes a spread's visitors here: it runs the revision already (decision 0178). A
/// production's home goes on with what it served, whose crons, workers and jobs run there alone; and a server whose job
/// keeps it from getting the build next goes on serving too.
fn sent_on(route: &HostRoute) -> bool {
    route.spread_from.is_some() && route.servers.iter().any(|server| server.runs(&route.revision))
}

/// Whether `was` served here the app `now` routes: a project's production, whatever its names, or a preview by its name.
fn same_app(was: &HostRoute, now: &HostRoute) -> bool {
    was.project == now.project
        && was.environment == now.environment
        && !matches!(was.moving, Some(RouteMove::Forwarding { .. }))
        && (was.host == now.host || now.environment == RouteEnvironment::Production)
}

/// Has the calls that what serves makes inside its networks be those of the app it stands in for.
fn calls_as(table: &mut RoutingTable, stand_in: &StandIn) {
    let Some(calls) = &mut table.calls else { return };
    let mut apps = calls.apps.iter();
    if let Some(app) = apps.find(|app| app.revision == stand_in.routed).cloned() {
        // It calls as that app; calls to that app find the route, which names it. First, before what its own branch's
        // address may say of it.
        calls.apps.insert(0, InternalApp { revision: stand_in.serves.clone(), host: None, ..app });
    }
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
        let said = std::mem::replace(
            &mut *self.unbuilt.said.lock().unwrap_or_else(PoisonError::into_inner),
            standing_in.clone(),
        );
        for new in standing_in.difference(&said).filter(|new| !new.leaving) {
            let text = format!(
                "this server has no build of {}: it serves {} until it has built it",
                new.routed, new.serves
            );
            self.apps.note(&new.project, &new.routed, "routing", text);
        }
        self.standing_in.follow(standing_in);
        served
    }

    /// `asked` for the crons, which run beside any job and are called here alone.
    pub(crate) fn routes_for_crons(&self, asked: RoutingTable) -> RoutingTable {
        self.servable(asked, true).0
    }

    fn servable(&self, asked: RoutingTable, working: bool) -> (RoutingTable, BTreeSet<StandIn>) {
        let before = self.last_routes().unwrap_or_default();
        let built = |route: &HostRoute| self.built(&route.project, &route.revision, working);
        servable(asked, &before, working, built, |was| {
            built(was) && !self.apps.is_stopped(&was.project, &was.revision)
        })
    }

    /// Whether `revision`'s build is here, and not still made or started by the job that runs (`working`). Its ids are
    /// checked before they become a path.
    pub(crate) fn built(&self, project: &str, revision: &str, working: bool) -> bool {
        ProjectId::parse(project).is_ok()
            && RevisionId::parse(revision).is_ok()
            && has_build(&self.config.data_dir, project, revision)
            && !(working && self.apps.builds(&Upstreams::key(project, revision)))
    }
}

#[cfg(test)]
#[path = "unbuilt_tests.rs"]
mod tests;
