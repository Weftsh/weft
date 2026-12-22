//! What to build and how to serve it, independent of where the configuration came from.
//!
//! Every host's config format (`vercel.json`, the Build Output API, a Procfile, later `netlify.toml`,
//! `render.yaml`, `fly.toml`) is read by an adapter behind the `ConfigSource` port and becomes one of these.
//! Nothing past that port ever sees a host-specific format (PRD, "Vercel config compatibility").

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::output_directory::OutputDirectory;
use crate::project::{RootDirectory, RootDirectoryError};

/// Which configuration a spec was read from, in precedence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ConfigKind {
    /// `.vercel/output`, produced by a build: it decides what is served.
    BuildOutput,
    Platform,
    Vercel,
    Procfile,
    Dockerfile,
    Detected,
}

impl ConfigKind {
    /// Where this kind of configuration lives, as people would name it.
    pub const fn file(self) -> &'static str {
        match self {
            Self::BuildOutput => ".vercel/output",
            Self::Platform => "platform.json",
            Self::Vercel => "vercel.json",
            Self::Procfile => "Procfile",
            Self::Dockerfile => "Dockerfile",
            Self::Detected => "framework detection",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSettings {
    /// Where in the repository the project lives: its commands run there, and what it serves is found
    /// there. The project's setting (`RootDirectory`), never a config file's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_directory: Option<String>,
    pub install_command: Option<String>,
    pub build_command: Option<String>,
    pub output_directory: Option<OutputDirectory>,
    /// Where in `output_directory` the files are, when the preset that named it can say only once the build has run
    /// (Docusaurus, Angular, Polymer). The build settles it into `output_directory`, so it is never kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_within: Option<crate::output_within::OutputWithin>,
    /// What the preset that serves `output_directory` routes a path to as Vercel's does (`defaultRoutes`): a single-page
    /// app's fallback to its `index.html`, and headers for its hashed files (decision 0146). Only where files are served.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_routes: Option<crate::default_routes::DefaultRoutes>,
    /// What Weft puts in place in the checkout before the build runs, as Vercel does for the framework (decision 0147).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<BuildHook>,
    pub dev_command: Option<String>,
    pub framework: Option<String>,
    /// Runs before a revision takes traffic (migrations); a failure aborts the release.
    pub release_command: Option<String>,
    /// Build-time environment from the config file (`vercel.json`'s `build.env`), which its running app is not given
    /// (decision 0144). Project environment variables take priority.
    pub env: BTreeMap<String, String>,
    /// The Dockerfile the app's image is built from, relative to the project's directory (decision 0077): the
    /// image says how it runs, and no preset fills anything in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile: Option<String>,
    /// What the repository asks of its runtime, as detection found it (decision 0090). The build reads it and keeps
    /// what it chose in `toolchain`; it is never kept itself.
    #[serde(skip)]
    pub toolchain_ask: Option<crate::toolchain::ToolchainAsk>,
    /// The runtime the build ran on (decision 0090), which its app, its one-off commands and its rebuilds run on too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<crate::toolchain::Toolchain>,
    /// The major line of Bun the app runs on (decision 0134): `vercel.json`'s `bunVersion`, or, in a preset,
    /// `package.json`'s `engines.bun`, as Vercel chooses between them and `engines.node`. None: Node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bun: Option<u64>,
    /// Whether `bun` is `package.json`'s `engines.bun`, not the config's `bunVersion`, while a deploy that serves files
    /// waits for its functions in `api/` to be found (`settle_bun`); never kept.
    #[serde(skip)]
    pub bun_from_engines: bool,
    /// The system its build runs on in place of the server's own: Ruby's, for a Jekyll or Middleman site (decision
    /// 0158). None: the server's, with the runtime in `toolchain`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<crate::build_system::BuildSystem>,
    /// Its build is not told it is on Vercel: it sees none of `VERCEL` and `VERCEL_ENV`, the other variables Vercel
    /// gives its builds still (decision 0138). Detection sets it for Nitro and Nuxt, whose tools read either, through
    /// std-env, as a reason to build for Vercel's platform (Nitro's preset, `@nuxt/image`'s provider) rather than the
    /// Node server Weft runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off_vercel: bool,
}

/// A hook into a framework's build, which Weft puts in place as Vercel puts its own (decision 0147).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildHook {
    /// Gatsby 4 or later: its build ends by writing `.vercel/output` (its pages, its functions, those it renders on
    /// request) and what its routes are made from, as Vercel's builder plugin does.
    Gatsby,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServiceKind {
    /// Receives HTTP traffic.
    Web,
    /// Runs in the background.
    Worker,
}

/// A long-running process of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    pub name: String,
    pub command: String,
    pub kind: ServiceKind,
}

/// A condition on a route, matched against the request (`has` and `missing` in `vercel.json`, decision 0151).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteCondition {
    /// `header`, `cookie`, `host` or `query`.
    pub field: String,
    pub key: Option<String>,
    /// A regular expression the whole value matches: the value as a string, or its `re`.
    pub value: Option<String>,
    /// The tests a value written as an object asks for (`eq`, `pre`, `gte` and the rest), every one of which it passes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<crate::KeyTest>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conditions {
    pub has: Vec<RouteCondition>,
    pub missing: Vec<RouteCondition>,
}

