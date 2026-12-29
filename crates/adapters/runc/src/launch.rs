//! Making a container: its bundle (an empty root, its output file, an image app's filesystem), the network made for
//! it (`isolation`), its `config.json`, and its engine run on it, detached.

use std::fs::File;
use std::io::{Error, ErrorKind};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use weft_os::{output, status_within};
use weft_ports::ProcessSpec;

use crate::config::{self, Launch, NOBODY, fingerprint};
use crate::isolation::{self, Joined};
use crate::runtime::RuncRuntime;
use crate::{cli, held_to, limits, network};

impl RuncRuntime {
    /// Makes the container and starts it, detached.
    pub(crate) fn make(&self, spec: &ProcessSpec) -> Result<(), String> {
        let bundle = self.bundle(&spec.id);
        self.prepare(spec)?;
        // Its network, joined to the server's before its container is made to join it, and ended if the container
        // was not started.
        let joined = Some(isolation::for_app(self, spec).inspect_err(|_| network::disconnect(&bundle))?);
        let ran = self.run(spec, joined.as_ref());
        if ran.is_err() {
            network::disconnect(&bundle);
        }
        ran?;
        held_to::remember(self, &spec.id, spec.limits)
            .and_then(|()| std::fs::write(self.record(&spec.id), fingerprint(spec)))
            .map_err(|e| e.to_string())
    }

    /// Its bundle's empty root, its output file and, for an image app, its filesystem, ready to run.
    pub(crate) fn prepare(&self, spec: &ProcessSpec) -> Result<(), String> {
        let rootfs = self.bundle(&spec.id).join("rootfs");
        // A network an earlier container under this id kept goes with its bundle, never left running unnamed.
        network::disconnect(&self.bundle(&spec.id));
        weft_folders::remove(&self.bundle(&spec.id))
            .and_then(|()| std::fs::create_dir_all(&rootfs))
            // The container's `/`: one anyone may pass through, whatever the agent's umask made it.
            .and_then(|()| std::fs::set_permissions(&rootfs, std::fs::Permissions::from_mode(0o755)))
            .and_then(|()| self.host.link(&rootfs))
            .and_then(|()| File::create(self.log(&spec.id)).map(drop))
            // A service has no build.
            .and_then(|()| match &spec.service {
                Some(_) => crate::services::ready(self, spec),
                None => crate::builds::hand_to_its_app(spec, &self.build_of(spec), self.host.root),
            })
            .and_then(|()| crate::image::ready(self, spec))
            .map_err(|e| format!("cannot prepare its container: {e}"))
    }

    /// Writes its `config.json`, joining the network made for it, and has its engine run it.
    fn run(&self, spec: &ProcessSpec, joined: Option<&Joined>) -> Result<(), String> {
        let log = self
            .write_config(spec, joined)
            // runc gives the container's user its output file (it hands a process its own stdio), which is what
            // lets the wrapper open it again inside, at `OUTPUT`. runsc gives it to root, and the app keeps the output
            // it is handed.
            .and_then(|()| File::options().append(true).open(self.log(&spec.id)))
            .map_err(|e| format!("cannot prepare its container: {e}"))?;
        let errors = log.try_clone().map_err(|e| e.to_string())?;
        let program = self.oci.engine.program();
        let said = || output::tail(&self.log(&spec.id));
        let mut command = self.run_command(spec, joined);
        let ran = made_within(command.stdout(log).stderr(errors), program, cli::MAKING, said)?;
        if !ran.success() {
            drop(self.call(["delete", "--force", &spec.id]));
            let said = said();
            return Err(if said.is_empty() { format!("{program} exited with {ran}") } else { said });
        }
        Ok(())
    }

