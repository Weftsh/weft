//! A build's commands, each in a container of its own (decision 0062), made as an app's is (`config`): the
//! system's programs, a few files of `/etc` and the language runtimes read-only, its own checkout read-write at
//! `/weft/build`, where every build is (decision 0156), and a `/tmp` of its own on the server's disk; its home is the
//! project's build cache (decision 0079), read-write at the path it has on the server, where package managers keep
//! what they fetch, or that `/tmp` when it is given none. Not `/etc/weft` (the agent's token), not the agent's data,
//! not another build or app, not the server's other processes; no capabilities and no new privileges. A network of
//! its own (`isolation`), which reaches the internet, as an install needs, and on the server's loopback only the proxy
//! the agent's settings name and what the command is handed (`reach`): no app, nothing else the server keeps there.
//! With a cgroup (the agent is root), each command is held to `AppLimits::BUILD`, and runs as nobody, who is given
//! the checkout first; an agent that is not root runs it in a user namespace of its own user.
//!
//! The command itself is run by another `CommandRunner` (the agent's own, `weft-adapter-process`), handed the line
//! that starts the container as a `wrapper`: that runner writes the log, keeps the tail and names the command as the
//! repository wrote it. This one stops the container at the command's time limit, with everything in it.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use serde_json::{Value, json};
use weft_domain::AppLimits;
use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandSpec, ProcessSpec};

use crate::cli::{self, Engine, Oci, quote};
use crate::config::{self, Common, NOBODY};
use crate::delegation;
use crate::host::{self, Host};
use crate::isolation::{self, Forwards};
use crate::{network, roots, seen};

/// The container's first process: runs the command (`$1`) and, when it fails in a cgroup that stopped a process
/// for its memory, says so after its output, naming the limit (`$2`, given only when the build is held to one).
/// The container sees its own cgroup as `/sys/fs/cgroup`: `memory.events` on cgroup v2, `memory.oom_control` on v1.
/// Errors join the output first: runc in the foreground copies a container's output and errors through two pipes,
/// whose lines would otherwise interleave by chance.
const WRAPPER: &str = "exec 2>&1
sh -c \"$1\"
status=$?
if [ \"$status\" -ne 0 ] && [ -n \"$2\" ] &&
   grep -qs '^oom_kill [1-9]' /sys/fs/cgroup/memory.events /sys/fs/cgroup/memory/memory.oom_control; then
  echo \"It used all of the $2 MB of memory a build may use, and was stopped.\"
fi
exit \"$status\"";

/// How long past its time limit the runner underneath is given: the container is stopped at the limit, and this
/// only ends a runner that would otherwise wait for something that will not come.
const BACKSTOP: Duration = Duration::from_secs(10);

pub struct BuildContainers {
    /// `state` (what runc knows), `bundles` (each container's `config.json` and empty root) and `scratch` (each
    /// one's `/tmp`), all removed as each command ends.
    dir: PathBuf,
    host: Host,
    /// The cgroup each command's own is made in, which holds it to its limits, or why there is none.
    cgroups: Result<String, String>,
    passed: Vec<(String, String)>,
    certificates: Vec<PathBuf>,
    pub(crate) limits: AppLimits,
    inner: Box<dyn CommandRunner + Send + Sync>,
    next: AtomicU64,
    /// Its engine, runc or gVisor's runsc (decision 0107).
    pub(crate) oci: Oci,
}

impl std::fmt::Debug for BuildContainers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuildContainers").field("dir", &self.dir).field("cgroups", &self.cgroups).finish()
    }
}

impl BuildContainers {
    /// Runs each command in a container made in `dir` (created if missing), its cgroup under `<cgroups>/builds`
    /// when the agent is root, and under `builds` in the cgroup systemd handed it otherwise, by `inner`. A container
    /// an earlier agent left (it stopped mid-build) is removed with its network: that build's lease runs out and it is
    /// built again. Fails when runc cannot be run here.
    pub fn new(
        dir: impl Into<PathBuf>,
        cgroups: &str,
        inner: Box<dyn CommandRunner + Send + Sync>,
    ) -> std::io::Result<Self> {
        Self::with_engine(dir, cgroups, inner, Engine::Runc)
    }

