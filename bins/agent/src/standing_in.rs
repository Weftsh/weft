//! Production goes on being served while this server builds the deployment it was pointed at (decision 0036;
//! `specs/tla/Promotion.tla`). A promote, or a rollback, names a revision this server may have no build of: a preview
//! built on another server, or one whose build the disk floor removed. Until its build is here and its processes
//! answer, the revision this server served production with before goes on being served in its place, named by the
//! `routes.json` the router reads and everything here runs by: its processes, crons, workers and jobs, and none of the
//! other's. Everything else is the newest table's: who may see it, its firewall, its domains, and whether it is served
//! at all. A build that fails leaves it so, is told to the control plane, and is asked for again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_contracts::{
    ApiError, ErrorCode, HostRoute, MissingBuild, ReportedApp, ReportedStandIn, RouteEnvironment, RouteMove,
    RoutingTable, Upstreams,
};
use weft_domain::{KEY_VARIABLE, ProjectId, RevisionId, SaidReason, StandsInFor};

use crate::Agent;

/// How often the rules of what stands in are read while a job is worked on, when no claim is held to say they changed.
const RULES_EVERY: Duration = Duration::from_secs(2);

/// What `<revision>.` is followed by in the name of the file that marks a build whose processes have yet to answer.
const UNSTARTED: &str = "unstarted";

/// A production served by the revision before, while the one its table names has no build here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wait {
    pub(crate) project: String,
    /// The revision the control plane's table names.
    pub(crate) wanted: String,
    /// The one served meanwhile, whose build is here.
    pub(crate) serves: String,
}

/// What waits for a build here, as the last table read has it.
#[derive(Debug, Default)]
pub(crate) struct StandingIn(Mutex<Standing>);

#[derive(Debug, Default)]
struct Standing {
    waits: Vec<Wait>,
    /// Why the last build here of each revision waited for failed, by its key.
    failed: BTreeMap<String, SaidReason>,
    /// The same of a build whose job's end the control plane has yet to be told of.
    unsaid: Option<(String, SaidReason)>,
}

impl StandingIn {
    fn now(&self) -> MutexGuard<'_, Standing> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether anything stands in.
    fn any(&self) -> bool {
        !self.now().waits.is_empty()
    }

    /// Whether production waits here for `revision` of `project`.
    pub(crate) fn waits_for(&self, project: &str, revision: &str) -> bool {
        self.now().waits.iter().any(|wait| wait.project == project && wait.wanted == revision)
    }

    fn follow(&self, waits: Vec<Wait>) {
        let mut now = self.now();
        now.failed.retain(|key, _| waits.iter().any(|w| Upstreams::key(&w.project, &w.wanted) == *key));
        now.waits = waits;
    }

    /// A build of `key` ended as `end` says.
    fn ended(&self, key: &str, end: &Result<(), String>) {
        let mut now = self.now();
        now.unsaid = end.as_ref().err().map(|why| (key.to_owned(), StandsInFor::held(why)));
        if end.is_ok() {
            now.failed.remove(key);
        }
    }

    /// The control plane was told how the last build's job ended, so this server's own word may say why it failed. Said
    /// before, the control plane would take the job's end for one of a build it knew to fail, and leave it out of the
    /// team's activity log.
    pub(crate) fn told(&self) {
        let mut now = self.now();
        if let Some((key, why)) = now.unsaid.take() {
            now.failed.insert(key, why);
        }
    }

    /// The revisions waited for, which are asked for before anything else this server lacks.
    pub(crate) fn asked(&self) -> Vec<MissingBuild> {
        let wanted = |w: &Wait| MissingBuild { project: w.project.clone(), revision: w.wanted.clone() };
        self.now().waits.iter().map(wanted).collect()
    }

    /// Says on each of `apps` that stands in for another which one, and why its last build here failed.
    pub(crate) fn say(&self, apps: &mut [ReportedApp]) {
        let now = self.now();
        for wait in &now.waits {
            let failed = now.failed.get(&Upstreams::key(&wait.project, &wait.wanted)).cloned();
            let stands_in = ReportedStandIn { revision: wait.wanted.clone(), failed };
            for app in apps.iter_mut().filter(|a| a.project == wait.project && a.revision == wait.serves) {
                app.stands_in_for = Some(stands_in.clone());
            }
        }
    }

    /// Whether `revision` of `project` stands in for another.
    fn serves(&self, project: &str, revision: &str) -> bool {
        self.now().waits.iter().any(|wait| wait.project == project && wait.serves == revision)
    }
}