    /// What has its engine run the container, detached, from its bundle: started inside the network made for it,
    /// where it joins that by being started there.
    pub(crate) fn run_command(&self, spec: &ProcessSpec, joined: Option<&Joined>) -> Command {
        // Under a umask of 022, whatever the agent's: the folders runc makes for mount points (`/etc`, the
        // build's parents) must be ones the app's user can pass through. An image app inherits its open files'.
        let raise = crate::image::open_files(&self.host, spec).map(|n| format!(" && ulimit -Sn {n}"));
        // runsc run rootless makes no cgroup: the shell makes the container's, holds it and enters it first.
        let held = match &self.cgroups {
            Ok(parent) if self.oci.makes_no_cgroup() => {
                format!(
                    " && {}",
                    limits::entered(&format!("{parent}/{}", spec.id), spec.limits, self.host.swap)
                )
            }
            _ => String::new(),
        };
        let mut command = Command::new("sh");
        // nosemgrep: shell-script-built-from-values -- formats a number, and words `limits::entered` quotes whole
        command
            .args(["-c", &format!("umask 022{}{held} && exec \"$0\" \"$@\"", raise.unwrap_or_default())])
            .args(isolation::entering(joined))
            .args(self.oci.to_run())
            .args(["run", "--detach", "--bundle"])
            .arg(self.bundle(&spec.id))
            .arg(&spec.id)
            .stdin(Stdio::null());
        command
    }

    /// Who the container's process runs as inside: for a rootful container the owner of its build, or of a service's data
    /// folder (never root), for a rootless one the root of pasta's user namespace, which is the agent's own user, and so owns its build: under
    /// runc and gVisor alike, whose kernel sees the build's files as that root's, as runsc started there does.
    pub(crate) fn user_for(&self, spec: &ProcessSpec) -> (u32, u32) {
        match self.service_of(spec) {
            _ if !self.host.root => (0, 0),
            Some(service) => owner(&service.data.on_server),
            None => owner(&self.build_of(spec)),
        }
    }

    /// Writes the container's `config.json` into its bundle, as `spec` says it runs now, joining the network made for
    /// it.
    pub(crate) fn write_config(&self, spec: &ProcessSpec, joined: Option<&Joined>) -> std::io::Result<()> {
        let bundle = self.bundle(&spec.id);
        let user = self.user_for(spec);
        let launch = Launch {
            spec,
            host: &self.host,
            cgroup: self.cgroups.as_ref().ok().map(|parent| format!("{parent}/{}", spec.id)),
            user,
            passed: &self.passed,
            certificates: &self.certificates,
            output: &self.log(&spec.id),
            criu: &bundle.join(crate::snapshot::OPTIONS),
            gvisor: self.oci.engine.gvisor(),
            network: joined,
        };
        let config = match (self.service_of(spec), &spec.image) {
            (Some(service), _) => self.pinned(spec, crate::services::config(&launch, &service)),
            (None, Some(image)) => crate::image::config(&launch, image),
            (None, None) => self.pinned(spec, config::config(&launch, &bundle.join("rootfs"))),
        };
        let json = serde_json::to_vec_pretty(&config)?;
        std::fs::write(bundle.join("config.json"), json)
    }
}

/// Has `command` run `program`, which makes or restores a container and prints to a file, and answers how it ended.
/// Stopped at `limit`, the error holds what `said` finds had been printed by then (`cut_short`).
pub(crate) fn made_within(
    command: &mut Command,
    program: &str,
    limit: Duration,
    said: impl FnOnce() -> String,
) -> Result<ExitStatus, String> {
    status_within(command, limit).map_err(|e| cut_short(program, &e, said))
}

/// What is told of `program` when `error` came in place of how it ended. Of one stopped at its limit that is also what
/// `said` finds it had printed to a file by then, as it is of one that fails, before the line that says again that it
/// was stopped: a pull request's comment shows only the first line of a failure, and a list of failures only the last.
pub(crate) fn cut_short(program: &str, error: &Error, said: impl FnOnce() -> String) -> String {
    // One that could not be run at all printed nothing: what is there is an earlier one's.
    let said = if error.kind() == ErrorKind::TimedOut { said() } else { String::new() };
    let why = error.to_string();
    if said.is_empty() {
        return format!("cannot run {program}: {why}");
    }
    // Where the error holds what was printed to a pipe, it says already first and last that it was stopped.
    let (first, stopped) = why.rsplit_once('\n').unwrap_or((&why, &why));
    format!("cannot run {program}: {first}\n{said}\n{stopped}")
}

/// Who owns a build, or a service's data folder: what runs in it runs as them, and never as root.
fn owner(folder: &Path) -> (u32, u32) {
    match std::fs::metadata(folder) {
        Ok(meta) if meta.uid() != 0 => (meta.uid(), meta.gid()),
        _ => NOBODY,
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
