//! Runs buildah under a low-priority, resource-capped place so a heavy Dockerfile build cannot starve the
//! agent's heartbeats (decision 0194): the agent's own delegated cgroup v2 first (works for non-root
//! `User=weft`), then `systemd-run --scope`, else `nice -n 10` alone — and always says which one it used.

#[path = "capped_cgroup.rs"]
mod cgroup;

use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use weft_domain::AppLimits;
use weft_domain::build_headroom::{cpu_quota_percent, memory_high_bytes, memory_max_bytes};
use weft_os::output::ending;
use weft_os::output_within;

pub(crate) use cgroup::BuildCgroup;

use self::cgroup::{
    AGENT_WEIGHT, BUILD_WEIGHT, PERIOD_US, ROOT, delegated_base, own_cgroup, quota_us, shell_quote, uid,
};

/// How hard a buildah build may push this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Caps {
    /// `CPUQuota` percent of one core (100 = one core); also drives cgroup v2 `cpu.max`.
    pub(crate) cpu_quota_percent: u32,
    /// Soft memory ceiling in bytes (`MemoryHigh` / `memory.high`).
    pub(crate) memory_high_bytes: u64,
    /// The memory past which the build is stopped, in bytes (`MemoryMax` / `memory.max`).
    pub(crate) memory_max_bytes: u64,
    /// How many processes and threads it may have at once (`TasksMax` / `pids.max`), as any other build.
    pub(crate) pids: u32,
}

impl Caps {
    /// From this host's processors and `/proc/meminfo`, with safe defaults when either cannot be read.
    pub(crate) fn for_host() -> Self {
        let cpus = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
        let memory = memory_bytes().unwrap_or(2 * 1024 * 1024 * 1024);
        Self {
            cpu_quota_percent: cpu_quota_percent(cpus),
            memory_high_bytes: memory_high_bytes(memory),
            memory_max_bytes: memory_max_bytes(memory),
            pids: AppLimits::BUILD.pids,
        }
    }
}

/// Which isolation was applied, so a silent fall-through to bare nice cannot happen unnoticed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mechanism {
    DelegatedCgroup,
    SystemdRun,
    NiceFallback { why: String },
}

impl Mechanism {
    fn log(&self, caps: &Caps) {
        match self {
            Self::DelegatedCgroup => {
                tracing::info!(
                    cpu_max = %format!("{} {PERIOD_US}", quota_us(caps)),
                    cpu_weight = BUILD_WEIGHT,
                    memory_high = caps.memory_high_bytes,
                    memory_max = caps.memory_max_bytes,
                    pids_max = caps.pids,
                    agent_cpu_weight = AGENT_WEIGHT,
                    "buildah: capping build with delegated-cgroup"
                );
            }
            Self::SystemdRun => tracing::info!(
                cpu_quota_percent = caps.cpu_quota_percent,
                cpu_weight = BUILD_WEIGHT,
                nice = 10,
                memory_high = caps.memory_high_bytes,
                memory_max = caps.memory_max_bytes,
                pids_max = caps.pids,
                "buildah: capping build with systemd-run --scope"
            ),
            Self::NiceFallback { why } => say_nice(why),
        }
    }
}

/// Says that a build is held by its niceness alone, and why.
fn say_nice(why: &str) {
    tracing::warn!(error = why, "buildah: capping build with nice-fallback only");
}

/// `program` wrapped so its process tree stays below `caps`, plus a guard that removes a temporary build cgroup
/// after the child exits.
pub(crate) struct Wrapped {
    pub(crate) command: Command,
    pub(crate) mechanism: Mechanism,
    /// Kept until the build child has exited so the temporary cgroup can be removed.
    pub(crate) cgroup: Option<BuildCgroup>,
}

/// `program` under the host's build caps: delegated cgroup, else systemd-run, else nice.
pub(crate) fn command(program: &Path, caps: &Caps) -> Wrapped {
    let wrapped = wrap(Path::new(ROOT), &own_cgroup(), uid(), program, caps, || use_systemd_run(caps));
    wrapped.mechanism.log(caps);
    wrapped
}

/// `systemd` says whether a scope can be had here, or why not; asked only where no delegated cgroup is.
fn wrap(
    root: &Path,
    own: &str,
    uid: u32,
    program: &Path,
    caps: &Caps,
    systemd: impl FnOnce() -> Result<(), String>,
) -> Wrapped {
    let why_delegated = match wrap_delegated(root, own, uid, program, caps) {
        Ok(wrapped) => return wrapped,
        Err(why) => why,
    };
    let (command, mechanism) = match systemd() {
        Ok(()) => (systemd_command(program, caps), Mechanism::SystemdRun),
        Err(why) => {
            let why =
                format!("delegated cgroup unavailable: {why_delegated}; systemd-run unavailable: {why}");
            (nice_command(program), Mechanism::NiceFallback { why })
        }
    };
    Wrapped { command, mechanism, cgroup: None }
}

/// As `command`, but under an injected cgroup root and `/proc/self/cgroup` text (tests).
#[cfg(test)]
pub(crate) fn command_under(
    root: &Path,
    own: &str,
    uid: u32,
    program: &Path,
    caps: &Caps,
    systemd: bool,
) -> Wrapped {
    wrap(root, own, uid, program, caps, || systemd.then_some(()).ok_or("forced off".to_owned()))
}

