//! One-off commands (decision 0083): a command run once against a deployment this server has the build of, in a
//! throwaway copy of the build, held as a build command is (a container of its own where builds run in one), with
//! the variables its app was built with and the server's public identity key, and no `PORT`. An app built from a
//! Dockerfile runs it in a copy of its image's filesystem, as its root, with the image's variables too. What it
//! prints is sent as the process `run:<id>`, redacted with those variables, before its end is reported; the copy is
//! removed then.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use weft_adapter_crypto::IdentityKey;
use weft_application::{redact, secrets};
use weft_contracts::{AssignedJob, IDENTITY_KEY_FILE, IDENTITY_KEY_VARIABLE, Work, run_process};
use weft_domain::{DeploySpec, ImageConfig};
use weft_ports::CommandSpec;

use crate::Agent;
use crate::work::Worked;

impl Agent {
    /// Runs a run job's command: `Ok` when it exited 0; otherwise why not, its exit code in `worked` when it ran to
    /// its end.
    pub(crate) fn run_command(&self, job: &AssignedJob, worked: &mut Worked) -> Result<(), String> {
        let Work::Run { project, revision, command } = &job.work else {
            return Err("not a run".to_owned());
        };
        let env = self.run_env(project, revision);
        let runs = self.config.data_dir.join("runs");
        let (copy, log) = (runs.join(&job.id), runs.join(format!("{}.log", job.id)));
        let process = run_process(&job.id);
        self.apps.build_logs.start_as(&log, project, revision, &process, &env)?;
        let ran = self.run_in_copy(project, revision, command, &env, &copy, &log);
        self.apps.build_logs.finish_as(&process);
        let _ = std::fs::remove_dir_all(&copy);
        let ended = ran.map_err(|why| redact(&why, secrets(&env)))?;
        worked.exit_code = ended.exit_code.filter(|_| !ended.timed_out);
        match worked.exit_code {
            Some(0) => Ok(()),
            Some(code) => Err(format!("the command exited with code {code}")),
            None if ended.timed_out => Err(format!(
                "the command ran out of time after {} and was stopped",
                minutes(self.config.build_timeout.as_secs())
            )),
            None => Err("the command was stopped before it ended".to_owned()),
        }
    }

    /// The variables the app runs with, as this server kept them when it built the deployment, and the server's
    /// public identity key; no `PORT`, since a run serves nothing.
    fn run_env(&self, project: &str, revision: &str) -> BTreeMap<String, String> {
        let mut env = self.apps.env(project, revision);
        if let Ok(key) = IdentityKey::kept_at(&self.config.data_dir.join(IDENTITY_KEY_FILE)) {
            env.insert(IDENTITY_KEY_VARIABLE.to_owned(), key.jwk());
        }
        env
    }

    fn run_in_copy(
        &self,
        project: &str,
        revision: &str,
        command: &str,
        env: &BTreeMap<String, String>,
        copy: &Path,
        log: &Path,
    ) -> Result<weft_ports::CommandOutcome, String> {
        let builds = self.config.data_dir.join("builds").join(project);
        let build = builds.join(revision);
        if !build.is_dir() {
            return Err(format!(
                "this server no longer has the build of {revision}: run the command against a newer deployment"
            ));
        }
        let spec: Option<DeploySpec> = std::fs::read(builds.join(format!("{revision}.deploy.json")))
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok());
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
        let spec = CommandSpec {
            command,
            dir: &dir,
            checkout: copy,
            env: &env,
            timeout: self.config.build_timeout,
            output: Some(log),
            wrapper: None,
            home: None,
            image_root: image_root.as_deref(),
            toolchain: &toolchain,
        };
        self.runner.run(&spec).map_err(|e| e.to_string())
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

/// A copy of `build` at `copy`, sharing its blocks where the filesystem can (`--reflink=auto`), its owners, modes
/// and links kept.
pub(crate) fn copy_build(build: &Path, copy: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(copy);
    let made = copy.parent().map_or(Ok(()), std::fs::create_dir_all);
    made.map_err(|e| format!("cannot make a folder for the run's copy of the build: {e}"))?;
    let status = std::process::Command::new("cp")
        .args(["-a", "--reflink=auto", "--"])
        .arg(build)
        .arg(copy)
        .status()
        .map_err(|e| format!("cannot copy the build to run the command in: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        let _ = std::fs::remove_dir_all(copy);
        Err(format!("cannot copy the build to run the command in: cp {status}"))
    }
}

/// A time limit in the words a person reads it in.
fn minutes(seconds: u64) -> String {
    match seconds {
        60 => "a minute".to_owned(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}

#[cfg(test)]
#[path = "one_off_tests.rs"]
mod tests;
