//! A buildah child's place in the cgroup systemd handed the agent (decision 0078 / 0194): a sibling of
//! `DelegateSubgroup=agent`, with `cpu.max`, `cpu.weight` and `memory.high` so a non-root `User=weft` agent can
//! still cap a Dockerfile build without `systemd-run` or polkit.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Caps;

/// Where the server's cgroups are.
pub(crate) const ROOT: &str = "/sys/fs/cgroup";

/// The subgroup of its unit's cgroup systemd starts the agent in (`DelegateSubgroup=agent`).
pub(crate) const AGENT_SUBGROUP: &str = "agent";

/// Controllers a build's limits need.
const CONTROLLERS: [&str; 3] = ["cpu", "memory", "pids"];

/// CFS period systemd and cgroup v2 use for `cpu.max`, in microseconds.
pub(crate) const PERIOD_US: u64 = 100_000;

/// `cpu.weight` for a build child (`CPUWeight=20`).
pub(crate) const BUILD_WEIGHT: u32 = 20;

/// `cpu.weight` for the agent's own subgroup so heartbeats beat build children even when the unit file predates
/// `CPUWeight=500`.
pub(crate) const AGENT_WEIGHT: u32 = 500;

/// A temporary build cgroup under the unit's delegated parent; removed (best-effort) once dropped after the child
/// has exited.
pub(crate) struct BuildCgroup {
    dir: PathBuf,
}

impl BuildCgroup {
    /// Creates `build-<unique>` beside `agent/` under the unit cgroup `base` (absolute path under `root`), writes
    /// the host's build caps, and best-effort raises the agent's own `cpu.weight`.
    pub(crate) fn create(root: &Path, base: &str, caps: &Caps) -> Result<Self, String> {
        let parent = folder(root, base);
        ensure_controllers(&parent, base)?;
        // Ahead of every build child, even when the installed unit never got `CPUWeight=500`.
        let _ = std::fs::write(parent.join(AGENT_SUBGROUP).join("cpu.weight"), AGENT_WEIGHT.to_string());
        let name = format!("build-{}-{}", std::process::id(), nanos());
        let dir = parent.join(&name);
        std::fs::create_dir(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        let created = Self { dir };
        let quota_us = u64::from(caps.cpu_quota_percent).saturating_mul(PERIOD_US / 100);
        set(&created.dir.join("cpu.max"), &format!("{quota_us} {PERIOD_US}"))?;
        set(&created.dir.join("cpu.weight"), &BUILD_WEIGHT.to_string())?;
        set(&created.dir.join("memory.high"), &caps.memory_high_bytes.to_string())?;
        Ok(created)
    }

    /// Absolute path of this cgroup's `cgroup.procs`.
    pub(crate) fn procs(&self) -> PathBuf {
        self.dir.join("cgroup.procs")
    }

    /// Directory of this build cgroup (for tests).
    #[cfg(test)]
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for BuildCgroup {
    fn drop(&mut self) {
        // Child has exited; kernel empties cgroup.procs before wait returns. A brief retry covers a grandchild
        // still draining. Real cgroupfs accepts `rmdir` with its control files still there; a fake tree used in
        // tests falls through to `remove_dir_all`.
        for _ in 0..20 {
            if std::fs::remove_dir(&self.dir).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir(&self.dir);
        // Folders the kernel or a test made, never a build.
        // ast-grep-ignore: folder-by-path
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The unit cgroup systemd handed this process when it runs in `…/agent` (decision 0078), under `root`. Why not,
/// when it was handed none.
pub(crate) fn delegated_base(root: &Path, own: &str, uid: u32) -> Result<String, String> {
    if !root.join("cgroup.controllers").exists() {
        return Err("the server's cgroups are not cgroup v2".to_owned());
    }
    let path = unified(own).ok_or_else(|| "its cgroup is not one cgroup v2 path".to_owned())?;
    let base = match path.rsplit_once('/') {
        Some((base, AGENT_SUBGROUP)) if !base.is_empty() => base,
        _ => {
            return Err(format!(
                "it runs in {path}, not in a subgroup of a cgroup of its own (`DelegateSubgroup=agent`)"
            ));
        }
    };
    let dir = folder(root, base);
    let owner = dir.metadata().map_err(|e| format!("cannot read {}: {e}", dir.display()))?.uid();
    if owner != uid {
        return Err(format!("{base} is not this user's to make cgroups in"));
    }
    let given = std::fs::read_to_string(dir.join("cgroup.controllers")).unwrap_or_default();
    let missing: Vec<&str> = CONTROLLERS
        .iter()
        .copied()
        .filter(|wanted| !given.split_whitespace().any(|c| c == *wanted))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "{base} is not handed the {} controllers (`Delegate=cpu memory pids`)",
            missing.join(" and ")
        ));
    }
    Ok(base.to_owned())
}

/// This process's `/proc/self/cgroup` text.
pub(crate) fn own_cgroup() -> String {
    std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default()
}

/// This process's uid.
pub(crate) fn uid() -> u32 {
    std::fs::metadata("/proc/self").ok().map(|m| m.uid()).unwrap_or(0)
}

/// Turns on cpu, memory and pids for children of `parent` (the unit cgroup). Fails when a process still sits in
/// the parent itself, as the kernel requires.
fn ensure_controllers(parent: &Path, base: &str) -> Result<(), String> {
    let wanted: Vec<String> = CONTROLLERS.iter().map(|c| format!("+{c}")).collect();
    std::fs::write(parent.join("cgroup.subtree_control"), wanted.join(" "))
        .map_err(|e| format!("cannot give the cgroups made in {base} their controllers: {e}"))
}

fn set(file: &Path, value: &str) -> Result<(), String> {
    std::fs::write(file, value).map_err(|e| format!("cannot write {}: {e}", file.display()))
}

fn folder(root: &Path, path: &str) -> PathBuf {
    root.join(path.trim_start_matches('/'))
}

/// The cgroup v2 path in a `/proc/<pid>/cgroup`, when it is the only hierarchy there.
fn unified(proc_cgroup: &str) -> Option<&str> {
    let mut lines = proc_cgroup.lines().filter(|line| !line.trim().is_empty());
    let path = lines.next()?.strip_prefix("0::")?;
    (lines.next().is_none() && path.starts_with('/')).then_some(path)
}

fn nanos() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// A path the shell reads as itself.
pub(crate) fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}