/// Has each production route of `table` whose revision is not `built` here name the revision `last` had this server
/// serve that production with, where that one is `servable`, and says which wait. A route moved away is the router's to
/// send on, and an app moving here serves nothing before it arrives; a spread leaves its visitors to a server that runs
/// the new revision already (decision 0178). A server an app is leaving builds nothing for it.
pub(crate) fn stand_in(
    table: &mut RoutingTable,
    last: &RoutingTable,
    built: impl Fn(&str, &str) -> bool,
    servable: impl Fn(&str, &str) -> bool,
) -> Vec<Wait> {
    let mut waits: Vec<Wait> = Vec::new();
    for route in table.routes.iter_mut().chain(&mut table.private) {
        if !serves_production(route) || sent_on(route) || built(&route.project, &route.revision) {
            continue;
        }
        let Some(before) = production_of(last, &route.project).filter(|r| servable(&route.project, r)) else {
            continue;
        };
        let wanted = std::mem::replace(&mut route.revision, before.to_owned());
        let wait = Wait { project: route.project.clone(), wanted, serves: before.to_owned() };
        if !matches!(route.moving, Some(RouteMove::Leaving { .. })) && !waits.contains(&wait) {
            waits.push(wait);
        }
    }
    for wait in &waits {
        calls_as(table, &wait.wanted, &wait.serves);
    }
    waits
}

fn serves_production(route: &HostRoute) -> bool {
    let elsewhere = matches!(route.moving, Some(RouteMove::Arriving { .. } | RouteMove::Forwarding { .. }));
    route.environment == RouteEnvironment::Production && !elsewhere
}

/// Whether this server runs `route`'s production as a spread and another of its servers runs the new revision already.
fn sent_on(route: &HostRoute) -> bool {
    route.spread_from.is_some() && route.servers.iter().any(|server| server.runs(&route.revision))
}

/// The revision `table` serves `project`'s production with here.
fn production_of<'a>(table: &'a RoutingTable, project: &str) -> Option<&'a str> {
    let gone = |route: &HostRoute| matches!(route.moving, Some(RouteMove::Forwarding { .. }));
    let mut routes = table.every_route().filter(|route| route.project == project && !gone(route));
    routes.find(|route| route.environment == RouteEnvironment::Production).map(|r| r.revision.as_str())
}

/// Has the calls `serves` makes inside its networks be those of the app `wanted` is, which it stands in for.
fn calls_as(table: &mut RoutingTable, wanted: &str, serves: &str) {
    let Some(calls) = &mut table.calls else { return };
    let mut apps = calls.apps.iter();
    if let Some(app) = apps.find(|app| app.revision == wanted).cloned() {
        // It calls as that app; calls to that app find the route, which names it. First, before what its own branch's
        // address may say of it.
        calls.apps.insert(0, weft_contracts::InternalApp { revision: serves.to_owned(), host: None, ..app });
    }
}

/// Has `table` serve what `served` did, by its own rules: while a job is worked on nothing starts or stops an app, so
/// each route keeps the revision it had and its part in a move, and one `served` has none for waits for the job.
pub(crate) fn rules_alone(table: &mut RoutingTable, served: &RoutingTable) {
    let before = |route: &HostRoute| {
        served.every_route().find(|was| {
            was.project == route.project
                && (was.host == route.host || (serves_production(was) && serves_production(route)))
        })
    };
    let mut stood_in = Vec::new();
    for routes in [&mut table.routes, &mut table.private] {
        routes.retain_mut(|route| {
            let Some(was) = before(route) else { return false };
            if route.revision != was.revision {
                stood_in.push((
                    std::mem::replace(&mut route.revision, was.revision.clone()),
                    was.revision.clone(),
                ));
            }
            route.moving = was.moving.clone();
            true
        });
    }
    stood_in.dedup();
    for (wanted, serves) in stood_in {
        calls_as(table, &wanted, &serves);
    }
}

/// Removes the build `mark` is beside, by its deploy spec, which makes it one, and then `mark`.
fn drop_unstarted(mark: &Path) {
    match std::fs::remove_file(mark.with_extension("deploy.json")) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("cannot remove a build that did not start: {error}");
        }
        _ => drop(std::fs::remove_file(mark)),
    }
}

/// Removes each build production waited for that the agent before this one did not live to start: whether it starts,
/// nobody knows, so it is asked for again, and what stands in goes on being served meanwhile.
pub(crate) fn clear_unstarted(data_dir: &Path) {
    let within = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten();
    let beside = within(&data_dir.join("builds")).flat_map(|project| within(&project.path()));
    let marks =
        beside.map(|file| file.path()).filter(|path| path.extension().is_some_and(|e| e == UNSTARTED));
    marks.for_each(|mark| drop_unstarted(&mark));
}

impl Agent {
    /// The routing table for this server, with what stands in for each production it has no build of, and the table's
    /// `ETag`.
    pub(crate) fn fetch_routes(&self) -> Result<(RoutingTable, Option<String>, Vec<Wait>), ApiError> {
        let (mut table, etag) = self.client.routes()?;
        let waits = self.last_routes().map_or_else(Vec::new, |last| {
            stand_in(&mut table, &last, |p, r| self.built(p, r), |p, r| self.servable(p, r))
        });
        Ok((table, etag, waits))
    }

