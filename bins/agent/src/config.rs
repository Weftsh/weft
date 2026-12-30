//! The agent's settings, read from the environment once at start.

use std::path::PathBuf;
use std::time::Duration;

use weft_application::BuildPolicy;
use weft_domain::{DiskFloor, DiskFloorError, ServerId};

#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub control_plane: String,
    pub token: String,
    pub server: ServerId,
    /// Where builds are kept: `<data_dir>/builds/<project>/<revision>`.
    pub data_dir: PathBuf,
    /// How long to wait before claiming again after an error, or when a control plane that does not hold claims
    /// answered at once with nothing to do (decision 0043).
    pub poll: Duration,
    /// The time limit for each build command.
    pub build_timeout: Duration,
    /// How long an app's web process gets to listen on its `PORT` once started.
    pub start_timeout: Duration,
    /// Where repositories are cloned from.
    pub git_base: String,
    /// The router beside this agent, which cron calls go through (`WEFT_ROUTER_URL`).
    pub router: String,
    /// The memory placement may count on (`WEFT_MEMORY_MB`), when apps should not have the whole server;
    /// `None` offers what `/proc/meminfo` says the server has.
    pub memory_mb: Option<u64>,
    /// The processors the autoscaler weighs apps' CPU against (`WEFT_CPUS`, decision 0093), when apps should not
    /// have them all; `None` offers what the system gives the agent.
    pub cpus: Option<u32>,
    /// What apps run in (`WEFT_RUNTIME`, decision 0047).
    pub runtime: RuntimeChoice,
    /// The platform gVisor runs apps on (`WEFT_GVISOR_PLATFORM`, decision 0107); `None` takes runsc's default where
    /// it runs a container, and `ptrace` where it does not.
    pub gvisor_platform: Option<String>,
    /// Where the server is reached from the internet (`WEFT_PUBLIC_ADDRESS`), for a server behind NAT; `None`
    /// tells the control plane the address its route to the control plane leaves from (decision 0050).
    pub public_address: Option<std::net::IpAddr>,
    /// The image headless Chrome comes from, for each preview's screenshot (`WEFT_SCREENSHOT_IMAGE`, decision 0084);
    /// none, set empty, where the server takes no screenshots.
    pub screenshot_image: Option<String>,
    /// The image Ruby's system comes from, which Jekyll and Middleman sites build on (`WEFT_RUBY_IMAGE`, decision
    /// 0158): Ruby's official image, pinned by its digest, unless told; none, set empty, where such sites cannot build.
    pub ruby_image: Option<String>,
    /// Where Node's releases come from (`WEFT_NODE_DIST`, decision 0090): nodejs.org's unless told; none, set empty,
    /// where builds and apps use the server's own runtimes.
    pub node_dist: Option<String>,
    /// Where package managers come from (`WEFT_NPM_REGISTRY`): the npm registry unless told.
    pub npm_registry: String,
    /// Where Hugo's and Zola's releases are downloaded from (`WEFT_GITHUB_RELEASES`, decision 0157), and the API that
    /// says their digests (`WEFT_GITHUB_API`): GitHub's unless told.
    pub github_releases: String,
    pub github_api: String,
    /// The root certificates builds' downloads trust in place of Mozilla's (`SSL_CERT_FILE`), and a new release's, the
    /// calls to the control plane and those to the team's bucket (decision 2001) besides them, behind a proxy that holds
    /// its own.
    pub cert_file: Option<PathBuf>,
    /// The runtime service beside the agent (`WEFT_RUNTIME_SOCKET`, decision 0132), which runs its apps as root so
    /// they can be snapshotted; none where the agent's own runtime runs them all.
    pub runtime_socket: Option<PathBuf>,
    /// The floor of free disk the agent keeps (`WEFT_DISK_FLOOR`, decision 0185): a percent of the space, from 1 to
    /// 50, 10 unset; the inodes' floor is half of it.
    pub disk_floor: DiskFloor,
}

/// What apps run in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeChoice {
    /// Containers where runc can make them, plain processes where it cannot (unset).
    Either,
    /// Containers, or the agent does not start (`containers`).
    Containers,
    /// Plain processes of the agent's user, isolated from nothing (`processes`).
    Processes,
    /// Containers made by gVisor's runsc, each app on a kernel of its own, or the agent does not start (`gvisor`,
    /// decision 0107).
    Gvisor,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("WEFT_SERVER_ID `{0}` is not a valid id (a-z, 0-9, `_` and `-`)")]
    BadServer(String),
    #[error("{0} must be a whole number of seconds")]
    BadSeconds(&'static str),
    #[error("WEFT_MEMORY_MB must be a whole number of megabytes")]
    BadMemory,
    #[error("WEFT_CPUS must be a whole number of processors, at least one")]
    BadCpus,
    #[error("WEFT_RUNTIME is `containers`, `gvisor` or `processes`, not `{0}`")]
    BadRuntime(String),
    #[error("WEFT_PUBLIC_ADDRESS is an IPv4 or IPv6 address, not `{0}`")]
    BadAddress(String),
    #[error("WEFT_DISK_FLOOR: {0}")]
    BadDiskFloor(DiskFloorError),
}

