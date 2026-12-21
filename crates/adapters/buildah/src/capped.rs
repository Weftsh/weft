//! Runs buildah under a low-priority, resource-capped place so a heavy Dockerfile build cannot starve the
//! agent's heartbeats (decision 0194): the agent's own delegated cgroup v2 first (works for non-root
//! `User=weft`), then `systemd-run --scope`, else `nice -n 10` alone — and always says which one it used.

#[path = "capped_cgroup.rs"]
mod cgroup;

use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use weft_domain::build_headroom::{cpu_quota_percent, memory_high_bytes};

pub(crate) use cgroup::BuildCgroup;

use self::cgroup::{
    AGENT_WEIGHT, BUILD_WEIGHT, PERIOD_US, ROOT, delegated_base, own_cgroup, shell_quote, uid,
};

/// How hard a buildah build may push this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Caps {
    /// `CPUQuota` percent of one core (100 = one core); also drives cgroup v2 `cpu.max`.
    pub(crate) cpu_quota_percent: u32,
    /// Soft memory ceiling in bytes (`MemoryHigh` / `memory.high`).
    pub(crate) memory_high_bytes: u64,
}

impl Caps {
    /// From this host's processors and `/proc/meminfo`, with safe defaults when either cannot be read.
    pub(crate) fn for_host() -> Self {
        let cpus = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
        let memory = memory_bytes().unwrap_or(2 * 1024 * 1024 * 1024);
        Self { cpu_quota_percent: cpu_quota_percent(cpus), memory_high_bytes: memory_high_bytes(memory) }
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
                let quota_us = u64::from(caps.cpu_quota_percent).saturating_mul(PERIOD_US / 100);
                eprintln!(
                    "buildah: capping build with delegated-cgroup \
                     (cpu.max={quota_us} {PERIOD_US}, cpu.weight={BUILD_WEIGHT}, \
                     memory.high={}, agent cpu.weight={AGENT_WEIGHT})",
                    caps.memory_high_bytes
                );
            }
            Self::SystemdRun => eprintln!(
                "buildah: capping build with systemd-run --scope \
                 (CPUQuota={}%, CPUWeight={BUILD_WEIGHT}, Nice=10, MemoryHigh={})",
                caps.cpu_quota_percent, caps.memory_high_bytes
            ),
            Self::NiceFallback { why } => {
                eprintln!("buildah: capping build with nice-fallback only ({why})");
            }
        }
    }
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
    match wrap_delegated(Path::new(ROOT), &own_cgroup(), uid(), program, caps) {
        Ok(wrapped) => {
            wrapped.mechanism.log(caps);
            wrapped
        }
        Err(why_delegated) => {
            if use_systemd_run() {
                let mechanism = Mechanism::SystemdRun;
                mechanism.log(caps);
                Wrapped { command: systemd_command(program, caps), mechanism, cgroup: None }
            } else {
                let mechanism = Mechanism::NiceFallback {
                    why: format!("delegated cgroup unavailable: {why_delegated}; systemd-run unavailable"),
                };
                mechanism.log(caps);
                Wrapped { command: nice_command(program), mechanism, cgroup: None }
            }
        }
    }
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
    match wrap_delegated(root, own, uid, program, caps) {
        Ok(wrapped) => wrapped,
        Err(_why_delegated) if systemd => Wrapped {
            command: systemd_command(program, caps),
            mechanism: Mechanism::SystemdRun,
            cgroup: None,
        },
        Err(why_delegated) => Wrapped {
            command: nice_command(program),
            mechanism: Mechanism::NiceFallback {
                why: format!("delegated cgroup unavailable: {why_delegated}; systemd-run unavailable"),
            },
            cgroup: None,
        },
    }
}

fn wrap_delegated(root: &Path, own: &str, uid: u32, program: &Path, caps: &Caps) -> Result<Wrapped, String> {
    let base = delegated_base(root, own, uid)?;
    let cgroup = BuildCgroup::create(root, &base, caps)?;
    let procs = cgroup.procs();
    let script = format!("echo $$ >{} && exec nice -n 10 -- \"$@\"", shell_quote(&procs.to_string_lossy()));
    let mut command = Command::new("sh");
    command.arg("-c").arg(script).arg("--").arg(program);
    Ok(Wrapped { command, mechanism: Mechanism::DelegatedCgroup, cgroup: Some(cgroup) })
}

fn systemd_command(program: &Path, caps: &Caps) -> Command {
    let mut command = Command::new("systemd-run");
    command.args([
        "--scope",
        "--collect",
        "--quiet",
        "-p",
        &format!("CPUQuota={}%", caps.cpu_quota_percent),
        "-p",
        "CPUWeight=20",
        "-p",
        "Nice=10",
        "-p",
        "IOWeight=20",
        "-p",
        &format!("MemoryHigh={}", caps.memory_high_bytes),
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
    let program = program.to_string_lossy().into_owned();
    match mechanism {
        Mechanism::DelegatedCgroup => {
            let procs = procs.expect("delegated wrap names its cgroup.procs");
            vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("echo $$ >{} && exec nice -n 10 -- \"$@\"", shell_quote(&procs.to_string_lossy())),
                "--".to_owned(),
                program,
            ]
        }
        Mechanism::SystemdRun => vec![
            "systemd-run".to_owned(),
            "--scope".to_owned(),
            "--collect".to_owned(),
            "--quiet".to_owned(),
            "-p".to_owned(),
            format!("CPUQuota={}%", caps.cpu_quota_percent),
            "-p".to_owned(),
            "CPUWeight=20".to_owned(),
            "-p".to_owned(),
            "Nice=10".to_owned(),
            "-p".to_owned(),
            "IOWeight=20".to_owned(),
            "-p".to_owned(),
            format!("MemoryHigh={}", caps.memory_high_bytes),
            "--".to_owned(),
            program,
        ],
        Mechanism::NiceFallback { .. } => {
            vec!["nice".to_owned(), "-n".to_owned(), "10".to_owned(), "--".to_owned(), program]
        }
    }
}

/// Whether `systemd-run --scope` works here: systemd is PID 1's manager, and this user may start a transient scope.
fn use_systemd_run() -> bool {
    static USABLE: OnceLock<bool> = OnceLock::new();
    *USABLE.get_or_init(|| {
        if !std::path::Path::new("/run/systemd/system").is_dir() {
            return false;
        }
        Command::new("systemd-run")
            .args(["--scope", "--collect", "--quiet", "/bin/true"])
            .status()
            .is_ok_and(|status| status.success())
    })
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
pub(crate) fn systemd_run_works() -> bool {
    use_systemd_run()
}

#[cfg(test)]
#[path = "capped_tests.rs"]
mod capped_tests;
