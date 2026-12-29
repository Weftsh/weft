//! The agent's side of the runtime service (decision 0132): a `Runtime` whose every call is one request on the
//! service's socket. An image app (decision 0077) has no place in it, and stays with the agent's own runtime. The
//! service keeps the snapshots it takes where the agent cannot reach them, so the image a caller names is only
//! where the agent records that one is kept: a folder made there once the snapshot is taken.

use std::io::BufReader;
use std::net::Shutdown;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use weft_domain::AppLimits;
use weft_ports::{
    CommandOutcome, HeldTo, MemoryStops, ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage,
};

use crate::service_wire::{self, Answer, Limits, Request, ServiceSpec, Spec};
use crate::services;

/// How long a call may take: a snapshot of an app that holds a lot of memory takes a while. A command in a service has
/// its own limit besides.
const WAIT: Duration = Duration::from_secs(600);

/// How long a call waits for a service that is starting again (systemd starts it two seconds after it exits, as it
/// does when it moves to a new release) before it says the service does not answer.
const RESTARTING: Duration = Duration::from_secs(15);

/// Why no service runs where the runtime service cannot read a call for one: it moves to the agent's release by itself.
const EARLIER: &str =
    "the runtime service on this server is of an earlier release, which runs no services, such as databases";

#[derive(Debug)]
pub struct ServiceRuntime {
    socket: PathBuf,
    restarting: Duration,
    wait: Duration,
    /// The last call waited out `restarting` and the service never came back: calls fail at once until it answers.
    down: AtomicBool,
}

impl ServiceRuntime {
    /// The service answering on `socket`. Fails when it does not answer.
    pub fn connect(socket: impl Into<PathBuf>) -> std::io::Result<Self> {
        let runtime = Self::on(socket.into(), RESTARTING);
        match runtime.call(&Request::Processes)? {
            Answer::Processes(_) => Ok(runtime),
            Answer::Failed(why) => Err(std::io::Error::other(why)),
            other => Err(std::io::Error::other(unexpected(&other))),
        }
    }

    fn on(socket: PathBuf, restarting: Duration) -> Self {
        Self { socket, restarting, wait: WAIT, down: AtomicBool::new(false) }
    }

    fn call(&self, request: &Request) -> std::io::Result<Answer> {
        let mut stream = UnixStream::connect(&self.socket)?;
        let lasts = match request {
            Request::RunIn { limit_ms, .. } => Duration::from_millis(*limit_ms),
            _ => Duration::ZERO,
        };
        stream.set_read_timeout(Some(self.wait.saturating_add(lasts)))?;
        stream.set_write_timeout(Some(self.wait))?;
        service_wire::send(&mut stream, request)?;
        stream.shutdown(Shutdown::Write)?;
        service_wire::receive(BufReader::new(stream))
    }

    /// The service's answer to `request`, or why there is none. While nothing listens on its socket (the service is
    /// starting again, and nothing was sent), the call is made again until it answers or `restarting` has passed: an
    /// agent that took a restart for every app gone would start them all again.
    fn ask(&self, request: &Request) -> Result<Answer, String> {
        let started = Instant::now();
        let called = loop {
            match self.call(request) {
                Err(e) if not_listening(&e) && !self.down.load(Ordering::Relaxed) => {
                    if started.elapsed() >= self.restarting {
                        self.down.store(true, Ordering::Relaxed);
                        break Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                called => break called,
            }
        };
        if called.is_ok() {
            self.down.store(false, Ordering::Relaxed);
        }
        match called {
            Ok(Answer::Failed(why)) => Err(why),
            Ok(answer) => Ok(answer),
            Err(e) => Err(format!("the runtime service at {} did not answer: {e}", self.socket.display())),
        }
    }

    fn done(&self, request: &Request) -> Result<(), String> {
        match self.ask(request)? {
            Answer::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }
}

/// Whether nothing listens on the socket: the service has gone, and nothing of the request reached it.
fn not_listening(error: &std::io::Error) -> bool {
    matches!(error.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound)
}

fn unexpected(answer: &Answer) -> String {
    format!("the runtime service answered something else: {answer:?}")
}

/// `spec`, an app's, on the wire, or why it cannot go there.
fn wire(spec: &ProcessSpec) -> Result<Spec, String> {
    let why = if spec.service.is_some() {
        services::NOT_SNAPSHOTTED
    } else {
        "an app from an image runs in the agent's own runtime"
    };
    Spec::of(spec).ok_or_else(|| why.to_owned())
}

/// `why` a call for a service failed; `EARLIER` where the runtime service does not know such a call.
fn of_a_service(why: String) -> String {
    if why.starts_with("cannot read the request: unknown variant") { EARLIER.to_owned() } else { why }
}

impl Runtime for ServiceRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        let started = match ServiceSpec::of(spec) {
            Some(service) => self.done(&Request::StartService(service)).map_err(of_a_service),
            None => wire(spec).and_then(|wire| self.done(&Request::Start(wire))),
        };
        started.map_err(|reason| RuntimeError::Start { id: spec.id.clone(), reason })
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        self.done(&Request::Stop(id.to_owned()))
            .map_err(|reason| RuntimeError::Stop { id: id.to_owned(), reason })
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        let request = Request::Limit { id: id.to_owned(), limits: Limits::of(limits) };
        self.done(&request).map_err(|reason| RuntimeError::Limit { id: id.to_owned(), reason })
    }

    /// No answer says nothing of the containers, which outlive the service: it may only be starting again.
    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        match self.ask(&Request::Processes) {
            Ok(Answer::Processes(processes)) => {
                Ok(processes.into_iter().map(|(id, status)| (id, status.process())).collect())
            }
            Ok(other) => Err(RuntimeError::List { reason: unexpected(&other) }),
            Err(reason) => Err(RuntimeError::List { reason }),
        }
    }

