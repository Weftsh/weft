//! What the agent and the runtime service say to each other (decision 0132): one request a line, one answer a line,
//! JSON. A request is one call of the `Runtime` port; an image app (decision 0077) has no place in it, since an image
//! app stays with the agent's own runtime.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use weft_domain::{AppLimits, ImageConfig};
use weft_ports::{
    CommandOutcome, HeldTo, MemoryStops, ProcessCalls, ProcessSpec, ProcessStatus, ServiceFolder,
    ServicePort, ServiceProcess, Usage,
};

/// The most a request or an answer may be: an app's variables, with room to spare.
pub(crate) const MOST_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Request {
    Start(Spec),
    /// Starts a service of a team's (decision 2051). A request of its own: a runtime service of an earlier release
    /// refuses one it does not know, and would read past a field of `Spec`, starting an app with no command.
    StartService(ServiceSpec),
    /// Whether it can run one here, and why not.
    RunsServices,
    Stop(String),
    Limit {
        id: String,
        limits: Limits,
    },
    Processes,
    OutputTail(String),
    ReadOutput {
        id: String,
        from: u64,
    },
    /// What the output it keeps of the process takes of the disk (decision 0185).
    OutputBytes(String),
    Usage(String),
    /// How often something of the process was stopped for memory.
    MemoryStops(String),
    /// What the process is held to now, and the memory it uses without its file cache.
    HeldTo(String),
    Pids(String),
    /// Whether the process listens on its port inside the network made for it (decision 0166).
    Listening(String),
    Snapshots,
    Checkpoint(String),
    Restore(Spec),
    ForgetSnapshot(String),
    /// Runs a program and its arguments in a running service of a team's, answered once it has ended.
    RunIn {
        id: String,
        words: Vec<String>,
        limit_ms: u64,
    },
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer {
    Done,
    /// The call failed, and why: the port's error says which call it was.
    Failed(String),
    Processes(Vec<(String, Status)>),
    Text(String),
    Output {
        text: String,
        next: u64,
    },
    OutputBytes(Option<u64>),
    Usage(Option<(u64, u64)>),
    MemoryStops(Option<Stops>),
    HeldTo(Option<Held>),
    Pids(Option<Vec<u32>>),
    Listening(Option<bool>),
    /// How a command in a service ended: with no code where it was stopped at its limit.
    Ran {
        code: Option<i32>,
        timed_out: bool,
        output_tail: String,
    },
}

/// An app's process to run, as `ProcessSpec` has it, with no image. A service is a `ServiceSpec`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Spec {
    pub(crate) id: String,
    pub(crate) command: String,
    pub(crate) build: PathBuf,
    pub(crate) dir: PathBuf,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) limits: Limits,
    pub(crate) toolchain: Vec<PathBuf>,
    /// How it calls its team's other apps (decision 0167): none from an agent of an earlier release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) calls: Option<Calls>,
}

/// A service of a team's to run, as `ProcessSpec` has it. Who it runs as is no part of it: that is whoever owns its data
/// folder, which is the agent's user (`Allowed::open_service`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ServiceSpec {
    pub(crate) id: String,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) limits: Limits,
    pub(crate) rootfs: PathBuf,
    pub(crate) config: ImageConfig,
    pub(crate) data: Shown,
    pub(crate) dumps: Shown,
    pub(crate) port: u16,
    pub(crate) listens: u16,
}

/// `ServiceFolder` on the wire.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) on_server: PathBuf,
    pub(crate) inside: PathBuf,
}

/// `ProcessCalls` on the wire.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Calls {
    pub(crate) port: u16,
    pub(crate) hosts: PathBuf,
    /// The services it is linked to (decision 2051): none from an agent of an earlier release, and a service of one
    /// reads past them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) services: Vec<Service>,
}

/// `ServicePort` on the wire.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Service {
    pub(crate) inside: u16,
    pub(crate) on_server: u16,
}

/// `MemoryStops` on the wire.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Stops {
    pub(crate) stopped: u64,
    pub(crate) at_limit: u64,
    pub(crate) limit_mb: u64,
}

/// `HeldTo` on the wire.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) limits: Limits,
    pub(crate) used_mb: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) memory_mb: u64,
    pub(crate) cpu_millis: u32,
    pub(crate) pids: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Running,
    Exited { code: Option<i32>, output_tail: String },
}

impl Spec {
    /// `spec` on the wire; an image app and a service of a team's have no place there.
    pub(crate) fn of(spec: &ProcessSpec) -> Option<Self> {
        if spec.image.is_some() || spec.service.is_some() {
            return None;
        }
        Some(Self {
            id: spec.id.clone(),
            command: spec.command.clone(),
            build: spec.build.clone(),
            dir: spec.dir.clone(),
            env: spec.env.clone(),
            limits: Limits::of(spec.limits),
            toolchain: spec.toolchain.clone(),
            calls: spec.calls.as_ref().map(Calls::of),
        })
    }

