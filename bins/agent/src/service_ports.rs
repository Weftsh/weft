//! The ports apps reach their services on (decision 2051): one on the server's loopback for each revision and each
//! service its project is linked to in its environment, listed in `callers.json` beside the caller ports. What
//! `specs/tla/CallerPorts.tla` says of an app holds here of one revision and one service: a process is given the port
//! only once the router says that it listens on it for exactly that, and it is taken back only once no process of the
//! revision runs, those of its commands among them (`command_services`).
//!
//! Whether an app may reach a service is the router's to say, by the table, at each connection. That an app has a port
//! here opens nothing.

use std::collections::BTreeSet;

use weft_contracts::{RouteEnvironment, RoutedService, RoutingTable, ServiceCallerPort};
use weft_ports::ServicePort;

use super::Callers;

/// A revision, as what it may reach is judged.
#[derive(Debug, Clone, Copy)]
pub(crate) struct App<'a> {
    pub(crate) project: &'a str,
    pub(crate) revision: &'a str,
    pub(crate) environment: RouteEnvironment,
}

impl App<'_> {
    /// The services `table` links it to: none in an environment this release does not know, as the router has it.
    pub(crate) fn linked<'t>(&self, table: &'t RoutingTable) -> Vec<&'t RoutedService> {
        let links = |service: &&RoutedService| {
            self.environment != RouteEnvironment::Unknown
                && service
                    .links
                    .iter()
                    .any(|to| to.project == self.project && to.environment == self.environment)
        };
        table.services.iter().flat_map(|routed| &routed.services).filter(links).collect()
    }

    fn has(&self, given: &ServiceCallerPort, service: &RoutedService) -> bool {
        given.revision == self.revision && given.project == self.project && given.service == service.id
    }
}

impl Callers {
    /// Gives `app` a port for each of `linked` it has none for, all listed for the router at once: never one of `taken`,
    /// given already, or that the router or anything else listens on. One it has is listed for its environment as it is
    /// now, which a promote changes.
    pub(crate) fn give_services(
        &self,
        app: App<'_>,
        linked: &[&RoutedService],
        taken: &BTreeSet<u16>,
    ) -> Result<(), String> {
        let mut given = self.given();
        let mut next = given.clone();
        for service in linked {
            if let Some(has) = next.services.iter_mut().find(|given| app.has(given, service)) {
                has.environment = app.environment;
                continue;
            }
            let port = self.pick(&next, taken)?;
            next.services.push(ServiceCallerPort {
                port,
                service: service.id.clone(),
                project: app.project.to_owned(),
                environment: app.environment,
                revision: app.revision.to_owned(),
            });
        }
        if next.services != given.services {
            self.list(&next)?;
            *given = next;
        }
        Ok(())
    }

    /// How a process of `app` reaches each of `linked`, on the ports `give` gives (as `give_services` does), once the
    /// router listens on them; and the names of those it does not listen for in time, which the process starts without.
    ///
    /// As with a caller port, one that something else took first is given up once for another, unless a process of the
    /// revision `runs`, or more than `own` commands of it do or are about to: they go on sending to it. `own` is 1 for a
    /// command, which is counted by then, and 0 for an app.
    pub(crate) fn services(
        &self,
        app: App<'_>,
        linked: &[&RoutedService],
        give: impl Fn() -> Result<(), String>,
        runs: impl Fn() -> bool,
        own: usize,
    ) -> Result<(Vec<ServicePort>, Vec<String>), String> {
        if linked.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        give()?;
        if !self.router_listens_for(app, linked) {
            let lost = self.lost(app, linked);
            if !lost.is_empty() && self.give_up(app, &lost, runs, own)? {
                give()?;
                self.router_listens_for(app, linked);
            }
        }
        let holds = self.router_holds().services;
        let given = self.given_to(app, linked);
        let (mut reached, mut left_out) = (Vec::new(), Vec::new());
        for service in linked {
            match given.iter().find(|given| app.has(given, service)).filter(|given| holds.contains(given)) {
                Some(given) => reached.push(ServicePort { inside: service.port, on_server: given.port }),
                None => left_out.push(service.name.clone()),
            }
        }
        Ok((reached, left_out))
    }

    /// Counts a command of `revision` until the answer is dropped, which must be once nothing of it runs: until then no
    /// port of the revision's is taken back.
    pub(crate) fn count_command(&self, revision: &str) -> Counted<'_> {
        *self.given().commands.entry(revision.to_owned()).or_default() += 1;
        Counted { callers: self, revision: revision.to_owned() }
    }

    /// Lists each port for the environment `now` says its revision runs in, and takes back those it says `None` of,
    /// unless a command of the revision is counted.
    pub(crate) fn keep_services(
        &self,
        now: impl Fn(&ServiceCallerPort) -> Option<RouteEnvironment>,
    ) -> Result<(), String> {
        let mut given = self.given();
        let mut next = given.clone();
        next.services.retain_mut(|one| {
            let environment = now(one);
            one.environment = environment.unwrap_or(one.environment);
            environment.is_some() || given.commands.contains_key(&one.revision)
        });
        if next.services != given.services {
            self.list(&next)?;
            *given = next;
        }
        Ok(())
    }

    /// The ports `app` has for `linked`.
    fn given_to(&self, app: App<'_>, linked: &[&RoutedService]) -> Vec<ServiceCallerPort> {
        let its = |given: &&ServiceCallerPort| linked.iter().any(|service| app.has(given, service));
        self.given().services.iter().filter(its).cloned().collect()
    }

    /// Whether the router comes to say, within the wait, that it listens on every port `app` has for `linked`.
    fn router_listens_for(&self, app: App<'_>, linked: &[&RoutedService]) -> bool {
        self.router_says(|holds| {
            let given = self.given_to(app, linked);
            given.len() == linked.len() && given.iter().all(|given| holds.services.contains(given))
        })
    }

    /// Those of them something else has: the router does not say it holds them, and they are not free.
    fn lost(&self, app: App<'_>, linked: &[&RoutedService]) -> Vec<ServiceCallerPort> {
        let holds = self.router_holds().services;
        let mut given = self.given_to(app, linked);
        given.retain(|given| {
            !holds.iter().any(|held| held.port == given.port) && !crate::app_ports::free(given.port)
        });
        given
    }

    /// Gives `lost` up, unless something still sends there. Asked in the step that takes them from the list: what of the
    /// revision starts after it is given others.
    fn give_up(
        &self,
        app: App<'_>,
        lost: &[ServiceCallerPort],
        runs: impl Fn() -> bool,
        own: usize,
    ) -> Result<bool, String> {
        let mut given = self.given();
        if given.commands.get(app.revision).is_some_and(|commands| *commands > own) || runs() {
            return Ok(false);
        }
        let mut next = given.clone();
        next.services.retain(|given| !lost.contains(given));
        self.list(&next)?;
        *given = next;
        Ok(true)
    }
}

/// A command counted as its revision's (`Callers::count_command`).
pub(crate) struct Counted<'a> {
    callers: &'a Callers,
    revision: String,
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        let mut given = self.callers.given();
        if let Some(commands) = given.commands.get_mut(&self.revision) {
            *commands = commands.saturating_sub(1);
        }
        given.commands.retain(|_, commands| *commands > 0);
    }
}

#[cfg(test)]
#[path = "service_ports_tests.rs"]
mod tests;
