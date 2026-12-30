//! One-off commands (decision 0083): a command run once against a deployment this server has the build of, in a
//! throwaway copy of the build, held as a build command is (a container of its own where builds run in one), with
//! the variables its app was built with, the way to its services (`command_services`) and the server's public identity
//! key, and no `PORT`. An app built from a
//! Dockerfile runs it in a copy of its image's filesystem, as its root, with the image's variables too. What it
//! prints is sent as the process `run:<id>`, redacted with those variables, before its end is reported; the copy is
//! removed then.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use weft_adapter_crypto::IdentityKey;
use weft_application::{redact, secrets};
use weft_contracts::{AssignedJob, IDENTITY_KEY_FILE, IDENTITY_KEY_VARIABLE, Work, run_process};
use weft_domain::{DeploySpec, ImageConfig};
use weft_folders::Owner;
use weft_ports::{CommandRunner, CommandSpec};

use crate::Agent;
use crate::apps::build_logs::BuildLogs;
use crate::apps::{Apps, AsTheApp};
use crate::kept_file::read_if_there;
use crate::work::Worked;

/// What a one-off command needs of the agent: a run's job, or a cron's command on a thread of its own
/// (`cron_commands`, decision 0095).
#[derive(Clone)]
pub(crate) struct OneOff {
    pub(crate) runner: Arc<dyn CommandRunner + Send + Sync>,
    pub(crate) apps: Arc<Apps>,
    pub(crate) data_dir: PathBuf,
    /// A build's time limit, which a one-off command is held to.
    pub(crate) timeout: Duration,
    /// The floor of free disk, under which no command cron starts (decision 0185).
    pub(crate) floor: Arc<crate::disk_floor::FloorWatch>,
    /// Held as a command begins, and while a build here is deleted (`builds_here`).
    pub(crate) deleting: Arc<Mutex<()>>,
}

/// A command that has begun on a build, with the variables it runs with: no build it runs in a copy of is deleted until
/// its log has ended. Only `OneOff::begin` makes one.
pub(crate) struct Begun {
    env: BTreeMap<String, String>,
    /// A variable it is known by among the server's processes, beside its own.
    mark: Option<(String, String)>,
}

impl Begun {
    pub(crate) fn env(&self) -> &BTreeMap<String, String> {
        &self.env
    }

    pub(crate) fn marked(self, name: &str, value: String) -> Self {
        Self { mark: Some((name.to_owned(), value)), ..self }
    }
}

impl Agent {
    /// What runs a one-off command here.
    pub(crate) fn one_off(&self) -> OneOff {
        OneOff {
            runner: Arc::clone(&self.runner),
            apps: Arc::clone(&self.apps),
            data_dir: self.config.data_dir.clone(),
            timeout: self.config.build_timeout,
            floor: Arc::clone(&self.floor),
            deleting: Arc::clone(&self.deleting),
        }
    }

    /// Runs a run job's command: `Ok` when it exited 0; otherwise why not, its exit code in `worked` when it ran to
    /// its end.
    pub(crate) fn run_command(&self, job: &AssignedJob, worked: &mut Worked) -> Result<(), String> {
        let Work::Run { project, revision, command } = &job.work else {
            return Err(format!(
                "this server's agent is Weft {}, which does not know this kind of job: update it, then try again",
                weft_contracts::VERSION
            ));
        };
        let one_off = self.one_off();
        let runs = self.config.data_dir.join("runs");
        let (copy, log) = (runs.join(&job.id), runs.join(format!("{}.log", job.id)));
        let process = run_process(&job.id);
        let begun = one_off
            .begin(project, revision, |logs, env| logs.start_as(&log, project, revision, &process, env))?;
        let ran = one_off.run_in_copy(project, revision, command, &begun, &copy, &log);
        self.apps.build_logs.finish_as(&process);
        let _ = weft_folders::remove(&copy);
        let ended = ran.map_err(|why| redact(&why, secrets(begun.env())))?;
        worked.exit_code = ended.exit_code.filter(|_| !ended.timed_out);
        match worked.exit_code {
            Some(0) => Ok(()),
            Some(code) => Err(format!("the command exited with code {code}")),
            None if ended.timed_out => Err(format!(
                "the command ran out of time after {} and was stopped",
                minutes(self.config.build_timeout)
            )),
            None => Err("the command was stopped before it ended".to_owned()),
        }
    }
}

impl OneOff {
    /// Begins a command on the build of `revision`, whose log `start` starts, in a turn no build is deleted in: either
    /// the build stays until that log has ended, or it is gone whole by now and `run_in_copy` finds none.
    pub(crate) fn begin(
        &self,
        project: &str,
        revision: &str,
        start: impl FnOnce(&BuildLogs, &BTreeMap<String, String>) -> Result<(), String>,
    ) -> Result<Begun, String> {
        let _nothing_deleted = self.deleting.lock().unwrap_or_else(PoisonError::into_inner);
        let env = self.env(project, revision);
        start(&self.apps.build_logs, &env)?;
        Ok(Begun { env, mark: None })
    }

