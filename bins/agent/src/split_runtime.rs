//! Apps on two runtimes (decision 0132): the root runtime service for every process it can hold, so that it can be
//! snapshotted, and the agent's own for the rest, an image app's (decision 0077). A process stays on the runtime that
//! runs it until it is stopped or exits: an app the agent's own runtime ran before the service was there keeps
//! running there, and only one started afresh goes to the service. Every stop asks both, so a process runs on one at
//! most whatever either says of it.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_adapter_runc::ServiceRuntime;
use weft_domain::AppLimits;
use weft_ports::{
    CommandOutcome, HeldTo, MemoryStops, ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage,
};

use crate::config::{Config, RuntimeChoice};

type Held = Box<dyn Runtime + Send + Sync>;

/// How long the agent waits for a runtime service starting beside it (covers a pasta package upgrade on
/// weft-runtime start, decision 0207).
const SERVICE_WAIT: Duration = crate::runtimes::PASTA_WAIT;

/// What apps run in: `own`, the runtime the agent picked, or the runtime service its unit names
/// (`WEFT_RUNTIME_SOCKET`) beside it, where apps run in containers. The agent says which. Under
/// `WEFT_RUNTIME=containers` a service that never answers stops the agent; otherwise its own runtime runs every app.
pub(crate) fn split(config: &Config, own: Held) -> std::io::Result<Held> {
    let Some(socket) = &config.runtime_socket else { return Ok(own) };
    if !matches!(config.runtime, RuntimeChoice::Either | RuntimeChoice::Containers) {
        tracing::warn!(
            socket = %socket.display(),
            "the runtime service is not used: WEFT_RUNTIME is not containers"
        );
        return Ok(own);
    }
    let started = Instant::now();
    let service = loop {
        match ServiceRuntime::connect(socket) {
            Ok(service) => break service,
            Err(_) if started.elapsed() < SERVICE_WAIT => std::thread::sleep(Duration::from_millis(250)),
            Err(error) if config.runtime == RuntimeChoice::Either => {
                go_without_service(socket, &error)?;
                return Ok(own);
            }
            Err(error) => {
                let why = format!(
                    "WEFT_RUNTIME=containers: the runtime service at {} does not answer: {error}",
                    socket.display()
                );
                return Err(std::io::Error::new(error.kind(), why));
            }
        }
    };
    tracing::info!(
        socket = %socket.display(),
        "apps run in the runtime service, and apps from an image in the agent's own"
    );
    Ok(Box::new(SplitRuntime::new(Box::new(service), own)))
}

/// Says that apps run in the agent's own runtime, as the service at `socket` does not answer: refused where it holds
/// containers already (decision 0207).
fn go_without_service(socket: &Path, error: &std::io::Error) -> std::io::Result<()> {
    if crate::runtimes::held_containers(Path::new("/var/lib/weft-runtime/containers"))
        || std::env::var_os("WEFT_RUNTIME_HOME")
            .is_some_and(|home| crate::runtimes::held_containers(&Path::new(&home).join("containers")))
    {
        return Err(std::io::Error::other(format!(
            "refusing to run without the runtime service at {}: this server already has containers \
             there, and falling back would leave them orphaned or run Dockerfile images on the host \
             (decision 0207): {error}",
            socket.display()
        )));
    }
    tracing::warn!(
        socket = %socket.display(),
        %error,
        "apps run in the agent's own runtime: the runtime service does not answer"
    );
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Service,
    Own,
}

pub(crate) struct SplitRuntime {
    service: Held,
    own: Held,
    /// Which of the two runs each process it has seen.
    sides: Mutex<BTreeMap<String, Side>>,
}

impl SplitRuntime {
    pub(crate) fn new(service: Held, own: Held) -> Self {
        let split = Self { service, own, sides: Mutex::default() };
        drop(split.processes());
        split
    }

    fn sides(&self) -> MutexGuard<'_, BTreeMap<String, Side>> {
        self.sides.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn on(&self, side: Side) -> &dyn Runtime {
        match side {
            Side::Service => &*self.service,
            Side::Own => &*self.own,
        }
    }