fn wrap_delegated(root: &Path, own: &str, uid: u32, program: &Path, caps: &Caps) -> Result<Wrapped, String> {
    let base = delegated_base(root, own, uid)?;
    let cgroup = BuildCgroup::create(root, &base, caps)?;
    let command = joining_command(program, &cgroup.procs());
    Ok(Wrapped { command, mechanism: Mechanism::DelegatedCgroup, cgroup: Some(cgroup) })
}

/// `program`, started in the cgroup whose `cgroup.procs` is `procs`.
fn joining_command(program: &Path, procs: &Path) -> Command {
    let script = format!("echo $$ >{} && exec nice -n 10 -- \"$@\"", shell_quote(&procs.to_string_lossy()));
    let mut command = Command::new("sh");
    command.arg("-c").arg(script).arg("--").arg(program);
    command
}

/// Has a scope's processes start in a cgroup inside it, as `BUILDAH_SUBGROUP` is inside a build's: a step's
/// container is made beside the one buildah is in, which has to be in the scope too. Where it cannot be made the build
/// goes on: its steps are then limited by what buildah gives them alone, as they were.
const INSIDE_THE_SCOPE: &str = "inside=/sys/fs/cgroup$(sed -n 's/^0:://p' /proc/self/cgroup)/buildah; \
    { mkdir \"$inside\" && echo $$ >\"$inside/cgroup.procs\"; } 2>/dev/null; exec nice -n 10 -- \"$@\"";

/// `program` in a scope of its own. Its niceness is not a setting of the scope's: systemd refuses a scope one, as it
/// starts none of the processes in it. The words after `--` are the program's as they are: a newer `systemd-run` (Ubuntu
/// 26.04's) puts the environment's values where they have a `$`, which the scripts among them are full of.
fn systemd_command(program: &Path, caps: &Caps) -> Command {
    let mut command = Command::new("systemd-run");
    command.args([
        "--scope",
        "--collect",
        "--quiet",
        "--expand-environment=no",
        "-p",
        &format!("CPUQuota={}%", caps.cpu_quota_percent),
        "-p",
        "CPUWeight=20",
        "-p",
        "IOWeight=20",
        "-p",
        &format!("MemoryHigh={}", caps.memory_high_bytes),
        "-p",
        &format!("MemoryMax={}", caps.memory_max_bytes),
        "-p",
        &format!("TasksMax={}", caps.pids),
        "-p",
        "Delegate=yes",
        "--",
        "sh",
        "-c",
        INSIDE_THE_SCOPE,
        "--",
    ]);
    command.arg(program);
    command
}

fn nice_command(program: &Path) -> Command {
    let mut command = Command::new("nice");
    command.args(["-n", "10", "--"]).arg(program);
    command
}

/// The argv a wrap would run, for tests that assert the chosen mechanism without spawning.
#[cfg(test)]
pub(crate) fn argv(program: &Path, caps: &Caps, mechanism: &Mechanism, procs: Option<&Path>) -> Vec<String> {
    let command = match mechanism {
        Mechanism::DelegatedCgroup => {
            joining_command(program, procs.expect("delegated wrap names its cgroup.procs"))
        }
        Mechanism::SystemdRun => systemd_command(program, caps),
        Mechanism::NiceFallback { .. } => nice_command(program),
    };
    let words = std::iter::once(command.get_program()).chain(command.get_args());
    words.map(|word| word.to_string_lossy().into_owned()).collect()
}

/// Stops what builds of agents before this one left running in the cgroup systemd handed the agent, where it was
/// handed one: how many were left.
pub(crate) fn stop_leftovers() -> usize {
    let root = Path::new(ROOT);
    // By its program's name too: a process id is another program's once its own is gone.
    let program = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok();
    let own = program(std::process::id());
    let running = |pid: u32| pid != std::process::id() && program(pid).is_some_and(|name| own == Some(name));
    delegated_base(root, &own_cgroup(), uid()).map_or(0, |base| cgroup::stop_leftovers(root, &base, running))
}

/// Whether a build can be run in a scope here, or why not: systemd runs this machine, and starts one for this user with
/// the settings a build's has. Looked at once.
fn use_systemd_run(caps: &Caps) -> Result<(), String> {
    static USABLE: OnceLock<Result<(), String>> = OnceLock::new();
    let look = || {
        if !Path::new("/run/systemd/system").is_dir() {
            return Err("systemd does not run this machine".to_owned());
        }
        starts(&mut systemd_command(Path::new("true"), caps))
    };
    USABLE.get_or_init(look).clone()
}

/// Whether `look` runs and succeeds; if not, what it said.
fn starts(look: &mut Command) -> Result<(), String> {
    let ran = output_within(look, super::QUICK).map_err(|error| error.to_string())?;
    if ran.status.success() { Ok(()) } else { Err(format!("{}: {}", ran.status, ending(&ran.stderr))) }
}

/// Total RAM from `/proc/meminfo`, in bytes.
fn memory_bytes() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kilobytes.saturating_mul(1024))
}

#[cfg(test)]
pub(crate) use self::cgroup::delegated_base as test_delegated_base;

#[cfg(test)]
#[path = "capped_tests.rs"]
mod capped_tests;
