//! A web process that is not running is left out of what the router is sent (`upstreams.json`): one that exited, or
//! one the agent before this one remembered but which went while no agent ran (a restart of the server or of its
//! runtime). The router then holds its requests until it listens again, where it had sent them to a port nothing
//! listened on and answered 502. It stays remembered, so a process the runtime could not list for a moment is sent
//! again, on the port it has, as soon as it is listed running.
//!
//! Until the agent has a runtime to ask, which takes it half a second of checks, or seconds more for a runtime service
//! still starting after the server booted, it leaves out each address nothing answers on
//! (`leave_out_the_unanswered`): after a reboot, every one.

use std::collections::BTreeSet;
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, PoisonError};
use std::time::Duration;

use weft_contracts::Upstreams;
use weft_ports::ProcessStatus;

use super::turns::Look;
use super::{Apps, is_service};

/// How long an address on this server may take to take a connection before it counts as answering nothing.
const ANSWERS_WITHIN: Duration = Duration::from_millis(200);

/// The first thing an agent does: of what the agent before it sent the router, leaves out each address that refuses
/// a connection, keeping the generation it had (this agent's own first write comes after it).
pub(crate) fn leave_out_the_unanswered(data_dir: &Path) -> Result<(), String> {
    let Ok(bytes) = std::fs::read(data_dir.join("upstreams.json")) else { return Ok(()) };
    let mut upstreams: Upstreams =
        serde_json::from_slice(&bytes).map_err(|e| format!("cannot read upstreams.json: {e}"))?;
    let before: usize = upstreams.upstreams.values().map(Vec::len).sum();
    for addresses in upstreams.upstreams.values_mut() {
        addresses.retain(|address| answers(address));
    }
    upstreams.upstreams.retain(|_, addresses| !addresses.is_empty());
    let after: usize = upstreams.upstreams.values().map(Vec::len).sum();
    if after == before {
        return Ok(());
    }
    tracing::warn!(
        unanswered = before - after,
        sent = before,
        "apps' addresses the router was sent answer nothing: it holds their requests"
    );
    send(data_dir, &upstreams)
}

fn answers(address: &str) -> bool {
    address.parse::<SocketAddr>().is_ok_and(|at| TcpStream::connect_timeout(&at, ANSWERS_WITHIN).is_ok())
}

/// Writes what the router is sent, atomically, so it never reads half a file.
pub(super) fn send(data_dir: &Path, upstreams: &Upstreams) -> Result<(), String> {
    let written = serde_json::to_vec_pretty(upstreams).map_err(std::io::Error::other).and_then(|json| {
        std::fs::create_dir_all(data_dir)?;
        let temp = data_dir.join(".upstreams.json.tmp");
        std::fs::write(&temp, json)?;
        std::fs::rename(&temp, data_dir.join("upstreams.json"))
    });
    written.map_err(|e| format!("cannot write upstreams.json: {e}"))
}

impl Apps {
    /// Every process of an app the runtime has, or `None` when it cannot tell (`listed_with_services`). What goes over
    /// the apps goes over these, so a service that runs beside them is never stopped or counted as one.
    pub(super) fn listed(&self) -> Option<Vec<(String, ProcessStatus)>> {
        self.listed_with_services().map(of_apps)
    }

    /// Every process the runtime has, or `None` when it cannot tell, said once until it can again. One failed listing
    /// (a server short of memory for a moment, a runtime service starting again) once read as every app gone: each was
    /// taken out of service, stopped and started again on another port, all at once.
    pub(super) fn listed_with_services(&self) -> Option<Vec<(String, ProcessStatus)>> {
        let listed = self.runtime.processes();
        let before = self.unlisted.swap(listed.is_err(), Ordering::Relaxed);
        match &listed {
            Err(reason) if !before => {
                tracing::warn!(%reason, "every app is left as it is until the runtime says what runs");
            }
            Ok(_) if before => tracing::info!("the runtime says what runs here again"),
            _ => {}
        }
        listed.ok()
    }

    pub(super) fn down(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.down.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Leaves out each remembered web process `actual` does not list as running, and sends again each that runs
    /// again, but for those `look` leaves as they are; whether what is sent changed.
    pub(super) fn follow_running(&self, actual: &[(String, ProcessStatus)], look: &Look<'_>) -> bool {
        let running: BTreeSet<&str> = actual
            .iter()
            .filter(|(_, status)| matches!(status, ProcessStatus::Running))
            .map(|(id, _)| id.as_str())
            .collect();
        let mut down = self.down();
        let gone =
            |id: &&String| if look.leaves(id) { down.contains(*id) } else { !running.contains(id.as_str()) };
        let gone: BTreeSet<String> = self.listening().keys().filter(gone).cloned().collect();
        let changed = *down != gone;
        *down = gone;
        changed
    }

    /// Sends the router only what runs, before anything else this agent does: the agent before it may have
    /// remembered apps that went with it. Fails, leaving what the router was sent, when the runtime cannot tell.
    pub(crate) fn publish_what_runs(&self) -> Result<(), String> {
        let look = self.turns.look();
        self.follow_running(&of_apps(self.runtime.processes().map_err(|e| e.to_string())?), &look);
        self.write_upstreams().map(|_| ())
    }
}

/// `listed` without the services'.
pub(super) fn of_apps(mut listed: Vec<(String, ProcessStatus)>) -> Vec<(String, ProcessStatus)> {
    listed.retain(|(id, _)| !is_service(id));
    listed
}

#[cfg(test)]
#[path = "down_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "unlisted_tests.rs"]
mod unlisted;