    /// The same, each container made by `engine` (decision 0107). Fails when that cannot be run here.
    pub fn with_engine(
        dir: impl Into<PathBuf>,
        cgroups: &str,
        inner: Box<dyn CommandRunner + Send + Sync>,
        engine: Engine,
    ) -> std::io::Result<Self> {
        let dir = dir.into();
        cli::usable(&engine, cgroups)?;
        for folder in ["state", "bundles", "scratch"] {
            std::fs::create_dir_all(dir.join(folder))?;
        }
        let host = Host::probe(&dir);
        let (passed, certificates) = host::passed();
        let oci = Oci { engine, state: cli::state(&dir), rootless: !host.root };
        let runner = Self {
            cgroups: delegation::parent(&host, cgroups.trim_end_matches('/'), "/builds"),
            host,
            passed,
            certificates,
            limits: AppLimits::BUILD,
            inner,
            next: AtomicU64::new(0),
            oci,
            dir,
        };
        match runner.oci.list_at_start() {
            Ok(left) => {
                for id in left.into_keys() {
                    drop(runner.oci.call(&["delete", "--force", &id]));
                }
            }
            // One left by the agent before runs on, holding what it holds: no reason to build outside containers.
            Err(why) => eprintln!("a build the agent before this one left may still run: {why}"),
        }
        for folder in ["bundles", "scratch"] {
            for left in std::fs::read_dir(runner.dir.join(folder))?.flatten() {
                network::disconnect(&left.path());
                drop(std::fs::remove_dir_all(left.path()));
            }
        }
        Ok(runner)
    }

    /// Whether each command is held to its limits, and why not: an agent that is neither root nor handed a cgroup
    /// of its own cannot.
    pub fn limits(&self) -> Result<(), String> {
        self.cgroups.as_ref().map(drop).map_err(Clone::clone)
    }

    /// Runs one command that says a word, in a checkout of its own: whether builds can run in containers here at
    /// all. Answers why not when they cannot.
    pub fn check(&self) -> Result<(), String> {
        let checkout = self.dir.join("check");
        drop(std::fs::remove_dir_all(&checkout));
        std::fs::create_dir_all(&checkout)
            .and_then(|()| std::fs::set_permissions(&checkout, std::fs::Permissions::from_mode(0o755)))
            .map_err(|e| format!("cannot make its folder: {e}"))?;
        let spec = CommandSpec {
            command: crate::check::CHECK,
            dir: &checkout,
            checkout: &checkout,
            env: &[],
            timeout: Duration::from_secs(30),
            output: None,
            wrapper: None,
            home: None,
            image_root: None,
            system_root: None,
            toolchain: &[],
            programs: &[],
            reach: &[],
        };
        let ran = self.run(&spec);
        drop(std::fs::remove_dir_all(&checkout));
        match ran {
            Ok(outcome) if outcome.succeeded && outcome.output_tail == "weft-check" => Ok(()),
            Ok(outcome) => Err(crate::check::unheard(&self.oci.engine, "build", &outcome.output_tail)),
            Err(error) => Err(error.reason),
        }
    }

    /// Its bundle (an empty root, and a `config.json` joining the network made for it) and its `/tmp`, made for `user`,
    /// and what starts its engine inside that network, where it is started there (`isolation::entering`).
    fn prepare(
        &self,
        id: &str,
        spec: &CommandSpec<'_>,
        user: (u32, u32),
    ) -> Result<(PathBuf, PathBuf, Vec<String>), String> {
        let (bundle, rootfs, scratch) = self.folders(id, user).map_err(|e| e.to_string())?;
        let forwards =
            Forwards { inward: None, outward: isolation::outward(&self.passed, spec.reach), caller: None };
        let on_server = crate::image::on_server(&self.host, user);
        let gvisor = self.oci.engine.gvisor();
        let joined = isolation::connect(&bundle, on_server, (self.host.root, gvisor), &forwards)?;
        let entering = isolation::entering(Some(&joined));
        let joined = Some(joined);
        let cgroup = self.cgroups.as_ref().ok().map(|parent| format!("{parent}/{id}"));
        let common = Common {
            host: &self.host,
            cgroup: cgroup.as_deref(),
            limits: self.limits,
            user,
            passed: &self.passed,
            certificates: &self.certificates,
            toolchain: spec.toolchain,
            gvisor,
            network: joined.as_ref(),
            hosts: None,
        };
        let written = serde_json::to_vec_pretty(&build_config(&common, spec, &rootfs, &scratch))
            .map_err(std::io::Error::from)
            .and_then(|json| std::fs::write(bundle.join("config.json"), json));
        if let Err(error) = written {
            network::disconnect(&bundle);
            return Err(error.to_string());
        }
        Ok((bundle, scratch, entering))
    }

