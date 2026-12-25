//! A buildah child's place in the cgroup systemd handed the agent (decision 0078 / 0194): a sibling of
//! `DelegateSubgroup=agent`, held to [`LIMITS`], so a non-root `User=weft` agent can still cap a Dockerfile build
//! without `systemd-run` or polkit. Everything a build starts is in it, buildah's `RUN` steps too, so all of a
//! build goes in one write (`cgroup.kill`): at its time limit, once it ends, and, for one an agent left as it was
//! stopped, as the next agent starts.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Caps;

/// Where the server's cgroups are.
pub(crate) const ROOT: &str = "/sys/fs/cgroup";

/// The subgroup of its unit's cgroup systemd starts the agent in (`DelegateSubgroup=agent`).
pub(crate) const AGENT_SUBGROUP: &str = "agent";

/// Controllers a build's limits need.
pub(crate) const CONTROLLERS: [&str; 3] = ["cpu", "memory", "pids"];

/// A file of a build's cgroup, and what is written to it.
type Limit = (&'static str, fn(&Caps) -> String);

/// What a build is held to. Every controller above has a limit no
/// build passes (`.max`), so one that forks or allocates without end is stopped at its own expense, not the server's.
pub(crate) const LIMITS: [Limit; 5] = [
    ("cpu.max", |caps| format!("{} {PERIOD_US}", quota_us(caps))),
    ("cpu.weight", |_| BUILD_WEIGHT.to_string()),
    ("memory.high", |caps| caps.memory_high_bytes.to_string()),
    ("memory.max", |caps| caps.memory_max_bytes.to_string()),
    ("pids.max", |caps| caps.pids.to_string()),
];

/// The cgroup inside a build's that buildah itself starts in. runc puts a container's cgroup beside the one it is
/// started from, and buildah starts one for each `RUN`: started in the build's own cgroup, every step ran beside
/// it, held to none of its limits and left running when it was stopped.
const BUILDAH_SUBGROUP: &str = "buildah";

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
        for (file, value) in LIMITS {
            set(&created.dir.join(file), &value(caps))?;
        }
        let inside = created.dir.join(BUILDAH_SUBGROUP);
        std::fs::create_dir(&inside).map_err(|e| format!("cannot make {}: {e}", inside.display()))?;
        Ok(created)
    }

    /// Absolute path of the `cgroup.procs` buildah joins.
    pub(crate) fn procs(&self) -> PathBuf {
        self.dir.join(BUILDAH_SUBGROUP).join("cgroup.procs")
    }

    /// Stops everything in it at once, whatever session or process group it moved itself to.
    pub(crate) fn kill(&self) {
        kill(&self.dir);
    }

    /// Directory of this build cgroup (for tests).
    #[cfg(test)]
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for BuildCgroup {
    fn drop(&mut self) {
        // Whatever a step left in the background goes with the build that started it.
        self.kill();
        remove(&self.dir);
    }
}

/// Stops the builds agents before this one left running as they were stopped (systemd stops the agent alone, so its
/// containers live on), and removes their cgroups: a build's own, by the process id in its name, and the containers
/// agents before 21 December 2026 left beside it, one for each step. `alive` says whether a process runs.
pub(crate) fn stop_leftovers(root: &Path, base: &str, alive: impl Fn(u32) -> bool) -> usize {
    let Ok(entries) = std::fs::read_dir(folder(root, base)) else { return 0 };
    let left = entries.flatten().filter(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let builder = name.strip_prefix("build-").and_then(|rest| rest.split('-').next()?.parse().ok());
        builder.is_some_and(|pid| !alive(pid)) || name.starts_with("buildah-buildah")
    });
    left.inspect(|entry| {
        kill(&entry.path());
        remove(&entry.path());
    })
    .count()
}

/// Stops every process in the cgroup `dir` and in those inside it.
fn kill(dir: &Path) {
    // Opened, never created: a tree of plain files in a test has none.
    let asked = std::fs::File::options().write(true).open(dir.join("cgroup.kill"));
    let _ = asked.and_then(|mut file| std::io::Write::write_all(&mut file, b"1"));
}

/// Removes the cgroup `dir` and those inside it, waiting a second at most for what was stopped in them to go.
fn remove(dir: &Path) {
    // ast-grep-ignore: test-wait-counted-in-looks -- no test: a second at most, then it is left behind.
    for _ in 0..100 {
        for inside in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if inside.file_type().is_ok_and(|kind| kind.is_dir()) {
                let _ = std::fs::remove_dir(inside.path());
            }
        }
        match std::fs::remove_dir(dir) {
            Err(error) if error.kind() == std::io::ErrorKind::ResourceBusy => {}
            _ => break,
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // A cgroup goes by `rmdir` with its files still in it; a tree of plain files in a test does not. Neither is a build's.
    // ast-grep-ignore: folder-by-path
    let _ = std::fs::remove_dir_all(dir);
}

/// The microseconds of each period a build may run for.
pub(crate) fn quota_us(caps: &Caps) -> u64 {
    u64::from(caps.cpu_quota_percent).saturating_mul(PERIOD_US / 100)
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