/// Serve `destination` for requests matching `source`; the URL in the browser does not change. Rewrites
/// apply after the filesystem: a file that exists is served as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rewrite {
    pub source: String,
    pub destination: String,
    pub when: Conditions,
    /// The variables `$NAME` in it may name, filled from the project's at the router (decision 0154).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
}

/// Send the browser to `destination` with `status` (301, 302, 303, 307 or 308). Redirects apply before the
/// filesystem and before rewrites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Redirect {
    pub source: String,
    pub destination: String,
    pub status: u16,
    pub when: Conditions,
    /// The variables `$NAME` in it may name, filled from the project's at the router (decision 0154).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderRule {
    pub source: String,
    pub headers: Vec<(String, String)>,
    pub when: Conditions,
}

/// A schedule, and what runs at each of its times (in UTC) on the server that serves production.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cron {
    /// Said as `path` or `command` beside `schedule`, so a cron from before commands reads as it was written.
    #[serde(flatten)]
    pub task: CronTask,
    pub schedule: String,
}

/// What a cron runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CronTask {
    /// A path of the running app, called with an HTTP GET, as Vercel's crons are (decision 0012).
    Path(String),
    /// A command, run once as `weft run` runs one: in a throwaway copy of production's build, with its variables
    /// (decision 0095).
    Command(String),
}

impl Cron {
    /// A cron calling `path` with GET.
    pub fn path(path: impl Into<String>, schedule: impl Into<String>) -> Self {
        Self { task: CronTask::Path(path.into()), schedule: schedule.into() }
    }

    /// A cron running `command` in a one-off container.
    pub fn command(command: impl Into<String>, schedule: impl Into<String>) -> Self {
        Self { task: CronTask::Command(command.into()), schedule: schedule.into() }
    }
}

impl CronTask {
    /// Its path or command, held to `limit` characters.
    pub fn cut(self, limit: usize) -> Self {
        let cut = |text: String| text.chars().take(limit).collect();
        match self {
            Self::Path(path) => Self::Path(cut(path)),
            Self::Command(command) => Self::Command(cut(command)),
        }
    }
}

/// Settings for the functions whose files match `pattern`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionRule {
    pub pattern: String,
    pub timeout: Option<Duration>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSettings {
    pub sizes: Vec<u32>,
    pub formats: Vec<String>,
    /// The remote images that may be optimised: `remotePatterns`, and `domains` as patterns of their own.
    #[serde(default)]
    pub remote: Vec<crate::remote_images::RemotePattern>,
    pub minimum_cache_ttl: Option<Duration>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UrlStyle {
    /// Serve `/about` for `/about.html`, and redirect the `.html` form.
    pub clean_urls: bool,
    /// `Some(true)` adds a trailing slash, `Some(false)` removes it, `None` leaves URLs alone.
    pub trailing_slash: Option<bool>,
}

/// Which branches deploy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchRules {
    /// Exits 0 to skip a build, as `ignoreCommand` does.
    pub ignore_command: Option<String>,
    /// `false` turns deployments off for every branch.
    pub deployments_enabled: bool,
    /// Per-branch overrides, by branch name or glob.
    pub per_branch: BTreeMap<String, bool>,
}

