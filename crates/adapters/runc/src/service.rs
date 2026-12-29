//! The runtime service (decision 0132): the agent's runc runtime run as root, for an agent that is not, so that its
//! apps can be snapshotted with CRIU, which needs root, and held to their limits under `/weft` as a root agent's are.
//! It answers on a unix socket only the agent's own user, and gives a container only what that user may already
//! read: a build and its toolchain, or a service's own folders, checked and pinned (`service_pins`). What it runs as
//! root is its own: runc, the bundles it writes, and the snapshots it keeps in its own folder, which the agent never
//! names.
//!
//! The containers outlive the service, as they outlive the agent: a service started again takes them over.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufReader;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockWriteGuard};
use std::time::Duration;

use weft_ports::{ProcessSpec, Runtime, RuntimeError};

use crate::RuncRuntime;
use crate::service_pins::{Allowed, Pins, process_id};
use crate::service_wire::{self, Answer, Request, ServiceSpec, Spec, Status};
use crate::services;
use crate::sources::Pinned;

/// How long the service waits for a request once a connection is open.
const READ_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub struct RuntimeService {
    runtime: RuncRuntime,
    allowed: Allowed,
    pins: Pins,
    /// Where it keeps its snapshots: root's alone.
    snapshots: PathBuf,
    /// One call at a time for each process: what a start pins, a stop must not take away halfway.
    busy: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
    /// Held to read by every call from its request to its answer, but a command in a service, which may take hours, and
    /// to write by [`RuntimeService::quiet`].
    calls: RwLock<()>,
}

impl RuntimeService {
    /// The service for the agent whose data folder is `data` (its user is the folder's owner), keeping what it
    /// makes in `home` and its containers' cgroups under `cgroups` (`/weft`). Fails when runc cannot run a
    /// container here, or the agent is root, which needs no service.
    pub fn new(home: &Path, cgroups: &str, data: &Path) -> Result<Self, String> {
        let owner =
            std::fs::metadata(data).map_err(|e| format!("cannot read {}: {e}", data.display()))?.uid();
        if owner == 0 {
            return Err(format!(
                "{} is root's: an agent that runs as root needs no runtime service",
                data.display()
            ));
        }
        Self::serving(home, cgroups, Allowed { data: data.to_path_buf(), uid: owner })
    }

    pub(crate) fn serving(home: &Path, cgroups: &str, allowed: Allowed) -> Result<Self, String> {
        let own = |dir: &Path| {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        };
        for dir in [home.to_path_buf(), home.join("pins"), home.join("snapshots")] {
            own(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        // Before taking over apps: Ubuntu 24.04's pasta may still be the archive's; upgrade it here so an agent
        // rollout that restarts this service fixes keep-alives without a hand reinstall (decision 0202). The package
        // is replaced without killing live pasta; take_over (inside new) restarts each container whose binary was
        // replaced, so nothing is left unreachable (decision 0207).
        let _upgraded = crate::network::ensure_keeps_tcp_alive()?;
        let runtime = RuncRuntime::new(home.join("containers"), cgroups).map_err(|e| e.to_string())?;
        runtime.check()?;
        let service = Self {
            runtime,
            allowed,
            pins: Pins { dir: home.join("pins") },
            snapshots: home.join("snapshots"),
            busy: Mutex::default(),
            calls: RwLock::default(),
        };
        // A service stopped halfway through a start leaves pins no container uses, or that one of a team's service no
        // longer does.
        let known: BTreeSet<String> = service.runtime.known().clone();
        for id in service.pins.held() {
            if !known.contains(&id) {
                service.pins.unmount(&id);
            } else if services::is_one(&service.runtime.bundle(&id)) {
                service.pins.let_go(&id);
            }
        }
        Ok(service)
    }

    /// Whether its containers are held to their limits, and whether it can snapshot them: said once as it starts.
    pub fn abilities(&self) -> (Result<(), String>, Result<(), String>) {
        (self.runtime.limits(), self.runtime.snapshots())
    }

    /// Answers on `socket`, made afresh and the agent's user's alone, one thread per connection, for as long as the
    /// process runs.
    pub fn serve(self: Arc<Self>, socket: &Path) -> Result<(), String> {
        let shown = socket.display();
        drop(std::fs::remove_file(socket));
        let listener = UnixListener::bind(socket).map_err(|e| format!("cannot listen on {shown}: {e}"))?;
        std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))
            .and_then(|()| std::os::unix::fs::chown(socket, Some(self.allowed.uid), None))
            .map_err(|e| format!("cannot hand {shown} to the agent's user: {e}"))?;
        let answer: weft_os::Answer = Arc::new(move |stream| self.answer(stream));
        weft_os::answer_each(&listener, &|| true, &answer, &|mut stream, why| {
            drop(service_wire::send(&mut stream, &Answer::Failed(why)));
        });
        Ok(())
    }

