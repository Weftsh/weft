//! The agent's settings, read from the environment once at start.

use std::path::PathBuf;
use std::time::Duration;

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
    /// The root certificates downloads trust in place of Mozilla's (`SSL_CERT_FILE`), behind a proxy that holds its own.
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
            build_timeout: seconds("WEFT_BUILD_TIMEOUT_SECONDS", 900)?,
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
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> =
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    #[test]
    fn needs_a_control_plane_a_token_and_a_server_id() {
        let ok = Config::from_env(env(&[
            ("WEFT_CONTROL_PLANE", "https://cp.example/"),
            ("WEFT_AGENT_TOKEN", "t"),
            ("WEFT_SERVER_ID", "srv_1"),
        ]))
        .unwrap();
        assert_eq!((ok.control_plane.as_str(), ok.poll.as_secs()), ("https://cp.example", 5));
        assert_eq!(Config::from_env(env(&[])), Err(ConfigError::Missing("WEFT_SERVER_ID")));
        let bad = Config::from_env(env(&[("WEFT_SERVER_ID", "Bad Id")]));
        assert_eq!(bad, Err(ConfigError::BadServer("Bad Id".to_owned())));
        assert_eq!(ok.memory_mb, None, "the server's own memory, unless told otherwise");
    }

    #[test]
    fn never_shows_its_token() {
        let config = Config::from_env(env(&[
            ("WEFT_CONTROL_PLANE", "https://cp.example"),
            ("WEFT_AGENT_TOKEN", "the-agents-own-token"),
            ("WEFT_SERVER_ID", "srv_1"),
        ]))
        .unwrap();
        let shown = format!("{config:?} {config:#?} {:?}", Ok::<_, ConfigError>(config.clone()));
        assert!(!shown.contains("the-agents-own-token"), "{shown}");
        assert!(shown.contains("srv_1") && shown.contains("https://cp.example"), "{shown}");
    }

    #[test]
    fn offers_placement_only_the_memory_it_is_told_to() {
        let base = [
            ("WEFT_CONTROL_PLANE", "https://cp.example"),
            ("WEFT_AGENT_TOKEN", "t"),
            ("WEFT_SERVER_ID", "srv_1"),
        ];
        let with = |memory: &'static str| {
            let mut pairs = base.to_vec();
            pairs.push(("WEFT_MEMORY_MB", memory));
            Config::from_env(env(&pairs))
        };
        assert_eq!(with("3072").map(|c| c.memory_mb), Ok(Some(3072)));
        assert_eq!(with("3 GB"), Err(ConfigError::BadMemory));
    }

    #[test]
    fn keeps_the_disk_floor_it_is_told_to_and_refuses_one_that_is_not_a_percent() {
        let base = [
            ("WEFT_CONTROL_PLANE", "https://cp.example"),
            ("WEFT_AGENT_TOKEN", "t"),
            ("WEFT_SERVER_ID", "s"),
        ];
        assert_eq!(Config::from_env(env(&base)).map(|c| c.disk_floor), Ok(DiskFloor::DEFAULT));
        let with = |floor: &'static str| {
            let mut pairs = base.to_vec();
            pairs.push(("WEFT_DISK_FLOOR", floor));
            Config::from_env(env(&pairs)).map(|c| c.disk_floor.space_percent())
        };
        assert_eq!(with("20%"), Ok(20));
        assert!(matches!(with("90"), Err(ConfigError::BadDiskFloor(_))));
    }

    #[test]
    fn offers_the_autoscaler_only_the_processors_it_is_told_to() {
        let base = [
            ("WEFT_CONTROL_PLANE", "https://cp.example"),
            ("WEFT_AGENT_TOKEN", "t"),
            ("WEFT_SERVER_ID", "srv_1"),
        ];
        assert_eq!(Config::from_env(env(&base)).map(|c| c.cpus), Ok(None), "the system's, unless told");
        let with = |cpus: &'static str| {
            let mut pairs = base.to_vec();
            pairs.push(("WEFT_CPUS", cpus));
            Config::from_env(env(&pairs)).map(|c| c.cpus)
        };
        assert_eq!(with("2"), Ok(Some(2)));
        assert_eq!(with("0"), Err(ConfigError::BadCpus));
        assert_eq!(with("two"), Err(ConfigError::BadCpus));
    }

    #[test]
    fn runs_apps_in_containers_where_it_can_unless_told() {
        let base = [
            ("WEFT_CONTROL_PLANE", "https://cp.example"),
            ("WEFT_AGENT_TOKEN", "t"),
            ("WEFT_SERVER_ID", "srv_1"),
        ];
        let with = |runtime: &'static str| {
            let mut pairs = base.to_vec();
            pairs.push(("WEFT_RUNTIME", runtime));
            Config::from_env(env(&pairs)).map(|c| c.runtime)
        };
        assert_eq!(Config::from_env(env(&base)).map(|c| c.runtime), Ok(RuntimeChoice::Either));
        assert_eq!(with("containers"), Ok(RuntimeChoice::Containers));
        assert_eq!(with("processes"), Ok(RuntimeChoice::Processes));
        assert_eq!(with("gvisor"), Ok(RuntimeChoice::Gvisor));
        let platform = [&base[..], &[("WEFT_GVISOR_PLATFORM", " ptrace ")]].concat();
        assert_eq!(
            Config::from_env(env(&platform)).map(|c| c.gvisor_platform),
            Ok(Some("ptrace".to_owned()))
        );
        assert_eq!(with("docker"), Err(ConfigError::BadRuntime("docker".to_owned())));
    }

    #[test]
    fn takes_the_public_address_it_is_given_and_refuses_a_name() {
        let base =
            [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
        let with = |address: &str| {
            let mut pairs = base.to_vec();
            pairs.push(("WEFT_PUBLIC_ADDRESS", address));
            Config::from_env(env(&pairs))
        };
        assert_eq!(Config::from_env(env(&base)).map(|c| c.public_address), Ok(None));
        assert_eq!(with("203.0.113.7").map(|c| c.public_address), Ok(Some("203.0.113.7".parse().unwrap())));
        assert_eq!(with("2001:db8::7").map(|c| c.public_address), Ok(Some("2001:db8::7".parse().unwrap())));
        assert_eq!(with("server.example.com"), Err(ConfigError::BadAddress("server.example.com".to_owned())));
    }

    #[test]
    fn takes_screenshots_with_the_pinned_chrome_unless_told_otherwise() {
        let base =
            [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
        let with = |image: &str| {
            let mut pairs = base.to_vec();
            pairs.push(("WEFT_SCREENSHOT_IMAGE", image));
            Config::from_env(env(&pairs)).map(|c| c.screenshot_image)
        };
        let pinned = Config::from_env(env(&base)).unwrap().screenshot_image.unwrap();
        assert!(pinned.contains("chromedp/headless-shell") && pinned.contains("@sha256:"), "{pinned}");
        assert_eq!(with("zenika/alpine-chrome:124"), Ok(Some("zenika/alpine-chrome:124".to_owned())));
        assert_eq!(with(""), Ok(None), "set empty, none are taken");
    }

    #[test]
    fn builds_ruby_sites_on_the_pinned_ruby_image_unless_told_otherwise() {
        let base =
            [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
        let with = |image: &str| {
            let mut pairs = base.to_vec();
            pairs.push(("WEFT_RUBY_IMAGE", image));
            Config::from_env(env(&pairs)).map(|c| c.ruby_image)
        };
        let pinned = Config::from_env(env(&base)).unwrap().ruby_image.unwrap();
        assert!(pinned.starts_with("docker.io/library/ruby:3.3.") && pinned.contains("@sha256:"), "{pinned}");
        assert_eq!(with(" ruby:3.4 "), Ok(Some("ruby:3.4".to_owned())));
        assert_eq!(with(""), Ok(None), "set empty, Ruby's sites cannot build");
    }

    #[test]
    fn fetches_runtimes_from_nodejs_org_and_npm_unless_told_where_or_told_not_to() {
        let base =
            [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
        let with = |pairs: &[(&'static str, &'static str)]| {
            let mut all = base.to_vec();
            all.extend_from_slice(pairs);
            let config = Config::from_env(env(&all)).unwrap();
            (config.node_dist, config.npm_registry)
        };
        let (dist, registry) = with(&[]);
        assert_eq!(dist.as_deref(), Some("https://nodejs.org/dist"));
        assert_eq!(registry, "https://registry.npmjs.org");
        let mirror =
            with(&[("WEFT_NODE_DIST", "file:///srv/dist"), ("WEFT_NPM_REGISTRY", "https://npm.acme.test")]);
        assert_eq!(mirror, (Some("file:///srv/dist".to_owned()), "https://npm.acme.test".to_owned()));
        assert_eq!(
            with(&[("WEFT_NODE_DIST", "")]).0,
            None,
            "set empty, builds use the server's own runtimes"
        );
    }

    #[test]
    fn fetches_hugo_and_zola_from_github_unless_told_where() {
        let base =
            [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
        let config = Config::from_env(env(&base)).unwrap();
        assert_eq!(
            (config.github_releases.as_str(), config.github_api.as_str()),
            ("https://github.com", "https://api.github.com")
        );
        let mut told = base.to_vec();
        told.extend([
            ("WEFT_GITHUB_RELEASES", " file:///srv/github "),
            ("WEFT_GITHUB_API", "file:///srv/github-api"),
        ]);
        let config = Config::from_env(env(&told)).unwrap();
        assert_eq!(
            (config.github_releases.as_str(), config.github_api.as_str()),
            ("file:///srv/github", "file:///srv/github-api")
        );
    }
}
