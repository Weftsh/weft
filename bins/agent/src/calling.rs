//! An app's calls to its team's others (decision 0167), as the agent arranges them where the runtime gives apps
//! networks that can make them: the team's projects named in the hosts file; the caller ports of the revisions about to
//! start, given together so the router listens on them all in one look; the port of every revision neither routed here
//! nor running taken back; and each process started with its revision's port once the router listens on it.
//!
//! The same for the services its project is linked to (decision 2051), each on a port of its own (`service_ports`), which
//! is taken back too once the two are not linked and nothing of the revision runs. Its commands reach them as well
//! (`command_services`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use weft_application::WantedProcess;
use weft_contracts::{RouteEnvironment, RoutedService, RoutingTable, Upstreams};
use weft_ports::{ProcessCalls, ProcessStatus, ServicePort};

use super::caller_ports::service_ports::App;
use super::{Apps, split_id};

impl Apps {
    /// Names the team's projects and services, takes back the ports of every revision `routed` does not hold and nothing
    /// of which runs (a frozen app keeps its own), and gives each revision `starting` its own. Returns what went wrong.
    pub(super) fn follow_calls<'a>(
        &self,
        table: &RoutingTable,
        routed: &BTreeSet<String>,
        starting: impl Iterator<Item = &'a str>,
    ) -> Vec<String> {
        if !self.runtime.takes_calls() {
            return Vec::new();
        }
        let mut problems = Vec::new();
        problems.extend(self.name_the_teams(table).err());
        // Read before what runs: a start that is over by then is listed.
        let busy = self.turns.taken();
        // Not told what runs, it takes no port back: an app may be calling through it.
        let running: Option<BTreeSet<String>> = self.listed().map(|all| {
            let revision = |id: &str| split_id(id).map(|(_, revision, _)| revision.to_owned());
            all.iter().filter_map(|(id, _)| revision(id)).collect()
        });
        let apps: Vec<(&str, &str)> = routed.iter().filter_map(|key| key.rsplit_once('/')).collect();
        let routed: BTreeSet<&str> = apps.iter().map(|(_, revision)| *revision).collect();
        let runs = |revision: &str| running.as_ref().is_none_or(|running| running.contains(revision));
        if let Err(why) = self.callers.keep_only(|revision| runs(revision) || routed.contains(revision)) {
            problems.push(why);
        }
        let kept = self.callers.keep_services(|given| {
            let (project, revision) = (given.project.as_str(), given.revision.as_str());
            let key = Upstreams::key(project, revision);
            let environment = self.environment_of(table, project, revision).unwrap_or(given.environment);
            let linked = || App { project, revision, environment }.linked(table);
            let kept = runs(revision)
                || busy.contains(&key)
                || self.builds(&key)
                || (routed.contains(revision) && linked().iter().any(|service| service.id == given.service));
            kept.then_some(environment)
        });
        problems.extend(kept.err());
        let starting: BTreeSet<&str> = starting.collect();
        for revision in &starting {
            if let Err(why) = self.give_caller_port(revision) {
                problems.push(format!("{revision}: {why}"));
            }
        }
        for (project, revision) in apps.into_iter().filter(|(_, revision)| starting.contains(revision)) {
            let Some(environment) = self.environment_of(table, project, revision) else { continue };
            let app = App { project, revision, environment };
            if let Err(why) = self.give_service_ports(app, &app.linked(table)) {
                problems.push(format!("{revision}: {why}"));
            }
        }
        problems
    }

    /// Names every project and service of the team that `table` names in the hosts file.
    fn name_the_teams(&self, table: &RoutingTable) -> Result<PathBuf, String> {
        let projects = table.calls.iter().flat_map(|calls| calls.projects.iter().map(|p| p.name.as_str()));
        let services =
            table.services.iter().flat_map(|routed| routed.services.iter().map(|s| s.name.as_str()));
        self.callers.name(projects, services)
    }

    /// The environment `project`'s `revision` runs in: as `table` has it, or the build's while no route names it yet.
    fn environment_of(
        &self,
        table: &RoutingTable,
        project: &str,
        revision: &str,
    ) -> Option<RouteEnvironment> {
        let production = table
            .runs_as_production(project, revision)
            .or_else(|| self.builds_as_production(&Upstreams::key(project, revision)))?;
        Some(if production { RouteEnvironment::Production } else { RouteEnvironment::Preview })
    }

    /// How `process` calls its team's other apps and reaches its services: none where the runtime cannot make the calls,
    /// and none, said in its log, when the router does not listen for them in time; it has them once it next starts.
    pub(super) fn calls_for(&self, process: &WantedProcess) -> Option<ProcessCalls> {
        if !self.runtime.takes_calls() {
            return None;
        }
        let (project, revision) = (process.project.as_str(), process.revision.as_str());
        // The newest there is: a build starts its app before the house-keeping has seen the table that links it.
        let table = crate::last_routes(&self.data_dir);
        let named = table.as_ref().map_or(Ok(()), |table| self.name_the_teams(table).map(|_| ()));
        let table = table.unwrap_or_default();
        let app = self.environment_of(&table, project, revision).map(|environment| App {
            project,
            revision,
            environment,
        });
        let linked = app.map(|app| app.linked(&table)).unwrap_or_default();
        // Listed before the wait for the caller port, so the router takes them all in one look.
        let given = app.map_or(Ok(()), |app| self.give_service_ports(app, &linked));
        let calls = named.and_then(|()| {
            self.callers.calls(revision, || self.give_caller_port(revision), || self.may_run(revision))
        });
        let mut calls = match calls {
            Ok(calls) => calls,
            Err(why) => {
                let services = if linked.is_empty() { "" } else { " and to its services" };
                self.say_without(process, &format!("calls to the team's other apps{services}"), &why);
                return None;
            }
        };
        if let Some(app) = app {
            calls.services =
                given.and_then(|()| self.services_for(process, app, &linked)).unwrap_or_else(|why| {
                    self.say_without(process, "its services", &why);
                    Vec::new()
                });
        }
        Some(calls)
    }

    /// The ports `process` reaches each of `linked` on; its log says which the router did not listen for in time.
    fn services_for(
        &self,
        process: &WantedProcess,
        app: App<'_>,
        linked: &[&RoutedService],
    ) -> Result<Vec<ServicePort>, String> {
        let give = || self.give_service_ports(app, linked);
        let runs = || self.may_run(app.revision);
        let (reached, left_out) = self.callers.services(app, linked, give, runs, 0)?;
        if !left_out.is_empty() {
            let without = format!("a way to {}", left_out.join(", "));
            self.say_without(process, &without, "the router did not listen for it in time");
        }
        Ok(reached)
    }

    /// Whether a process of `revision` runs, as far as the runtime can tell.
    fn may_run(&self, revision: &str) -> bool {
        let of_it = |id: &str| split_id(id).is_some_and(|(_, of, _)| of == revision);
        self.listed().is_none_or(|all| all.iter().any(|(id, is)| of_it(id) && *is == ProcessStatus::Running))
    }

    fn say_without(&self, process: &WantedProcess, what: &str, why: &str) {
        let text = format!("weft: started without {what}, which it has once it next starts: {why}");
        self.note(&process.project, &process.revision, &process.service.name, text);
    }
}

#[path = "command_services.rs"]
pub(super) mod command_services;

#[cfg(test)]
#[path = "calling_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "calling_services_tests.rs"]
mod services_tests;
