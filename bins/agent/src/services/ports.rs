//! The port each service has on this server's loopback (`specs/tla/ServicePorts.tla`). It keeps one for as long as it is
//! there, also while it is stopped, in `service-ports-given.json`; no app, caller or other service is given it meanwhile.
//! `service-ports.json` names those that listen, for the router, and no other.
//!
//! What an earlier agent named there stays while it runs, though nobody has told this agent of the service yet: the
//! house-keeping looks at each such one (`settle`) until something is said of it here, and then no more, since what it
//! listed may be older than what was said.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use weft_contracts::{SERVICE_PORTS_FILE, ServicePorts};
use weft_domain::ServiceId;
use weft_ports::ProcessStatus;

/// Every service's port, listening or not, for this agent and the next.
const GIVEN_FILE: &str = "service-ports-given.json";

pub(crate) struct Ports {
    data_dir: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    given: BTreeMap<String, u16>,
    /// Those the router is to know of.
    named: BTreeSet<String>,
    /// Those of them an earlier agent named, and nothing was said of since.
    found: BTreeSet<String>,
    /// What the router's file says; `None` when it cannot be read, and is to be written afresh.
    told: Option<BTreeMap<String, u16>>,
}

impl State {
    fn take_out(&mut self, id: &str) {
        self.named.remove(id);
        self.found.remove(id);
    }
}

impl Ports {
    /// The ports as the agent before this one left them.
    pub(crate) fn load(data_dir: &Path) -> Self {
        let told = read(data_dir, SERVICE_PORTS_FILE);
        let named = of_services(told.clone().unwrap_or_default());
        let found: BTreeSet<String> = named.keys().cloned().collect();
        // One that listens has its port, whatever became of the file that says so.
        let mut given = named;
        given.extend(of_services(read(data_dir, GIVEN_FILE).unwrap_or_default()));
        let state = State { given, named: found.clone(), found, told };
        Self { data_dir: data_dir.to_path_buf(), state: Mutex::new(state) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every port a service has, which nothing else may be given.
    pub(crate) fn all(&self) -> BTreeSet<u16> {
        self.state().given.values().copied().collect()
    }

    pub(crate) fn of(&self, id: &str) -> Option<u16> {
        self.state().given.get(id).copied()
    }

    /// The port of service `id`, given now if it has none or the one it has is `lost` to another program: none of
    /// `taken`, and no other service's. Its caller holds the claims, so nothing else is given it meanwhile.
    pub(crate) fn give(&self, id: &str, taken: &BTreeSet<u16>, lost: Option<u16>) -> Result<u16, String> {
        ServiceId::parse(id).map_err(|e| e.to_string())?;
        let mut state = self.state();
        if let Some(port) = state.given.get(id).filter(|port| Some(**port) != lost) {
            return Ok(*port);
        }
        // The router is not sent to the old one, which is another program's now.
        state.take_out(id);
        self.tell(&mut state)?;
        let mut avoid = taken.clone();
        avoid.extend(state.given.values());
        let port = crate::app_ports::pick(&avoid)?;
        self.keep(&mut state, |given| given.insert(id.to_owned(), port))?;
        Ok(port)
    }

    /// Takes out of the router's file each service an earlier agent named there that is not running in `listed`. What was
    /// said of a service since this agent started stands. Writes what could not be written before, too.
    pub(crate) fn settle(&self, listed: &[(String, ProcessStatus)]) -> Result<(), String> {
        let mut state = self.state();
        let runs = |id: &str| listed.iter().any(|(of, is)| of == id && *is == ProcessStatus::Running);
        let ended: Vec<String> = state.found.iter().filter(|id| !runs(id)).cloned().collect();
        ended.iter().for_each(|id| state.take_out(id));
        self.tell(&mut state)
    }

    /// Writes the ports given after `change`, which counts only once it is written.
    fn keep<T>(
        &self,
        state: &mut State,
        change: impl FnOnce(&mut BTreeMap<String, u16>) -> T,
    ) -> Result<(), String> {
        let mut given = state.given.clone();
        change(&mut given);
        write(&self.data_dir, GIVEN_FILE, &given)?;
        state.given = given;
        Ok(())
    }

    /// Writes the router's file, when it is to say something else than it does.
    fn tell(&self, state: &mut State) -> Result<(), String> {
        let mut ports = state.given.clone();
        ports.retain(|id, _| state.named.contains(id));
        if state.told.as_ref() != Some(&ports) {
            write(&self.data_dir, SERVICE_PORTS_FILE, &ports)?;
            state.told = Some(ports);
        }
        Ok(())
    }
}

/// What a service's own thread says of it.
impl Ports {
    /// It listens: the router's file names its port from now on.
    pub(crate) fn listens(&self, id: &str) -> Result<(), String> {
        let mut state = self.state();
        if !state.given.contains_key(id) {
            return Err(format!("`{id}` has no port here to listen on"));
        }
        state.found.remove(id);
        state.named.insert(id.to_owned());
        self.tell(&mut state)
    }

    /// It does not run, or listens no more. Its port stays its own.
    pub(crate) fn ended(&self, id: &str) -> Result<(), String> {
        let mut state = self.state();
        state.take_out(id);
        self.tell(&mut state)
    }

    /// It was removed from this server, and runs no more: its port is anyone's.
    #[cfg_attr(not(test), expect(dead_code, reason = "said by what removes a service, #2067"))]
    pub(crate) fn removed(&self, id: &str) -> Result<(), String> {
        let mut state = self.state();
        state.take_out(id);
        self.tell(&mut state)?;
        if state.given.contains_key(id) { self.keep(&mut state, |given| given.remove(id)) } else { Ok(()) }
    }
}

fn of_services(mut ports: BTreeMap<String, u16>) -> BTreeMap<String, u16> {
    ports.retain(|id, _| ServiceId::parse(id).is_ok());
    ports
}

/// The ports in `file`: none where there is no such file, and `None` where it cannot be read.
fn read(data_dir: &Path, file: &str) -> Option<BTreeMap<String, u16>> {
    let read = match std::fs::read(data_dir.join(file)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(BTreeMap::new()),
        read => read.and_then(|json| Ok(serde_json::from_slice::<ServicePorts>(&json)?)),
    };
    read.inspect_err(|reason| tracing::warn!(%reason, file, "the services' ports cannot be read"))
        .ok()
        .map(|read| read.ports)
}

/// Writes `ports` to `file` whole, so nobody reads half of it.
fn write(data_dir: &Path, file: &str, ports: &BTreeMap<String, u16>) -> Result<(), String> {
    let temp = data_dir.join(format!(".{file}.tmp"));
    let written = serde_json::to_vec(&ServicePorts { ports: ports.clone() })
        .map_err(std::io::Error::other)
        .and_then(|json| std::fs::write(&temp, json))
        .and_then(|()| std::fs::rename(&temp, data_dir.join(file)));
    written.map_err(|e| format!("cannot write {file}: {e}"))
}

#[cfg(test)]
#[path = "ports_tests.rs"]
mod tests;