/// Something in the config that Weft did not apply. The deploy continues and its summary lists these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigWarning {
    /// The file it came from: `vercel.json`.
    pub file: String,
    /// The key or line: `regions`, `functions.api/*.js.memory`.
    pub key: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploySpec {
    pub source: ConfigKind,
    pub build: BuildSettings,
    pub services: Vec<Service>,
    /// In the order they are tried; the first match wins.
    pub redirects: Vec<Redirect>,
    /// In the order they are tried; the first match wins.
    pub rewrites: Vec<Rewrite>,
    pub headers: Vec<HeaderRule>,
    pub url_style: UrlStyle,
    pub crons: Vec<Cron>,
    pub functions: Vec<FunctionRule>,
    pub images: Option<ImageSettings>,
    pub branches: BranchRules,
    pub warnings: Vec<ConfigWarning>,
    /// What a build's `.vercel/output` says to serve, when it made one (decision 0023): its routes decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<crate::build_output::BuildOutput>,
    /// How the image built from `build.dockerfile` runs, once it is built (decision 0077).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<crate::image_config::ImageConfig>,
    /// The functions in the project's `api/` folder, when it has any and Weft's function host is its web process
    /// (decision 0135): the router serves its files beside them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<crate::api_functions::ApiFunctions>,
    /// Its functions in `api/` when they run beside a server made for Vercel, in that server's own process, which
    /// answers every other path (decision 0136). Apart from `api`, so a router from before reads the deploy as the
    /// server alone, which answers everything, and never serves its checkout as files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_in_server: Option<crate::api_functions::ApiFunctions>,
    /// Run-time environment from the config file (`vercel.json`'s top-level `env`), which Vercel gives the deployment's
    /// functions and not its build (decision 0144): over Vercel's own variables, beneath the project's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The other projects of its repository its deploys are told where to reach (`vercel.json`'s `relatedProjects`,
    /// decision 0167), each by Weft's id, its name or the Vercel id it was imported from, as the file names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_projects: Vec<String>,
}

impl DeploySpec {
    /// A spec with nothing set: every field at its default, deployments on.
    pub fn empty(source: ConfigKind) -> Self {
        Self {
            source,
            build: BuildSettings::default(),
            services: Vec::new(),
            redirects: Vec::new(),
            rewrites: Vec::new(),
            headers: Vec::new(),
            url_style: UrlStyle::default(),
            crons: Vec::new(),
            functions: Vec::new(),
            images: None,
            branches: BranchRules { deployments_enabled: true, ..BranchRules::default() },
            warnings: Vec::new(),
            output: None,
            image: None,
            api: None,
            api_in_server: None,
            env: BTreeMap::new(),
            related_projects: Vec::new(),
        }
    }

    /// The project's directory in the checkout, checked again: a deploy spec is read back from disk, and a
    /// root that would leave the checkout is refused.
    pub fn root(&self) -> Result<Option<RootDirectory>, RootDirectoryError> {
        RootDirectory::parse(self.build.root_directory.as_deref().unwrap_or_default())
    }

    /// The service that receives HTTP traffic, if the deploy is an app rather than files.
    pub fn web(&self) -> Option<&Service> {
        self.services.iter().find(|s| s.kind == ServiceKind::Web)
    }

    /// The functions in `api/` the deploy runs, in Weft's function host or beside its own server (decisions 0135, 0136).
    pub fn api_functions(&self) -> Option<&crate::api_functions::ApiFunctions> {
        self.api.as_ref().or(self.api_in_server.as_ref())
    }

    /// Whether its functions in `api/` run in the process of a framework's own server, loaded before it starts
    /// (Next.js, Nuxt, Nitro, SvelteKit, Astro; decision 0137), not in Weft's host for a server made for Vercel.
    pub fn preloads_functions(&self) -> bool {
        self.api_in_server.is_some() && !self.hosted_server()
    }

    /// Whether its web process is Weft's host for a server made for Vercel, on Node or on Bun (decision 0133).
    pub fn hosted_server(&self) -> bool {
        self.web().is_some_and(|web| {
            let command = web.command.strip_prefix("node ").or_else(|| web.command.strip_prefix("bun "));
            command.is_some_and(|rest| rest.starts_with(crate::preset::SERVER_HOST))
        })
    }

    pub fn warn(&mut self, file: &str, key: &str, message: &str) {
        self.warnings.push(ConfigWarning {
            file: file.to_owned(),
            key: key.to_owned(),
            message: message.to_owned(),
        });
    }

    /// Whether a push to `branch` deploys: a per-branch rule wins over the global switch.
    pub fn deploys_branch(&self, branch: &str) -> bool {
        self.branches
            .per_branch
            .iter()
            .find(|(pattern, _)| glob_matches(pattern, branch))
            .map_or(self.branches.deployments_enabled, |(_, enabled)| *enabled)
    }
}

/// `*` matches any run of characters except `/`; `**` matches across `/`. Everything else is literal.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((prefix, rest)) => {
            let Some(text) = text.strip_prefix(prefix) else { return false };
            let (crosses, rest) = rest.strip_prefix('*').map_or((false, rest), |r| (true, r));
            text.char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(text.len()))
                .take_while(|&i| crosses || !text.get(..i).is_some_and(|skipped| skipped.contains('/')))
                .any(|i| text.get(i..).is_some_and(|tail| glob_matches(rest, tail)))
        }
    }
}

#[cfg(test)]
#[path = "deploy_spec_tests.rs"]
mod tests;