    fn output_tail(&self, id: &str) -> String {
        match self.ask(&Request::OutputTail(id.to_owned())) {
            Ok(Answer::Text(text)) => text,
            _ => String::new(),
        }
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        match self.ask(&Request::ReadOutput { id: id.to_owned(), from }) {
            Ok(Answer::Output { text, next }) => (text, next),
            _ => (String::new(), from),
        }
    }

    /// `None` too from a service of an earlier release, which cannot read the call: what its apps print is not
    /// counted until it is upgraded, with the agent.
    fn output_bytes(&self, id: &str) -> Option<u64> {
        match self.ask(&Request::OutputBytes(id.to_owned())) {
            Ok(Answer::OutputBytes(bytes)) => bytes,
            _ => None,
        }
    }

    /// The containers outlive the agent and the service both: nothing to hand over.
    fn hand_over(&self) {}

    fn usage(&self, id: &str) -> Option<Usage> {
        match self.ask(&Request::Usage(id.to_owned())) {
            Ok(Answer::Usage(Some((cpu_ms, memory_mb)))) => Some(Usage { cpu_ms, memory_mb }),
            _ => None,
        }
    }

    /// `None` too from a service of an earlier release, which cannot read the call: its apps' logs say nothing of
    /// their memory until it is upgraded, with the agent.
    fn memory_stops(&self, id: &str) -> Option<MemoryStops> {
        match self.ask(&Request::MemoryStops(id.to_owned())) {
            Ok(Answer::MemoryStops(stops)) => {
                stops.map(|s| MemoryStops { stopped: s.stopped, at_limit: s.at_limit, limit_mb: s.limit_mb })
            }
            _ => None,
        }
    }

    /// `None` too from a service of an earlier release, which cannot read the call.
    fn held_to(&self, id: &str) -> Option<HeldTo> {
        match self.ask(&Request::HeldTo(id.to_owned())) {
            Ok(Answer::HeldTo(held)) => held.map(|h| HeldTo { limits: h.limits.app(), used_mb: h.used_mb }),
            _ => None,
        }
    }

    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        match self.ask(&Request::Pids(id.to_owned())) {
            Ok(Answer::Pids(pids)) => pids,
            _ => None,
        }
    }

    /// The service's word, for a process it runs in a network of its own (decision 0166); `None`, for the server's
    /// own tables to say, when it has none, and from a service of an earlier release, which cannot read the call
    /// (it runs no app in a network of its own).
    fn listening(&self, id: &str) -> Option<bool> {
        match self.ask(&Request::Listening(id.to_owned())) {
            Ok(Answer::Listening(listening)) => listening,
            _ => None,
        }
    }

    /// The service's runc gives every app a network of its own (decision 0167); one of an earlier release reads no
    /// calls, and its apps call no other by name until it is upgraded.
    fn takes_calls(&self) -> bool {
        true
    }

    /// Asked each time: the service may have moved to another release since.
    fn runs_services(&self) -> Result<(), String> {
        self.done(&Request::RunsServices).map_err(of_a_service)
    }

    fn snapshots(&self) -> Result<(), String> {
        self.done(&Request::Snapshots)
    }

    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        let saved = self.done(&Request::Checkpoint(id.to_owned())).and_then(|()| {
            let mut folder = std::fs::DirBuilder::new();
            folder.recursive(true).mode(0o700);
            folder
                .create(image)
                .map_err(|e| format!("cannot record its snapshot at {}: {e}", image.display()))
        });
        saved.map_err(|reason| RuntimeError::Snapshot { id: id.to_owned(), reason })
    }

    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        let _ = image;
        let restored = wire(spec).and_then(|wire| self.done(&Request::Restore(wire)));
        restored.map_err(|reason| RuntimeError::Restore { id: spec.id.clone(), reason })
    }

    fn forget_snapshot(&self, id: &str) -> Result<(), RuntimeError> {
        let forgotten = self.done(&Request::ForgetSnapshot(id.to_owned()));
        forgotten.map_err(|reason| RuntimeError::Snapshot { id: id.to_owned(), reason })
    }

    fn run_in(&self, id: &str, words: &[String], limit: Duration) -> Result<CommandOutcome, RuntimeError> {
        let limit_ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
        let ran = match self.ask(&Request::RunIn { id: id.to_owned(), words: words.to_vec(), limit_ms }) {
            Ok(Answer::Ran { code, timed_out, output_tail }) => {
                Ok(CommandOutcome { succeeded: code == Some(0), exit_code: code, timed_out, output_tail })
            }
            Ok(other) => Err(unexpected(&other)),
            Err(reason) => Err(reason),
        };
        ran.map_err(|reason| RuntimeError::RunIn { id: id.to_owned(), reason })
    }
}

#[cfg(test)]
#[path = "service_client_tests.rs"]
mod tests;