    /// The variables the app runs with, as this server kept them when it built the deployment, and the server's
    /// public identity key; no `PORT`, since a run serves nothing.
    fn env(&self, project: &str, revision: &str) -> BTreeMap<String, String> {
        let mut env = self.apps.env(project, revision);
        if let Ok(key) = IdentityKey::kept_at(&self.data_dir.join(IDENTITY_KEY_FILE)) {
            env.insert(IDENTITY_KEY_VARIABLE.to_owned(), key.jwk());
        }
        env
    }

    /// Runs `command` in a throwaway copy of the build of `revision` at `copy`, with what it has `begun` with over
    /// Vercel's variables, what it prints going to `log`; the caller removes the copy.
    pub(crate) fn run_in_copy(
        &self,
        project: &str,
        revision: &str,
        command: &str,
        begun: &Begun,
        copy: &Path,
        log: &Path,
    ) -> Result<weft_ports::CommandOutcome, String> {
        // Vercel's variables beneath the app's own, as its processes have them (decision 0139); the caller's log
        // redaction reads the app's own alone, since none of Vercel's is a secret.
        let mut env = begun.env.clone();
        crate::vercel_vars::under(&self.data_dir, project, revision, &mut env);
        env.extend(begun.mark.clone());
        let env = &env;
        let builds = self.data_dir.join("builds").join(project);
        let build = builds.join(revision);
        let kept = builds.join(format!("{revision}.deploy.json"));
        let held = read_if_there(&kept).map_err(|error| {
            format!("this server cannot read {}, which says how the app runs: {error}", kept.display())
        })?;
        // Without its spec it is only what is left of one, as where the agent stopped while it deleted it.
        let Some(held) = held.filter(|_| build.is_dir()) else {
            return Err(format!(
                "this server no longer has the build of {revision}: run the command against a newer deployment"
            ));
        };
        let spec: Option<DeploySpec> = serde_json::from_slice(&held).ok();
        let root = spec.as_ref().map(DeploySpec::root).transpose().map_err(|e| e.to_string())?.flatten();
        let image = spec.as_ref().and_then(|spec| spec.image.as_ref());
        // The image's own `sh` runs the command, as `docker run --entrypoint sh` would: one with none cannot.
        if image.is_some()
            && std::fs::symlink_metadata(build.join(ImageConfig::ROOTFS).join("bin/sh")).is_err()
        {
            return Err("the app's image has no /bin/sh to run the command with".to_owned());
        }
        let toolchain = crate::toolchains::folders(self.apps.toolchains(), spec.as_ref())?;
        copy_build(&build, copy)?;
        let image_root = image.map(|_| copy.join(ImageConfig::ROOTFS));
        let (dir, env): (PathBuf, Vec<(String, String)>) = match (image, &image_root) {
            (Some(image), Some(rootfs)) => {
                (rootfs.join(image.working_dir().trim_start_matches('/')), image_env(image, env))
            }
            _ => (
                root.map_or_else(|| copy.to_path_buf(), |root| copy.join(root.as_str())),
                env.clone().into_iter().collect(),
            ),
        };
        // As the build's commands found them: `weft run -- prisma migrate deploy` runs the dependency's program.
        let programs = if image.is_some() { Vec::new() } else { weft_ports::dependency_programs(&dir, copy) };
        let spec = CommandSpec {
            command,
            dir: &dir,
            checkout: copy,
            env: &env,
            timeout: self.timeout,
            output: Some(log),
            wrapper: None,
            home: None,
            image_root: image_root.as_deref(),
            system_root: None,
            toolchain: &toolchain,
            programs: &programs,
            reach: &[],
            services: None,
        };
        let as_the_app =
            AsTheApp { apps: &self.apps, runner: &*self.runner, project, revision, production: None };
        as_the_app.run(&spec).map_err(|e| e.to_string())
    }
}

/// An image app's variables, as it runs with them: a `PATH`, the image's own, then the app's, which win.
fn image_env(image: &ImageConfig, app: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = vec![("PATH".to_owned(), ImageConfig::PATH.to_owned())];
    for (key, value) in image.env.iter().cloned().chain(app.clone()) {
        all.retain(|(k, _)| *k != key);
        all.push((key, value));
    }
    all
}

/// A copy of `build` at `copy`, sharing its blocks where the filesystem can, its owners, modes and links kept. The app
/// may be running in the build, and swap a folder in it for a link while it is copied: nothing is read through one.
pub(crate) fn copy_build(build: &Path, copy: &Path) -> Result<(), String> {
    copy.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| weft_folders::remove(copy))
        .map_err(|e| format!("cannot make a folder for the run's copy of the build: {e}"))?;
    weft_folders::copy(build, copy, Owner::Kept).map_err(|e| {
        let _ = weft_folders::remove(copy);
        format!("cannot copy the build to run the command in: {e}")
    })
}

/// Removes what runs left in `<data>/runs` when the agent before this one stopped mid-run: each run's copy of a build
/// and its log, which no agent sends once the one that started it is gone (the run's container goes as the runner
/// starts).
pub(crate) fn clear_runs(data_dir: &Path) {
    for left in std::fs::read_dir(data_dir.join("runs")).into_iter().flatten().flatten() {
        drop(weft_folders::remove(&left.path()));
    }
}

/// A time limit in the words a person reads it in.
pub(crate) fn minutes(limit: Duration) -> String {
    match limit.as_secs() {
        60 => "a minute".to_owned(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}

#[cfg(test)]
#[path = "one_off_tests.rs"]
mod tests;