/// Everything but the token, which a `{:?}` in a log or an error must never print.
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("control_plane", &self.control_plane)
            .field("server", &self.server)
            .field("data_dir", &self.data_dir)
            .field("git_base", &self.git_base)
            .field("router", &self.router)
            .field("runtime", &self.runtime)
            .finish_non_exhaustive()
    }
}

impl Config {
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let required =
            |key: &'static str| get(key).filter(|v| !v.is_empty()).ok_or(ConfigError::Missing(key));
        let seconds = |key: &'static str, default: u64| match get(key) {
            None => Ok(Duration::from_secs(default)),
            Some(text) => text.parse().map(Duration::from_secs).map_err(|_| ConfigError::BadSeconds(key)),
        };
        let server_text = required("WEFT_SERVER_ID")?;
        let server = ServerId::parse(&server_text).map_err(|_| ConfigError::BadServer(server_text))?;
        Ok(Self {
            control_plane: required("WEFT_CONTROL_PLANE")?.trim_end_matches('/').to_owned(),
            token: required("WEFT_AGENT_TOKEN")?,
            server,
            data_dir: get("WEFT_DATA_DIR").map_or_else(|| PathBuf::from("/var/lib/weft"), PathBuf::from),
            poll: seconds("WEFT_POLL_SECONDS", 5)?,
            // Same wall-clock as BuildPolicy::default().attempt_budget() (lease/3 × renewals = 60 minutes).
            build_timeout: seconds(
                "WEFT_BUILD_TIMEOUT_SECONDS",
                BuildPolicy::default().attempt_budget().as_secs(),
            )?,
            start_timeout: seconds("WEFT_START_TIMEOUT_SECONDS", 60)?,
            git_base: get("WEFT_GIT_BASE").unwrap_or_else(|| "https://github.com".to_owned()),
            router: get("WEFT_ROUTER_URL").unwrap_or_else(|| "http://127.0.0.1:8080".to_owned()),
            memory_mb: get("WEFT_MEMORY_MB")
                .filter(|v| !v.is_empty())
                .map(|text| text.parse().map_err(|_| ConfigError::BadMemory))
                .transpose()?,
            cpus: get("WEFT_CPUS")
                .filter(|v| !v.is_empty())
                .map(|text| text.parse().ok().filter(|cpus| *cpus > 0).ok_or(ConfigError::BadCpus))
                .transpose()?,
            runtime: match get("WEFT_RUNTIME").filter(|v| !v.is_empty()).as_deref() {
                None => RuntimeChoice::Either,
                Some("containers") => RuntimeChoice::Containers,
                Some("processes") => RuntimeChoice::Processes,
                Some("gvisor") => RuntimeChoice::Gvisor,
                Some(other) => return Err(ConfigError::BadRuntime(other.to_owned())),
            },
            gvisor_platform: get("WEFT_GVISOR_PLATFORM")
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty()),
            public_address: get("WEFT_PUBLIC_ADDRESS")
                .filter(|v| !v.is_empty())
                .map(|text| text.trim().parse().map_err(|_| ConfigError::BadAddress(text)))
                .transpose()?,
            screenshot_image: match get("WEFT_SCREENSHOT_IMAGE") {
                None => Some(crate::screenshot::DEFAULT_IMAGE.to_owned()),
                Some(image) => Some(image.trim().to_owned()).filter(|image| !image.is_empty()),
            },
            ruby_image: match get("WEFT_RUBY_IMAGE") {
                None => Some(weft_domain::BuildSystem::Ruby.image().to_owned()),
                Some(image) => Some(image.trim().to_owned()).filter(|image| !image.is_empty()),
            },
            node_dist: match get("WEFT_NODE_DIST") {
                None => Some(weft_adapter_toolchains::NODE_DIST.to_owned()),
                Some(dist) => Some(dist.trim().to_owned()).filter(|dist| !dist.is_empty()),
            },
            npm_registry: get("WEFT_NPM_REGISTRY")
                .map(|registry| registry.trim().to_owned())
                .filter(|registry| !registry.is_empty())
                .unwrap_or_else(|| weft_adapter_toolchains::NPM_REGISTRY.to_owned()),
            github_releases: or_default(get("WEFT_GITHUB_RELEASES"), weft_adapter_toolchains::GITHUB),
            github_api: or_default(get("WEFT_GITHUB_API"), weft_adapter_toolchains::GITHUB_API),
            cert_file: get("SSL_CERT_FILE").filter(|v| !v.is_empty()).map(PathBuf::from),
            runtime_socket: get("WEFT_RUNTIME_SOCKET").filter(|v| !v.is_empty()).map(PathBuf::from),
            disk_floor: disk_floor(get("WEFT_DISK_FLOOR"))?,
        })
    }
}

/// `WEFT_DISK_FLOOR`, or the default floor where it is unset or empty.
fn disk_floor(value: Option<String>) -> Result<DiskFloor, ConfigError> {
    match value.filter(|value| !value.trim().is_empty()) {
        None => Ok(DiskFloor::DEFAULT),
        Some(value) => DiskFloor::parse(&value).map_err(ConfigError::BadDiskFloor),
    }
}

/// A setting's value, trimmed, or `default` where it is unset or empty.
fn or_default(value: Option<String>, default: &str) -> String {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