    /// Reads one request from `stream` and answers it, if it comes from the agent's user.
    pub(crate) fn answer(&self, stream: &UnixStream) {
        let asker = rustix::net::sockopt::socket_peercred(stream).map(|said| said.uid.as_raw());
        let answer = if asker.ok() == Some(self.allowed.uid) {
            let request = stream
                .set_read_timeout(Some(READ_WAIT))
                .and_then(|()| service_wire::receive(BufReader::new(stream)));
            match request {
                Ok(request) => {
                    let call = (!matches!(request, Request::RunIn { .. }))
                        .then(|| self.calls.read().unwrap_or_else(PoisonError::into_inner));
                    let answer = self.handle(request);
                    drop(service_wire::send(&mut &*stream, &answer));
                    drop(call);
                    return;
                }
                Err(e) => Answer::Failed(format!("cannot read the request: {e}")),
            }
        } else {
            // What was sent is read, and nothing done with it, before the refusal: one sent with it unread would close
            // the connection under an asker still writing it, who would see a broken pipe in place of why.
            drop(
                stream
                    .set_read_timeout(Some(READ_WAIT))
                    .and_then(|()| service_wire::receive::<serde::de::IgnoredAny>(BufReader::new(stream))),
            );
            Answer::Failed("the runtime service answers only the agent's user".to_owned())
        };
        drop(service_wire::send(&mut &*stream, &answer));
    }

    /// Waits for every call under way to be answered, and holds back any new one for as long as what it returns is
    /// held: for a service about to exit, so that no container is left half started or a snapshot half taken. Not for a
    /// command in a service: the next runtime service stops what is left of it as it starts.
    pub fn quiet(&self) -> RwLockWriteGuard<'_, ()> {
        self.calls.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// One call of the `Runtime` port, every process id checked before anything is done with it.
    pub(crate) fn handle(&self, request: Request) -> Answer {
        match request {
            Request::Processes => match self.runtime.processes() {
                Ok(all) => {
                    Answer::Processes(all.into_iter().map(|(id, status)| (id, Status::of(status))).collect())
                }
                Err(why) => Answer::Failed(why.to_string()),
            },
            Request::Snapshots => done(self.runtime.snapshots()),
            Request::RunsServices => done(self.runtime.runs_services()),
            Request::StartService(spec) => self.in_turn(&spec.id.clone(), || self.start_service(spec)),
            Request::Start(spec) => self.in_turn(&spec.id.clone(), || self.start(spec)),
            Request::Restore(spec) => self.in_turn(&spec.id.clone(), || self.restore(spec)),
            Request::Stop(id) => self.in_turn(&id, || self.stop(&id)),
            Request::Checkpoint(id) => self.in_turn(&id, || self.checkpoint(&id)),
            Request::ForgetSnapshot(id) => self.in_turn(&id, || self.forget(&id)),
            Request::Limit { id, limits } => {
                self.in_turn(&id, || reason(self.runtime.limit(&id, limits.app())))
            }
            Request::OutputTail(id) => known(&id, || Answer::Text(self.runtime.output_tail(&id))),
            Request::ReadOutput { id, from } => known(&id, || {
                let (text, next) = self.runtime.read_output(&id, from);
                Answer::Output { text, next }
            }),
            Request::OutputBytes(id) => known(&id, || Answer::OutputBytes(self.runtime.output_bytes(&id))),
            Request::Usage(id) => known(&id, || service_wire::usage(self.runtime.usage(&id))),
            Request::MemoryStops(id) => {
                known(&id, || service_wire::memory_stops(self.runtime.memory_stops(&id)))
            }
            Request::HeldTo(id) => known(&id, || service_wire::held_to(self.runtime.held_to(&id))),
            Request::Pids(id) => known(&id, || Answer::Pids(self.runtime.pids(&id))),
            Request::Listening(id) => known(&id, || Answer::Listening(self.runtime.listening(&id))),
            // Not in its service's turn: a stop, or the command of an agent that started again, is never kept waiting.
            Request::RunIn { id, words, limit_ms } => known(&id, || {
                let ran = self.runtime.run_in(&id, &words, Duration::from_millis(limit_ms));
                reason(ran).map_or_else(Answer::Failed, service_wire::ran)
            }),
        }
    }

