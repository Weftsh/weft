//! What a deployment runs, as its build found it (decision 0080): read-only, for a person to see at a glance. Its
//! site (the files the router serves, a process that answers HTTP, the image a Dockerfile builds, or a build output's
//! routes), the runtime its build ran on, the functions a build output holds, its other processes and its cron jobs. Its background jobs are
//! whatever the app queues while it runs, so they are not here.

use serde::{Deserialize, Serialize};

use crate::deploy_spec::{Cron, DeploySpec, ServiceKind};
use crate::serves::Serves;
use crate::toolchain::Toolchain;

/// The most of each list a deployment keeps: what an agent says is held to it, so a report stays small.
pub const RUNNING_LIST_LIMIT: usize = 200;
/// The longest a name, a command or a path is kept, in characters.
const TEXT_LIMIT: usize = 300;

/// What serves a deployment's web requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Site {
    /// The build's files, served by the router, from the output directory (the project's directory when none).
    Files {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directory: Option<String>,
    },
    /// A process that answers HTTP: the framework's own server, or a Procfile's or platform.json's web process.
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

/// A long-running process that takes no web requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worker {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
    pub site: Site,
    /// The Node and package manager its build ran on, which its app runs on (decision 0090): none for an image, a
    /// repository with no `package.json`, or a build from before Weft provided runtimes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<Toolchain>,
    /// A build output's functions by path, as `functions/<path>.func` names them (`fn`, `api/hello`), or those in
    /// `api/` by path without their extension (`api/users/[id]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<Worker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crons: Vec<Cron>,
    /// Nothing of it answers visitors: it runs only workers or crons (decision 0206), and its address answers as one
    /// with no app. `site` still says what was built.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_site: bool,
}

impl Running {
    /// What a build that followed `spec` runs. A Dockerfile's image wins, then a build output, then a web process;
    /// with none of them the router serves the build's files.
    pub fn of(spec: &DeploySpec) -> Self {
        let folder = spec.build.output_directory.clone().map(String::from);
        let site = if let Some(dockerfile) = &spec.build.dockerfile {
            Site::Image { dockerfile: dockerfile.clone() }
        } else if spec.output.is_some() {
            Site::Output
        } else if spec.api.is_some() {
            // The router serves its files; its web process is the host of its functions in `api/` (decision 0135).
            Site::Files { directory: folder }
        } else if let Some(web) = spec.web() {
            Site::Server { command: web.command.clone(), framework: spec.build.framework.clone() }
        } else {
            Site::Files { directory: folder }
        };
        let workers = spec.services.iter().filter(|s| s.kind == ServiceKind::Worker);
        Self {
            site,
            toolchain: spec.build.toolchain.filter(|_| spec.build.dockerfile.is_none()),
            functions: match (&spec.output, spec.api_functions()) {
                (Some(output), _) => output.functions.clone(),
                (None, Some(api)) => api.functions.iter().map(|function| function.name.clone()).collect(),
                (None, None) => Vec::new(),
            },
            workers: workers.map(|s| Worker { name: s.name.clone(), command: s.command.clone() }).collect(),
            crons: spec.crons.clone(),
            no_site: spec.serves() == Serves::Nothing,
        }
        .bounded()
    }

    /// Held to what a deployment keeps: each list to `RUNNING_LIST_LIMIT`, each text to 300 characters. What an
    /// agent says passes through this before it is kept, so a misbehaving one cannot fill the store.
    pub fn bounded(self) -> Self {
        let cut = |text: String| text.chars().take(TEXT_LIMIT).collect::<String>();
        let site = match self.site {
            Site::Files { directory } => Site::Files { directory: directory.map(cut) },
            Site::Server { command, framework } => {
                Site::Server { command: cut(command), framework: framework.map(cut) }
            }
            Site::Image { dockerfile } => Site::Image { dockerfile: cut(dockerfile) },
            Site::Output => Site::Output,
        };
        Self {
            site,
            toolchain: self.toolchain,
            functions: self.functions.into_iter().take(RUNNING_LIST_LIMIT).map(cut).collect(),
            workers: (self.workers.into_iter().take(RUNNING_LIST_LIMIT))
                .map(|w| Worker { name: cut(w.name), command: cut(w.command) })
                .collect(),
            crons: (self.crons.into_iter().take(RUNNING_LIST_LIMIT))
                .map(|c| Cron { task: c.task.cut(TEXT_LIMIT), schedule: cut(c.schedule) })
                .collect(),
            no_site: self.no_site,
        }
    }
}

#[cfg(test)]
#[path = "running_tests.rs"]
mod tests;