    /// The control plane's table as this server serves it now, whose crons are to run: which productions are here is
    /// the newest table's word, and each is the revision the router's table names, until that table names another. A
    /// build may be here before then: until its job's end is told, or while another job is worked on.
    pub(crate) fn routes_as_served(&self) -> Result<RoutingTable, ApiError> {
        let (mut table, _) = self.client.routes()?;
        if let Some(last) = self.last_routes() {
            stand_in(&mut table, &last, |_, _| false, |p, r| self.servable(p, r));
        }
        Ok(table)
    }

    /// Whether `revision`'s build is here, and its processes answered where production waited for them. Its ids are
    /// checked before they become a path.
    fn built(&self, project: &str, revision: &str) -> bool {
        ProjectId::parse(project).is_ok()
            && RevisionId::parse(revision).is_ok()
            && self.deploy_spec(project, revision).is_file()
            && !self.unstarted(project, revision).exists()
    }

    /// Whether this server can go on serving `revision`: its build is here, and the disk floor did not stop it.
    fn servable(&self, project: &str, revision: &str) -> bool {
        self.built(project, revision) && !self.apps.is_stopped(project, revision)
    }

    fn deploy_spec(&self, project: &str, revision: &str) -> PathBuf {
        self.config.data_dir.join("builds").join(project).join(format!("{revision}.deploy.json"))
    }

    /// What marks a build production waits for, beside it, from before it is made until its processes answered.
    fn unstarted(&self, project: &str, revision: &str) -> PathBuf {
        self.deploy_spec(project, revision).with_file_name(format!("{revision}.{UNSTARTED}"))
    }

    /// Writes the control plane's routing table to `<data>/routes.json` for the router, atomically, so the router
    /// never reads half a file, with what stands in for a production with no build here. If the control plane cannot be
    /// reached, the last table stays, and the router keeps serving it.
    pub(crate) fn refresh_routes(&self) -> Result<RoutingTable, ApiError> {
        let (table, etag, waits) = self.fetch_routes()?;
        self.write_routes(&table)?;
        self.standing_in.follow(waits);
        *self.etag.lock().unwrap_or_else(PoisonError::into_inner) = etag;
        crate::edge::write_addresses(&self.config.data_dir, table.edge.as_ref());
        Ok(table)
    }

    fn write_routes(&self, table: &RoutingTable) -> Result<(), ApiError> {
        let written = std::fs::create_dir_all(&self.config.data_dir).and_then(|()| {
            let json = serde_json::to_vec_pretty(table).map_err(std::io::Error::other)?;
            let temp = self.config.data_dir.join(".routes.json.tmp");
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, self.config.data_dir.join("routes.json"))
        });
        written.map_err(|e| ApiError::new(ErrorCode::Internal, format!("cannot write routes.json: {e}")))
    }

    /// Does `build`, a job's build of `revision`, holding production to the revision that stands in for it until its
    /// processes answered. One that failed leaves no build behind, so it is asked for again, as is one this agent does
    /// not live to start (`clear_unstarted`).
    pub(crate) fn while_standing_in(
        &self,
        (project, revision): (&str, &str),
        build: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.standing_in.waits_for(project, revision) {
            return build();
        }
        let mark = self.unstarted(project, revision);
        let cannot = |error: std::io::Error| format!("cannot keep {}: {error}", mark.display());
        let end = std::fs::write(&mark, "").map_err(cannot).and_then(|()| build());
        let end = end.and_then(|()| std::fs::remove_file(&mark).map_err(cannot));
        if end.is_err() {
            drop_unstarted(&mark);
        }
        self.standing_in.ended(&Upstreams::key(project, revision), &end);
        end
    }

    /// Until `finished`: reads the rules of what stands in every two seconds, and tells the control plane what it
    /// serves. A job may take minutes, no claim is held meanwhile to say what changed, and a project made private or
    /// taken down is so at once. What it reads is put to no app: that waits for the job (`rules_alone`).
    pub(crate) fn keep_rules(&self, finished: &AtomicBool) {
        let Some(served) = self.last_routes().filter(|_| self.standing_in.any()) else { return };
        let mut read = Instant::now();
        while !finished.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
            if read.elapsed() < RULES_EVERY {
                continue;
            }
            read = Instant::now();
            self.read_rules(&served);
            self.ship_states();
        }
    }

    /// Writes the newest rules for what `served` serves; out of reach, the last stay, as they do for any table.
    fn read_rules(&self, served: &RoutingTable) {
        let Ok((mut table, _)) = self.client.routes() else { return };
        rules_alone(&mut table, served);
        if self.last_routes().as_ref() != Some(&table)
            && let Err(error) = self.write_routes(&table)
        {
            eprintln!("{}", error.message);
        }
    }

    /// The key a job is delivered to `revision` of `project` with, where it stands in for another: its own, which it
    /// knows a delivery by.
    pub(crate) fn own_key(&self, project: &str, revision: &str) -> Option<String> {
        if !self.standing_in.serves(project, revision) {
            return None;
        }
        self.apps.env(project, revision).remove(KEY_VARIABLE)
    }
}

#[cfg(test)]
#[path = "standing_in_tests.rs"]
mod tests;