    pub(crate) fn process(self) -> ProcessSpec {
        ProcessSpec {
            id: self.id,
            command: self.command,
            build: self.build,
            dir: self.dir,
            env: self.env,
            limits: self.limits.app(),
            image: None,
            toolchain: self.toolchain,
            calls: self.calls.map(Calls::process),
            service: None,
        }
    }
}

impl ServiceSpec {
    /// The service `spec` is on the wire; none where it is an app.
    pub(crate) fn of(spec: &ProcessSpec) -> Option<Self> {
        let ServiceProcess { rootfs, config, data, dumps, port, listens } = spec.service.clone()?;
        let shown = |ServiceFolder { on_server, inside }| Shown { on_server, inside };
        Some(Self {
            id: spec.id.clone(),
            env: spec.env.clone(),
            limits: Limits::of(spec.limits),
            rootfs,
            config,
            data: shown(data),
            dumps: shown(dumps),
            port,
            listens,
        })
    }

    pub(crate) fn process(self) -> ProcessSpec {
        let Self { id, env, limits, rootfs, config, data, dumps, port, listens } = self;
        let folder = |Shown { on_server, inside }| ServiceFolder { on_server, inside };
        let (data, dumps) = (folder(data), folder(dumps));
        ProcessSpec {
            id,
            command: String::new(),
            build: PathBuf::new(),
            dir: PathBuf::new(),
            env,
            limits: limits.app(),
            image: None,
            toolchain: Vec::new(),
            calls: None,
            service: Some(ServiceProcess { rootfs, config, data, dumps, port, listens }),
        }
    }
}

impl Calls {
    fn of(calls: &ProcessCalls) -> Self {
        let services = calls.services.iter();
        let services = services.map(|&ServicePort { inside, on_server }| Service { inside, on_server });
        Self { port: calls.port, hosts: calls.hosts.clone(), services: services.collect() }
    }

    fn process(self) -> ProcessCalls {
        let services = self.services.into_iter();
        let services = services.map(|Service { inside, on_server }| ServicePort { inside, on_server });
        ProcessCalls { port: self.port, hosts: self.hosts, services: services.collect() }
    }
}

impl Limits {
    pub(crate) fn of(limits: AppLimits) -> Self {
        Self { memory_mb: limits.memory_mb, cpu_millis: limits.cpu_millis, pids: limits.pids }
    }

    pub(crate) fn app(self) -> AppLimits {
        AppLimits { memory_mb: self.memory_mb, cpu_millis: self.cpu_millis, pids: self.pids }
    }
}

impl Status {
    pub(crate) fn of(status: ProcessStatus) -> Self {
        match status {
            ProcessStatus::Running => Self::Running,
            ProcessStatus::Exited { code, output_tail } => Self::Exited { code, output_tail },
        }
    }

    pub(crate) fn process(self) -> ProcessStatus {
        match self {
            Self::Running => ProcessStatus::Running,
            Self::Exited { code, output_tail } => ProcessStatus::Exited { code, output_tail },
        }
    }
}

pub(crate) fn usage(usage: Option<Usage>) -> Answer {
    Answer::Usage(usage.map(|u| (u.cpu_ms, u.memory_mb)))
}

pub(crate) fn memory_stops(stops: Option<MemoryStops>) -> Answer {
    let wire = |s: MemoryStops| Stops { stopped: s.stopped, at_limit: s.at_limit, limit_mb: s.limit_mb };
    Answer::MemoryStops(stops.map(wire))
}

pub(crate) fn held_to(held: Option<HeldTo>) -> Answer {
    Answer::HeldTo(held.map(|h| Held { limits: Limits::of(h.limits), used_mb: h.used_mb }))
}

pub(crate) fn ran(ended: CommandOutcome) -> Answer {
    let CommandOutcome { exit_code: code, timed_out, output_tail, .. } = ended;
    Answer::Ran { code, timed_out, output_tail }
}

/// Writes `message` as one line.
pub(crate) fn send<T: Serialize>(to: &mut impl Write, message: &T) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(message).map_err(std::io::Error::other)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// Reads one line as a `T`, refusing one longer than `MOST_BYTES`.
pub(crate) fn receive<T: for<'de> Deserialize<'de>>(from: impl BufRead) -> std::io::Result<T> {
    let mut line = Vec::new();
    from.take(MOST_BYTES + 1).read_until(b'\n', &mut line)?;
    if line.len() as u64 > MOST_BYTES {
        return Err(std::io::Error::other(format!("a line over {MOST_BYTES} bytes")));
    }
    if line.last() != Some(&b'\n') {
        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the line ended early"));
    }
    serde_json::from_slice(&line).map_err(std::io::Error::other)
}