    /// Its bundle, its empty root and its `/tmp`, made for `user`.
    fn folders(&self, id: &str, user: (u32, u32)) -> std::io::Result<(PathBuf, PathBuf, PathBuf)> {
        let bundle = self.dir.join("bundles").join(id);
        let rootfs = bundle.join("rootfs");
        let scratch = self.dir.join("scratch").join(id);
        std::fs::create_dir_all(&rootfs)?;
        // The container's `/`: one anyone may pass through, whatever the agent's umask made it.
        std::fs::set_permissions(&rootfs, std::fs::Permissions::from_mode(0o755))?;
        self.host.link(&rootfs)?;
        std::fs::create_dir_all(&scratch)?;
        std::fs::set_permissions(&scratch, std::fs::Permissions::from_mode(0o700))?;
        if self.host.root {
            std::os::unix::fs::lchown(&scratch, Some(user.0), Some(user.1))?;
        }
        Ok((bundle, rootfs, scratch))
    }
}

impl CommandRunner for BuildContainers {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        let error = |reason: String| CommandError { command: spec.command.to_owned(), reason };
        if !spec.dir.starts_with(spec.image_root.unwrap_or(spec.checkout))
            || !spec.image_root.is_none_or(|root| root.starts_with(spec.checkout))
        {
            return Err(error(format!("{} is not in its checkout", spec.dir.display())));
        }
        let id = format!("build-{}-{}", std::process::id(), self.next.fetch_add(1, Ordering::SeqCst));
        // As root: the build is nobody's, and so is the checkout it changes (git made it the agent's). Not root:
        // the root of pasta's user namespace, which is the agent's own user, under runc and gVisor alike.
        let user = if self.host.root { NOBODY } else { (0, 0) };
        if self.host.root {
            own(spec.checkout, user)
                .map_err(|e| error(format!("cannot give the build its checkout: {e}")))?;
            if let Some(home) = spec.home {
                own(home, user).map_err(|e| error(format!("cannot give the build its home: {e}")))?;
            }
        }
        let made = self.prepare(&id, spec, user);
        let (bundle, scratch, entering) =
            made.map_err(|e| error(format!("cannot prepare its container: {e}")))?;
        let to_run = self.oci.to_run().into_iter().map(|word| word.to_string_lossy().into_owned());
        let words: Vec<String> = entering.into_iter().chain(to_run).map(|word| quote(&word)).collect();
        let group = self.cgroups.as_ref().ok().map(|parent| format!("{parent}/{id}"));
        // runsc run rootless makes no cgroup: the shell makes the command's, holds it and enters it first.
        let held = match &group {
            Some(group) if self.oci.makes_no_cgroup() => {
                format!("{} && ", crate::limits::entered(group, self.limits, self.host.swap))
            }
            _ => String::new(),
        };
        let line =
            format!("{held}exec {} run --bundle {} {id}", words.join(" "), quote(&bundle.to_string_lossy()));
        let outer = CommandSpec {
            dir: &bundle,
            checkout: &bundle,
            env: &[],
            timeout: spec.timeout.saturating_add(BACKSTOP),
            wrapper: Some(&line),
            home: None,
            image_root: None,
            system_root: None,
            ..*spec
        };
        let (oci, named) = (&self.oci, id.as_str());
        let (ran, timed_out) = std::thread::scope(|scope| {
            let (finished, done) = mpsc::channel::<()>();
            let watchdog = scope.spawn(move || match done.recv_timeout(spec.timeout) {
                // Stopping its first process stops every process in its namespace with it.
                Err(RecvTimeoutError::Timeout) => oci.call(&["kill", named, "KILL"]).is_ok(),
                _ => false,
            });
            let ran = self.inner.run(&outer);
            drop(finished);
            (ran, watchdog.join().unwrap_or(false))
        });
        drop(self.oci.call(&["delete", "--force", &id]));
        network::disconnect(&bundle);
        if let Some(group) = group.filter(|_| self.oci.makes_no_cgroup()) {
            crate::limits::remove(&group);
        }
        drop(std::fs::remove_dir_all(&bundle));
        drop(std::fs::remove_dir_all(&scratch));
        let outcome = ran?;
        Ok(if timed_out {
            CommandOutcome { succeeded: false, exit_code: None, timed_out: true, ..outcome }
        } else {
            outcome
        })
    }
}