    fn start(&self, spec: Spec) -> Result<(), String> {
        let sources = self.pins.mount(&spec.id, self.allowed.open(&spec)?)?;
        self.start_from(Pinned::App(sources), &spec.process())
    }

    /// The same for a service of a team's (decision 2051). It runs as the owner of its data folder, which `open_service`
    /// found to be the agent's user and nobody can give to root meanwhile.
    fn start_service(&self, spec: ServiceSpec) -> Result<(), String> {
        let sources = self.pins.mount_service(&spec.id, &self.allowed.open_service(&spec)?)?;
        self.start_from(Pinned::Service(sources), &spec.process())
    }

    fn start_from(&self, pinned: Pinned, process: &ProcessSpec) -> Result<(), String> {
        self.forget(&process.id)?;
        self.runtime.pin(&process.id, pinned);
        let started = reason(self.runtime.start(process));
        if started.is_err() {
            self.unpin(&process.id);
        } else if process.service.is_some() {
            // Its container has mounts of its own by now. Those it was made from are on folders in the agent's own, which
            // the agent could not remove for as long as they stayed: not for another image, nor for a deleted service.
            self.pins.let_go(&process.id);
        }
        started
    }

    fn stop(&self, id: &str) -> Result<(), String> {
        let stopped = reason(self.runtime.stop(id));
        self.unpin(id);
        stopped
    }

    /// Saves the process in a snapshot of the service's own, whatever the agent names, for `restore` to take up.
    fn checkpoint(&self, id: &str) -> Result<(), String> {
        let saved = reason(self.runtime.checkpoint(id, &self.snapshots.join(id)));
        match saved {
            Ok(()) => self.unpin(id),
            Err(_) => drop(self.forget(id)),
        }
        saved
    }

    /// Runs the process again from its snapshot, which goes once it has. One that cannot be restored is kept, for
    /// the agent to forget or to try as another process.
    fn restore(&self, spec: Spec) -> Result<(), String> {
        let sources = self.pins.mount(&spec.id, self.allowed.open(&spec)?)?;
        self.runtime.pin(&spec.id, Pinned::App(sources));
        let id = spec.id.clone();
        let restored = reason(self.runtime.restore(&spec.process(), &self.snapshots.join(&id)));
        match restored {
            Ok(()) => self.forget(&id)?,
            Err(_) => self.unpin(&id),
        }
        restored
    }

    fn forget(&self, id: &str) -> Result<(), String> {
        reason(self.runtime.forget_snapshot(id))?;
        weft_folders::remove(&self.snapshots.join(id)).map_err(|e| format!("cannot remove its snapshot: {e}"))
    }

    fn unpin(&self, id: &str) {
        self.runtime.unpin(id);
        self.pins.unmount(id);
    }

    /// Runs `call` once `id` is checked, and once no other call for it runs.
    fn in_turn(&self, id: &str, call: impl FnOnce() -> Result<(), String>) -> Answer {
        if let Err(why) = process_id(id) {
            return Answer::Failed(why);
        }
        let turn = Arc::clone(self.busy().entry(id.to_owned()).or_default());
        let held = turn.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = done(call());
        drop(held);
        let mut busy = self.busy();
        // No one else holds it but the map and this call: no one waits for it.
        if Arc::strong_count(&turn) == 2 {
            busy.remove(id);
        }
        answer
    }

    fn busy(&self) -> MutexGuard<'_, BTreeMap<String, Arc<Mutex<()>>>> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Answers `read` for a process id, and refuses anything else.
fn known(id: &str, read: impl FnOnce() -> Answer) -> Answer {
    match process_id(id) {
        Ok(()) => read(),
        Err(why) => Answer::Failed(why),
    }
}

fn done(result: Result<(), String>) -> Answer {
    result.map_or_else(Answer::Failed, |()| Answer::Done)
}

/// Why a call failed: the agent's side says which call it was.
fn reason<T>(result: Result<T, RuntimeError>) -> Result<T, String> {
    result.map_err(|e| match e {
        RuntimeError::Start { reason, .. }
        | RuntimeError::Stop { reason, .. }
        | RuntimeError::Limit { reason, .. }
        | RuntimeError::Snapshot { reason, .. }
        | RuntimeError::Restore { reason, .. }
        | RuntimeError::RunIn { reason, .. }
        | RuntimeError::List { reason } => reason,
    })
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
