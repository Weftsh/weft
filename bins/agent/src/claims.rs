//! The ports that are some app's (`specs/tla/AppTurns.tla`). A port is picked and claimed in one step, by a start until
//! the agent has the app listening there, by a wake before its snapshot's record goes and by a freeze until its record is
//! there: at every moment one of these, the apps that listen, the records and the table the router reads names it.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use weft_contracts::RoutedService;
use weft_ports::ProcessStatus;

use super::Apps;
use super::caller_ports::service_ports::App;

/// The ports in the hands of a turn under way.
#[derive(Debug, Default)]
pub(super) struct Claims(Mutex<Vec<u16>>);

/// One of them, until it is dropped.
#[derive(Debug)]
pub(super) struct Claim<'a> {
    claims: &'a Claims,
    port: u16,
}

impl Claims {
    fn held(&self) -> MutexGuard<'_, Vec<u16>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Claims `port`, which its app has already.
    pub(super) fn keep(&self, port: u16) -> Claim<'_> {
        self.held().push(port);
        Claim { claims: self, port }
    }
}

impl Claim<'_> {
    pub(super) fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut held = self.claims.held();
        if let Some(at) = held.iter().position(|port| *port == self.port) {
            held.swap_remove(at);
        }
    }
}

impl Apps {
    /// Picks a port for an app to listen on, none of `refused`, and claims it.
    pub(super) fn claim_port(&self, refused: &BTreeSet<u16>) -> Result<Claim<'_>, String> {
        let mut held = self.claims.held();
        let mut taken = self.taken_beside(&held);
        taken.extend(refused);
        let port = crate::app_ports::pick(&taken)?;
        held.push(port);
        Ok(Claim { claims: &self.claims, port })
    }

    /// The port `revision`'s calls reach the router on, given now if it has none: no app is given one meanwhile.
    pub(super) fn give_caller_port(&self, revision: &str) -> Result<u16, String> {
        let held = self.claims.held();
        self.callers.give(revision, &self.taken_beside(&held))
    }

    /// Gives `app` the port it reaches each of `linked` on, where it has none: no app is given one meanwhile.
    pub(super) fn give_service_ports(&self, app: App<'_>, linked: &[&RoutedService]) -> Result<(), String> {
        let held = self.claims.held();
        self.callers.give_services(app, linked, &self.taken_beside(&held))
    }

    /// The port service `id` has on this server, given now if it has none. It gets another only when a program listens on
    /// its own while it does not run; where the runtime cannot say, it may. One that ended is stopped first
    /// (`Runtime::stop`): what joined its network to the server's may hold its port until then.
    #[cfg_attr(not(test), expect(dead_code, reason = "asked by what runs a service, #2066"))]
    pub(crate) fn service_port(&self, id: &str) -> Result<u16, String> {
        let may_run = || match self.runtime.processes() {
            Ok(listed) => listed.iter().any(|(of, is)| of == id && *is == ProcessStatus::Running),
            Err(_) => true,
        };
        let lost = self.services.of(id).filter(|port| !crate::app_ports::free(*port) && !may_run());
        let held = self.claims.held();
        self.services.give(id, &self.taken_beside(&held), lost)
    }

    /// Every port an app listens on or is about to, a frozen app will wake on, a revision's calls or
    /// its services reach the router on, a service has, or the router still sends an app's visitors to.
    #[cfg(test)]
    pub(super) fn ports_in_use(&self) -> BTreeSet<u16> {
        self.taken_beside(&self.claims.held())
    }

    fn taken_beside(&self, held: &[u16]) -> BTreeSet<u16> {
        let mut taken: BTreeSet<u16> = held.iter().copied().collect();
        taken.extend(self.listening().values().map(|(_, port)| *port));
        taken.extend(self.snapshots.ports());
        taken.extend(self.callers.ports());
        taken.extend(self.services.all());
        taken.extend(&self.table().ports);
        taken
    }
}

#[cfg(test)]
#[path = "claims_tests.rs"]
mod tests;
