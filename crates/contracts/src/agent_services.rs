//! What the control plane, the agent and the router say to each other of a team's services (decision 2051): what a
//! server is to run, with the passwords that takes (`AgentServices`), what the server says of it (`ServicesReport`),
//! and what every server of the team may read, in its routing table, which holds no secret (`RoutedServices`).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use weft_domain::SaidReason;

use crate::bounded::{First, Name, Text};
use crate::{AgentBucket, CallServer, RouteEnvironment};

/// The services one server is to run, and those it is to remove.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentServices {
    /// One that runs and is not named here is stopped, and keeps its data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<AgentService>,
    /// The ids of the services that were deleted: the only ones whose data may be removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted: Vec<String>,
}

/// One service, as its server is to run it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentService {
    pub id: String,
    pub name: String,
    /// By its digest (`name@sha256:...`).
    pub image: String,
    /// Runs in place of the image's own; empty keeps that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<String>,
    /// By name, its password among them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<String, String>,
    /// What each file put in the image's filesystem before the first start holds, by its path there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
    /// The folder in the container that its data is in.
    pub data: String,
    /// The port it listens on in its container.
    pub port: u16,
    pub check: ServiceCheck,
    pub limits: ServiceLimits,
    /// The backup or restore in hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<AssignedServiceWork>,
    /// Why the server cannot start it, as when its password no longer opens: then it is not started, one that runs is left
    /// as it is, and its data is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannot_start: Option<SaidReason>,
}

/// Its variables and files by name alone.
impl fmt::Debug for AgentService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentService")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("image", &self.image)
            .field("command", &self.command)
            .field("variables", &self.variables.keys())
            .field("files", &self.files.keys())
            .field("data", &self.data)
            .field("port", &self.port)
            .field("check", &self.check)
            .field("limits", &self.limits)
            .field("work", &self.work)
            .field("cannot_start", &self.cannot_start)
            .finish()
    }
}

/// How the agent tells that a service listens, on a port of its container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum ServiceCheck {
    /// It takes a connection.
    Tcp { port: u16 },
    /// It answers a GET of this path with a 2xx.
    Http { port: u16, path: String },
    /// One this release does not know, from a newer control plane: the agent cannot tell whether the service listens, so
    /// it never says that it runs, and the other services are as they were.
    #[serde(other)]
    Unknown,
}

/// The most a service may use, as `weft_domain::AppLimits` says it of an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceLimits {
    pub memory_mb: u64,
    pub cpu_millis: u32,
    pub pids: u32,
}

/// The backup or restore a server is to run on a service, once (`specs/tla/ServiceOps.tla`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedServiceWork {
    /// What the server says its end by.
    pub id: String,
    /// When it is over whatever became of it, in milliseconds since the Unix epoch: the server has stopped it by then.
    pub until: u64,
    pub task: ServiceTask,
    /// The backup's object, under the bucket's prefix.
    pub object: String,
    pub bucket: AgentBucket,
}

/// What to do on the service. A command runs in its container, and `{path}` in it is where the dump is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServiceTask {
    /// Writes a whole dump.
    BackUp { command: Vec<String> },
    /// Reads the dump, once the object was found to have this size and SHA-256 (64 lowercase hex digits).
    Restore { command: Vec<String>, bytes: u64, sha256: String },
    /// Runs nothing in it: the service stops, and starts on an empty data folder with the dump, found to be the same, at
    /// the path `backup_at` in its container. That folder takes the place of its data once it listens.
    StartAnew { backup_at: String, bytes: u64, sha256: String },
    /// One this release does not know, from a newer control plane: the agent runs nothing, and says that it failed.
    #[serde(other)]
    Unknown,
}

/// What a server says of its services.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServicesReport {
    pub server: Name,
    #[serde(default, skip_serializing_if = "First::is_empty")]
    pub services: First<ReportedService, MOST_SERVICES>,
}

/// The most services one server's word is read for: more than a team may have, with those it deleted beside them.
pub const MOST_SERVICES: usize = 1_000;

/// Why something is as it is: the end of what a program printed among it, without the value of any variable.
pub type ServiceWhy = Text<4_096>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedService {
    pub id: Name,
    pub state: ServiceState,
    /// The last backup or restore that ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<EndedServiceWork>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ServiceState {
    Starting {
        step: StartStep,
        /// What holds it up: a full disk, a registry that does not answer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<ServiceWhy>,
    },
    /// It listens, and is reached at this port on the server's loopback.
    Running { port: u16 },
    /// It ran, does not now, and is still tried.
    Stopped { why: ServiceWhy },
    /// It is not started again.
    Failed { why: ServiceWhy },
    /// Neither its container nor its data is on the server.
    Removed,
    /// One this control plane does not know, from a newer agent: it changes nothing of the service.
    #[serde(other)]
    Unknown,
}

/// How far a start is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartStep {
    FetchingImage,
    /// Its container is started, and does not listen yet.
    Starting,
    /// One this control plane does not know, from a newer agent: the service is starting, and no more is said.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndedServiceWork {
    /// The work's, as `AssignedServiceWork::id` said it.
    pub id: Name,
    pub end: ServiceWorkEnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum ServiceWorkEnd {
    /// The whole dump is in the bucket, with this size and SHA-256.
    BackedUp {
        bytes: u64,
        sha256: Name,
    },
    Restored,
    Failed {
        why: ServiceWhy,
    },
    /// One this control plane does not know, from a newer agent: it changes nothing, and the work is over at its end.
    #[serde(other)]
    Unknown,
}

/// The services a server has to do with, in its routing table: those it runs, and those linked to a project whose app
/// it runs. Who calls is listed once, not again for each service, so a table does not grow with one times the other.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutedServices {
    /// Another text whenever `AgentServices` would say something else to this server, so that its agent asks again;
    /// absent while it has nothing to run or remove.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_run: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<RoutedService>,
    /// From where each project and environment in their links may call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub callers: Vec<ServiceCaller>,
    /// The team's other servers those run on or are called from, each with its router's key, as in `Calls::servers`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<CallServer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutedService {
    pub id: String,
    /// As `<name>.services.internal` names it.
    pub name: String,
    /// The port an app reaches it at under that name: its container's own.
    pub port: u16,
    /// The server it runs on.
    pub server: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<ServiceLink>,
    /// Where people reach it; absent for a service nobody opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<ServiceAddress>,
}

/// A service's own address over HTTPS, and what its router checks whoever comes there by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceAddress {
    /// `<service>-<scope>.<platform domain>`.
    pub host: String,
    /// The name to sign in with.
    pub sign_in_name: String,
    /// The query parameter that may hold the name and the password too, if the service's program takes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_parameter: Option<String>,
    /// The SHA-256 of the password: every server of the team may read this, so never the password.
    pub digest: String,
    /// The addresses Weft has published the host at, as `HostRoute::published`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub published: Vec<core::net::IpAddr>,
}

/// A project that may reach a service from one of its environments; one linked in both is there twice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceLink {
    pub project: String,
    pub environment: RouteEnvironment,
}

/// The servers a linked project's environment may call its services from, each believed about it as
/// `InternalApp::server` is. One that is not listed calls from none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceCaller {
    pub project: String,
    pub environment: RouteEnvironment,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<String>,
}

/// The file in the agent's folder where it tells the router the port of each service that listens on this server.
pub const SERVICE_PORTS_FILE: &str = "service-ports.json";

/// What `SERVICE_PORTS_FILE` holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServicePorts {
    /// The port on the server's loopback, by the service's id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ports: BTreeMap<String, u16>,
}

#[cfg(test)]
#[path = "agent_services_tests.rs"]
mod tests;