    /// The runtime that runs `id`: the service, for one neither has said it runs.
    fn of(&self, id: &str) -> &dyn Runtime {
        let side = self.sides().get(id).copied();
        self.on(side.unwrap_or(Side::Service))
    }

    /// Where a process goes when it starts afresh: the service, unless it is an image's, which the service does not
    /// run.
    fn wanted(spec: &ProcessSpec) -> Side {
        if spec.image.is_some() { Side::Own } else { Side::Service }
    }

    /// Runs `call` for `spec` on the runtime it belongs on, once whatever runs it elsewhere has stopped: one running
    /// on the other is left as it is, as a runtime leaves one already running, and one that exited there is stopped.
    fn place(
        &self,
        spec: &ProcessSpec,
        call: impl FnOnce(&dyn Runtime) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        let mut side = Self::wanted(spec);
        let was = self.sides().get(&spec.id).copied();
        if let Some(other) = was.filter(|was| *was != side) {
            let running = self
                .on(other)
                .processes()?
                .into_iter()
                .any(|(id, status)| id == spec.id && status == ProcessStatus::Running);
            if running {
                side = other;
            } else {
                self.on(other).stop(&spec.id)?;
            }
        }
        let placed = call(self.on(side));
        if placed.is_ok() {
            self.sides().insert(spec.id.clone(), side);
        }
        placed
    }
}

impl Runtime for SplitRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        self.place(spec, |runtime| runtime.start(spec))
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        let own = self.own.stop(id);
        let service = self.service.stop(id);
        self.sides().remove(id);
        own.and(service)
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        self.of(id).limit(id, limits)
    }

    /// Both runtimes' processes, sorted by id, each noted as the one that runs it; an error when either cannot tell
    /// of its own, which the other's say nothing of.
    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        let own = self.own.processes()?;
        let service = self.service.processes()?;
        let mut sides = self.sides();
        let mut all = BTreeMap::new();
        for (side, processes) in [(Side::Own, own), (Side::Service, service)] {
            for (id, status) in processes {
                sides.insert(id.clone(), side);
                all.insert(id, status);
            }
        }
        Ok(all.into_iter().collect())
    }

    fn output_tail(&self, id: &str) -> String {
        self.of(id).output_tail(id)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        self.of(id).read_output(id, from)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        self.of(id).output_bytes(id)
    }

    fn hand_over(&self) {
        self.own.hand_over();
        self.service.hand_over();
    }

    fn usage(&self, id: &str) -> Option<Usage> {
        self.of(id).usage(id)
    }

    fn memory_stops(&self, id: &str) -> Option<MemoryStops> {
        self.of(id).memory_stops(id)
    }

    fn held_to(&self, id: &str) -> Option<HeldTo> {
        self.of(id).held_to(id)
    }

    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        self.of(id).pids(id)
    }

    fn listening(&self, id: &str) -> Option<bool> {
        self.of(id).listening(id)
    }

    /// Where either side does: each gives the calls of the apps it runs.
    fn takes_calls(&self) -> bool {
        self.service.takes_calls() || self.own.takes_calls()
    }

    /// The runtime service's, asked each time: a team's service goes nowhere else (`wanted`).
    fn runs_services(&self) -> Result<(), String> {
        self.service.runs_services()
    }

    /// The service's: it holds every process a freeze snapshots.
    fn snapshots(&self) -> Result<(), String> {
        self.service.snapshots()
    }

    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        let saved = self.of(id).checkpoint(id, image);
        if saved.is_ok() {
            self.sides().remove(id);
        }
        saved
    }

    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        self.place(spec, |runtime| runtime.restore(spec, image))
    }

    fn forget_snapshot(&self, id: &str) -> Result<(), RuntimeError> {
        let own = self.own.forget_snapshot(id);
        let service = self.service.forget_snapshot(id);
        own.and(service)
    }

    fn run_in(&self, id: &str, words: &[String], limit: Duration) -> Result<CommandOutcome, RuntimeError> {
        self.of(id).run_in(id, words, limit)
    }
}

#[cfg(test)]
#[path = "split_runtime_tests.rs"]
mod tests;
