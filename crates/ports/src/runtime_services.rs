//! What a runtime is told of a service of a team's, such as its database (decision 2051), beside what it is told of any
//! process.

use std::path::PathBuf;

use weft_domain::ImageConfig;

/// A service, as a runtime that runs services runs it (`Runtime::runs_services`): its image, as an ordinary user, in a
/// network of its own. Of its `ProcessSpec` such a runtime takes the id, the variables (`env`, which win over the
/// image's own) and the limits; there is no build, and `config` says what to run in place of `command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceProcess {
    /// The image's filesystem on the server: the container's root.
    pub rootfs: PathBuf,
    pub config: ImageConfig,
    /// What it keeps: all that outlives the container.
    pub data: ServiceFolder,
    /// Where a dump of its data is written to and restored from.
    pub dumps: ServiceFolder,
    /// The port on the server's loopback it is reached on, forwarded to `listens`.
    pub port: u16,
    /// The port it listens on inside, in the network of its own.
    pub listens: u16,
}

/// A folder of the server's that a service has in its container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceFolder {
    pub on_server: PathBuf,
    /// The path it has in the container, which is absolute.
    pub inside: PathBuf,
}

/// The way from an app to one service it is linked to (decision 2051).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServicePort {
    /// The port the app calls, in the network of its own: the service's usual one, as 5432.
    pub inside: u16,
    /// The port on the server's loopback it leads to, which the router listens on for this app and this service alone.
    pub on_server: u16,
}
