//! Runs buildah under a low-priority, resource-capped scope so a heavy Dockerfile build cannot starve the
//! agent's heartbeats (decision 0194): `systemd-run --scope` with CPU, IO and memory properties when systemd is
//! there and will take them, else `nice -n 10`.

use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use weft_domain::build_headroom::{cpu_quota_percent, memory_high_bytes};

/// How hard a buildah build may push this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Caps {
    /// `CPUQuota` percent of one core (100 = one core).
    pub(crate) cpu_quota_percent: u32,
    /// Soft memory ceiling in bytes (`MemoryHigh`).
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

/// `program` wrapped so its process tree stays below `caps`: systemd scope when that works, else nice.
pub(crate) fn command(program: &Path, caps: &Caps) -> Command {
    let mut command = if use_systemd_run() {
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
        command
    } else {
        let mut command = Command::new("nice");
        command.args(["-n", "10", "--"]);
        command
    };
    command.arg(program);
    command
}

/// The argv `command` will run: either `systemd-run --scope … -- <program>` or `nice -n 10 -- <program>`.
#[cfg(test)]
pub(crate) fn argv(program: &Path, caps: &Caps) -> Vec<String> {
    let program = program.to_string_lossy().into_owned();
    if use_systemd_run() {
        vec![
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
        ]
    } else {
        vec!["nice".to_owned(), "-n".to_owned(), "10".to_owned(), "--".to_owned(), program]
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
#[path = "capped_tests.rs"]
mod capped_tests;
