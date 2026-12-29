//! A release command, a one-off command and a cron's command reach the services their project is linked to as its app
//! does (decision 2051): by name, on the revision's own ports. Nothing else a server runs for a project does: a build
//! runs whatever a branch and its packages hold.
//!
//! `specs/tla/CallerPorts.tla`: a command is counted as its revision's from before it asks for the ports until nothing of
//! it runs, so none is taken back meanwhile, also where no app of the revision runs and no table routes it.

use weft_contracts::{RouteEnvironment, RoutedService, RoutingTable, Upstreams};
use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandServices, CommandSpec};

use super::super::Apps;
use super::super::caller_ports::service_ports::App;

/// Runs commands as `revision`'s app runs, by `runner`. One that cannot be given its way to every service does not start.
pub(crate) struct AsTheApp<'a> {
    pub(crate) apps: &'a Apps,
    pub(crate) runner: &'a dyn CommandRunner,
    pub(crate) project: &'a str,
    pub(crate) revision: &'a str,
    /// Whether a build is production's, which no table says yet; `None` for a deployment, of which the table does.
    pub(crate) production: Option<bool>,
}

impl CommandRunner for AsTheApp<'_> {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        // Where apps are plain processes there is no way to a service, for them or for a command.
        if !self.apps.runtime.takes_calls() {
            return self.runner.run(spec);
        }
        let failed = |reason: String| CommandError { command: spec.command.to_owned(), reason };
        let table = crate::last_routes(&self.apps.data_dir).unwrap_or_default();
        let Some(app) = self.app(&table).map_err(failed)? else { return self.runner.run(spec) };
        let linked = app.linked(&table);
        if linked.is_empty() {
            return self.runner.run(spec);
        }
        // Until `run` below has answered: the command's container and its network are gone by then.
        let _counted = self.apps.callers.count_command(self.revision);
        let services = self.apps.services_for_a_command(&table, app, &linked).map_err(failed)?;
        self.runner.run(&CommandSpec { services: Some(&services), ..*spec })
    }
}

impl AsTheApp<'_> {
    /// What the services are judged by. `None` where nobody says which environment it is of and its project is linked to
    /// no service in either; where it is linked to one, why the command does not run.
    fn app(&self, table: &RoutingTable) -> Result<Option<App<'_>>, String> {
        let (project, revision) = (self.project, self.revision);
        let environment = match self.production {
            Some(true) => Some(RouteEnvironment::Production),
            Some(false) => Some(RouteEnvironment::Preview),
            None => self.apps.environment_of(table, project, revision),
        };
        let mut links =
            table.services.iter().flat_map(|routed| &routed.services).flat_map(|service| &service.links);
        match environment {
            Some(environment) => Ok(Some(App { project, revision, environment })),
            None if links.any(|link| link.project == project) => Err(format!(
                "no address leads to {revision} on this server any more, so it is not known which of the project's \
                 services it may reach: run the command against a newer deployment"
            )),
            None => Ok(None),
        }
    }
}

impl Apps {
    /// The way to each of `linked` for a command of `app` that is counted, once the router listens on all of them.
    fn services_for_a_command(
        &self,
        table: &RoutingTable,
        app: App<'_>,
        linked: &[&RoutedService],
    ) -> Result<CommandServices, String> {
        let hosts = self.name_the_teams(table)?;
        let key = Upstreams::key(app.project, app.revision);
        // An app that is starting may have the ports by now.
        let runs = || self.turns.taken().contains(&key) || self.may_run(app.revision);
        let give = || self.give_service_ports(app, linked);
        let (ports, left_out) = self.callers.services(app, linked, give, runs, 1)?;
        if left_out.is_empty() {
            return Ok(CommandServices { hosts, ports });
        }
        let names = left_out.join(", ");
        Err(format!(
            "it has no way to {names}, which its project is linked to: the router did not listen for it in time"
        ))
    }
}

#[cfg(test)]
#[path = "command_services_tests.rs"]
mod tests;
