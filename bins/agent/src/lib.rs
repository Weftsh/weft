//! The agent: claims jobs from the control plane and runs them on this server.
//!
//! One job at a time. While a build runs, a side thread renews its lease well before it runs out; if the
//! control plane says the lease is gone (another server took the job over), the result is not reported,
//! since the control plane would refuse it (`specs/tla/JobLease.tla`).

mod client;
pub mod config;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::VercelJson;
use weft_adapter_fs::FsRepo;
use weft_adapter_git::GitSource;
use weft_adapter_process::ShellRunner;
use weft_application::{BuildRequest, BuildTools, run_build};
use weft_contracts::{ApiError, AssignedJob, ErrorCode, Work};
use weft_domain::RepoRef;
use weft_ports::{CommandRunner, ConfigSource, RepoFiles, Source};

use crate::client::Client;
pub use crate::config::Config;

/// What one turn of the loop did with a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub job: String,
    pub outcome: Result<(), String>,
    /// False when the lease was lost while working, so the control plane already gave the job to another server.
    pub reported: bool,
}

pub struct Agent {
    config: Config,
    client: Client,
    source: Box<dyn Source + Send + Sync>,
    runner: Box<dyn CommandRunner + Send + Sync>,
}

impl std::fmt::Debug for Agent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agent").field("config", &self.config).finish_non_exhaustive()
    }
}

const CONFIGS: [&dyn ConfigSource; 2] = [&VercelJson, &Procfile];

impl Agent {
    pub fn new(
        config: Config,
        source: Box<dyn Source + Send + Sync>,
        runner: Box<dyn CommandRunner + Send + Sync>,
    ) -> Self {
        let client = Client::new(&config.control_plane, &config.token, config.server.as_str());
        Self { config, client, source, runner }
    }

    /// The agent as it runs on a server: code from git, commands through `sh`.
    pub fn standard(config: Config) -> Self {
        let source = Box::new(GitSource::new(config.git_base.clone()));
        Self::new(config, source, Box::new(ShellRunner))
    }

    /// Claims one job and runs it. `None` when there was nothing to do.
    pub fn run_once(&self) -> Result<Option<Done>, ApiError> {
        let Some(job) = self.client.claim()? else { return Ok(None) };
        let lost = AtomicBool::new(false);
        let finished = AtomicBool::new(false);
        let outcome = std::thread::scope(|scope| {
            scope.spawn(|| self.keep_renewing(&job, &finished, &lost));
            let outcome = self.work(&job);
            finished.store(true, Ordering::SeqCst);
            outcome
        });
        if lost.load(Ordering::SeqCst) {
            return Ok(Some(Done { job: job.id, outcome, reported: false }));
        }
        match self.client.report(&job.id, &outcome) {
            Ok(()) => Ok(Some(Done { job: job.id, outcome, reported: true })),
            Err(error) if error.code == ErrorCode::Conflict => {
                Ok(Some(Done { job: job.id, outcome, reported: false }))
            }
            Err(error) => Err(error),
        }
    }

    /// Runs jobs until the process is stopped, waiting `poll` between empty claims and after errors.
    pub fn run_forever(&self) {
        loop {
            match self.run_once() {
                Ok(Some(done)) => eprintln!("job {}: {}", done.job, describe(&done)),
                Ok(None) => std::thread::sleep(self.config.poll),
                Err(error) => {
                    eprintln!("{}", error.message);
                    std::thread::sleep(self.config.poll);
                }
            }
        }
    }

    fn work(&self, job: &AssignedJob) -> Result<(), String> {
        let Work::Build { project, revision, repo, branch, commit } = &job.work;
        let repo = RepoRef::parse(repo).map_err(|e| e.to_string())?;
        let workdir = self.config.data_dir.join("builds").join(project).join(revision);
        fresh(&workdir).map_err(|e| format!("cannot prepare {}: {e}", workdir.display()))?;
        let open = |dir: &Path| -> Box<dyn RepoFiles> { Box::new(FsRepo::new(dir)) };
        let tools =
            BuildTools { source: &*self.source, runner: &*self.runner, open: &open, configs: &CONFIGS };
        let request = BuildRequest {
            repo: &repo,
            branch,
            commit: commit.as_deref(),
            workdir: &workdir,
            timeout: self.config.build_timeout,
        };
        run_build(&request, &tools).result
    }

    /// Renews the lease every third of its length until the work is done, or the lease is lost.
    fn keep_renewing(&self, job: &AssignedJob, finished: &AtomicBool, lost: &AtomicBool) {
        let every =
            Duration::from_millis(job.lease_seconds.saturating_mul(1000) / 3).max(Duration::from_millis(100));
        let tick = Duration::from_millis(50).min(every);
        let mut waited = Duration::ZERO;
        while !finished.load(Ordering::SeqCst) {
            std::thread::sleep(tick);
            waited += tick;
            if waited < every {
                continue;
            }
            waited = Duration::ZERO;
            // A failed call is tried again next tick; only an explicit "not yours" ends the renewing.
            if let Err(error) = self.client.renew(&job.id)
                && error.code == ErrorCode::Conflict
            {
                lost.store(true, Ordering::SeqCst);
                return;
            }
        }
    }
}

/// An empty directory at `path`, whatever was there before.
fn fresh(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    std::fs::create_dir_all(path)
}

fn describe(done: &Done) -> String {
    let what = match &done.outcome {
        Ok(()) => "built".to_owned(),
        Err(reason) => format!("failed: {reason}"),
    };
    if done.reported { what } else { format!("{what} (not reported: the lease was lost)") }
}