/// The container's `config.json`: the command under `WRAPPER`, in its folder, with its variables, seeing the checkout
/// and its home read-write and `scratch` as its `/tmp`.
fn build_config(common: &Common<'_>, spec: &CommandSpec<'_>, rootfs: &Path, scratch: &Path) -> Value {
    let args = args(common, spec);
    if let Some(image) = spec.image_root {
        return roots::image(common, spec, args, image, scratch);
    }
    if let Some(system) = spec.system_root {
        return roots::system(common, spec, args, system, scratch);
    }
    // The checkout is shown at the one path every build is (decision 0156), and named there.
    let given: Vec<(String, String)> =
        spec.env.iter().map(|(name, value)| (name.clone(), seen::named(spec.checkout, value))).collect();
    let mut env = config::env(common, &given);
    // The programs its dependencies installed come first, in the checkout as it is shown.
    if let Some(path) = env.iter_mut().find(|entry| entry.starts_with("PATH=")) {
        let programs = spec
            .programs
            .iter()
            .map(|folder| format!("{}:", seen::inside(spec.checkout, folder).display()))
            .collect::<String>();
        path.insert_str("PATH=".len(), &programs);
    }
    if let Some(home) = spec.home {
        // In place of the `/tmp` every container is given, before the project's own variables, which may name one.
        if let Some(own) = env.iter_mut().find(|entry| entry.as_str() == "HOME=/tmp") {
            *own = format!("HOME={}", home.display());
        }
    }
    let process = config::process(common, args, env, &seen::inside(spec.checkout, spec.dir));
    let mut mounts = config::mounts(common, Some(scratch));
    // Last, so they sit over a `/tmp` they may be in.
    mounts.push(config::at_build(spec.checkout));
    if let Some(home) = spec.home {
        mounts.push(config::writable(home));
    }
    config::document(common, process, rootfs, mounts, None)
}

/// The command under `WRAPPER`, which says, when the cgroup stopped it for its memory, how much it may use.
fn args(common: &Common<'_>, spec: &CommandSpec<'_>) -> Value {
    let limit = common.cgroup.map(|_| common.limits.memory_mb.to_string()).unwrap_or_default();
    json!(["sh", "-c", WRAPPER, "weft-build", spec.command, limit])
}

/// Hands a build no build command ran in (git made it the agent's) to the user its app runs as, where the agent is
/// root: it is the one folder of the server the app may change (decision 0047). A build one ran in is that user's
/// already, and an image app's root is handed over on its own (`image`).
pub(crate) fn hand_to_its_app(spec: &ProcessSpec, build: &Path, root: bool) -> std::io::Result<()> {
    // A build that is not there is runc's to say so.
    match std::fs::symlink_metadata(build) {
        Ok(top) if root && spec.image.is_none() && top.uid() == 0 => own(build, NOBODY),
        _ => Ok(()),
    }
}

/// Gives `checkout` and everything in it to `user`, unless it is theirs already (a fresh clone is the agent's, and
/// the walk changes the checkout itself last). A link is changed itself and never followed: a repository's link to
/// a file of the server's gives the build nothing of it.
fn own(checkout: &Path, user: (u32, u32)) -> std::io::Result<()> {
    let top = std::fs::symlink_metadata(checkout)?;
    if (top.uid(), top.gid()) == user {
        return Ok(());
    }
    give(checkout, user)
}

fn give(path: &Path, user: (u32, u32)) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        for entry in std::fs::read_dir(path)? {
            give(&entry?.path(), user)?;
        }
    }
    if (meta.uid(), meta.gid()) != user {
        std::os::unix::fs::lchown(path, Some(user.0), Some(user.1))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "builds_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "builds_image_tests.rs"]
mod image_tests;

#[cfg(test)]
#[path = "builds_network_tests.rs"]
pub(crate) mod network_tests;

#[cfg(test)]
#[path = "builds_seccomp_tests.rs"]
mod seccomp_tests;
