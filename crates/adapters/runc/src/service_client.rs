//! The agent's side of the runtime service (decision 0132): a `Runtime` whose every call is one request on the
//! service's socket. An image app (decision 0077) has no place in it, and stays with the agent's own runtime. The
//! service keeps the snapshots it takes where the agent cannot reach them, so the image a caller names is only
//! where the agent records that one is kept: a folder made there once the snapshot is taken.

use std::io::BufReader;
use std::net::Shutdown;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_domain::AppLimits;
use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage};

use crate::service_wire::{self, Answer, Limits, Request, Spec};

/// How long a call may take: a snapshot of an app that holds a lot of memory takes a while.
const WAIT: Duration = Duration::from_secs(600);

#[derive(Debug)]
pub struct ServiceRuntime {
    socket: PathBuf,
}

impl ServiceRuntime {
    /// The service answering on `socket`. Fails when it does not answer.
    pub fn connect(socket: impl Into<PathBuf>) -> std::io::Result<Self> {
        let runtime = Self { socket: socket.into() };
        match runtime.call(&Request::Processes)? {
            Answer::Processes(_) => Ok(runtime),
            Answer::Failed(why) => Err(std::io::Error::other(why)),
            other => Err(std::io::Error::other(unexpected(&other))),
        }
    }

    fn call(&self, request: &Request) -> std::io::Result<Answer> {
        let mut stream = UnixStream::connect(&self.socket)?;
        stream.set_read_timeout(Some(WAIT))?;
        stream.set_write_timeout(Some(WAIT))?;
        service_wire::send(&mut stream, request)?;
        stream.shutdown(Shutdown::Write)?;
        service_wire::receive(BufReader::new(stream))
    }

    /// The service's answer to `request`, or why there is none.
    fn ask(&self, request: &Request) -> Result<Answer, String> {
        match self.call(request) {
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

fn unexpected(answer: &Answer) -> String {
    format!("the runtime service answered something else: {answer:?}")
}

/// `spec` on the wire, or why it cannot go there.
fn wire(spec: &ProcessSpec) -> Result<Spec, String> {
    Spec::of(spec).ok_or_else(|| "an app from an image runs in the agent's own runtime".to_owned())
}

impl Runtime for ServiceRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        let started = wire(spec).and_then(|wire| self.done(&Request::Start(wire)));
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

    fn processes(&self) -> Vec<(String, ProcessStatus)> {
        match self.ask(&Request::Processes) {
            Ok(Answer::Processes(processes)) => {
                processes.into_iter().map(|(id, status)| (id, status.process())).collect()
            }
            _ => Vec::new(),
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

    /// The containers outlive the agent and the service both: nothing to hand over.
    fn hand_over(&self) {}

    fn usage(&self, id: &str) -> Option<Usage> {
        match self.ask(&Request::Usage(id.to_owned())) {
            Ok(Answer::Usage(Some((cpu_ms, memory_mb)))) => Some(Usage { cpu_ms, memory_mb }),
            _ => None,
        }
    }

    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        match self.ask(&Request::Pids(id.to_owned())) {
            Ok(Answer::Pids(pids)) => pids,
            _ => None,
        }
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
}
