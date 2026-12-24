//! The domain's types as the API writes them, for the OpenAPI document (decision 0110): a contract type that holds one
//! names its shape here (`#[schema(value_type = ...)]`), so the domain needs nothing of OpenAPI. Each shape carries the
//! same serde attributes as the type it stands for, and a test holds the two to the same JSON both ways
//! (`schemas_tests.rs`), so a change to the domain's type that the shape does not follow fails.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// `weft_domain::ProjectBuild`: the settings a project sets for its builds, each set or not.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ProjectBuild)]
pub(crate) struct ProjectBuildShape {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_version: Option<String>,
}

/// `weft_domain::SmokeTest`: how a preview answered `GET /` once its server routed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = SmokeTest)]
pub(crate) struct SmokeTestShape {
    /// The status `GET /` answered with; none when nothing answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// How long it took to answer, or to give up, in milliseconds.
    pub millis: u64,
    /// Why nothing answered, or why there is no screenshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Its screenshot's name, when its server took one: 32 lowercase hexadecimal digits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<String>,
}

/// `weft_domain::MinuteTotals`: what one app did in one minute, or several summed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = MinuteTotals)]
pub(crate) struct MinuteTotalsShape {
    /// Requests answered.
    pub requests: u64,
    /// Answered `1xx` or `2xx`.
    pub ok: u64,
    /// Answered `3xx`.
    pub redirects: u64,
    /// Answered `4xx`.
    pub client_errors: u64,
    /// Answered `5xx`.
    pub server_errors: u64,
    /// Half the answers' heads were ready within this many microseconds.
    pub p50_us: u64,
    /// 95 in 100 were ready within this many.
    pub p95_us: u64,
    /// The bytes of the answers' bodies.
    pub bytes_out: u64,
    /// CPU time the app's processes used, in milliseconds; absent where the runtime cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_ms: Option<u64>,
    /// The most memory its processes held at once, in megabytes; absent where the runtime cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// The fullest of its instances when read, the one nearest its own limit; absent where the runtime cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fullest: Option<FullnessShape>,
}

/// `weft_domain::Fullness`: what one instance of an app held, beside what it was held to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = Fullness)]
pub(crate) struct FullnessShape {
    /// The memory it used without its file cache, in megabytes.
    pub used_mb: u64,
    /// The memory it was held to, in megabytes.
    pub limit_mb: u64,
}

/// `weft_domain::DiskWrites`: what an app's files on its server's disk came to, as measured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = DiskWrites)]
pub(crate) struct DiskWritesShape {
    pub files: u64,
    pub bytes: u64,
    /// Where they are: each file's folder under the app's own root cut to two levels, or the file at the root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<String>,
}

/// `weft_domain::Running`: what a deployment runs, as its build found it (decision 0080).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = Running)]
pub(crate) struct RunningShape {
    pub site: SiteShape,
    /// The Node and package manager its build ran on (decision 0090).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<ToolchainShape>,
    /// A build output's functions by path: `fn`, `api/hello`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<WorkerShape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crons: Vec<CronShape>,
    /// Nothing of it answers visitors: it runs only workers or crons, and its address answers 404.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_site: bool,
}

/// `weft_domain::Site`: what serves a deployment's web requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[schema(as = Site)]
pub(crate) enum SiteShape {
    /// The build's files, served by the router, from the output directory.
    Files {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directory: Option<String>,
    },
    /// A process that answers HTTP.
    Server {
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        framework: Option<String>,
    },
    /// The image built from the project's Dockerfile.
    Image { dockerfile: String },
    /// A build output's routes, files and functions (`.vercel/output`).
    Output,
}

/// `weft_domain::Worker`: a long-running process that takes no web requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = Worker)]
pub(crate) struct WorkerShape {
    pub name: String,
    pub command: String,
}

/// `weft_domain::Cron`: a schedule, and the path it calls or the command it runs at each of its times (UTC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = Cron)]
pub(crate) struct CronShape {
    #[serde(flatten)]
    pub task: CronTaskShape,
    pub schedule: String,
}

/// `weft_domain::CronTask`: a path of the running app, called with GET, or a command run once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = CronTask)]
pub(crate) enum CronTaskShape {
    Path(String),
    Command(String),
}

/// `weft_domain::Toolchain`: the exact runtime a build ran on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = Toolchain)]
pub(crate) struct ToolchainShape {
    /// Node's release: `22.11.0`.
    pub node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager: Option<ManagerVersionShape>,
    /// The Bun release its app runs on beside a package manager that is not Bun (`vercel.json`'s `bunVersion`):
    /// `1.3.4`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bun: Option<String>,
    /// The site program its build ran (Hugo's or Zola's, decision 0157).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<ProgramVersionShape>,
}

/// `weft_domain::ProgramVersion`: the site program a build ran, at its release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ProgramVersion)]
pub(crate) struct ProgramVersionShape {
    pub program: SiteProgramShape,
    /// Its release: `0.19.1`.
    pub version: String,
}

/// `weft_domain::SiteProgram`: a static site generator Weft fetches as it fetches Node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = SiteProgram)]
pub(crate) enum SiteProgramShape {
    Hugo,
    Zola,
}

/// `weft_domain::ManagerVersion`: the package manager a build ran with, at its version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ManagerVersion)]
pub(crate) struct ManagerVersionShape {
    pub tool: ManagerToolShape,
    /// Its release: `9.12.0`.
    pub version: String,
}

/// `weft_domain::ManagerTool`: a package manager that does not come with Node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
#[schema(as = ManagerTool)]
pub(crate) enum ManagerToolShape {
    Pnpm,
    Yarn,
    YarnBerry,
    Bun,
}

#[cfg(test)]
#[path = "schemas_tests.rs"]
mod tests;
