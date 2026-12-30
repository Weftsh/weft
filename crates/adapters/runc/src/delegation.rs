//! The cgroup an agent that is not root holds its containers to their limits in (decision 0078): the one systemd
//! hands its unit (`Delegate=cpu memory pids`), which it starts the agent in a subgroup of (`DelegateSubgroup=agent`),
//! so the unit's own cgroup holds no process and can give its children controllers. Each container's cgroup is made
//! beside the agent's, and runc, though not root, holds it to its limits there, since the cgroup is the agent's user's.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use weft_domain::ServerReach;

use crate::host::Host;
use crate::runtime::RuncRuntime;

/// Where the server's cgroups are.
pub(crate) const ROOT: &str = "/sys/fs/cgroup";

/// The subgroup of its unit's cgroup systemd starts the agent in.
pub(crate) const SUBGROUP: &str = "agent";

/// The controllers a container's limits need.
const CONTROLLERS: [&str; 3] = ["cpu", "memory", "pids"];

/// What the unit needs, for the agent to say where it says why its apps are held to no limits.
fn unit() -> String {
    format!(
        "its systemd unit needs `Delegate=cpu memory pids` and `DelegateSubgroup=agent` (systemd 254 or later), as an \
         install writes it. {}",
        ServerReach::newest_agent_either_way("<server>")
    )
}

/// The cgroup handed to an agent running as `uid`, under `root` (`ROOT`), whose `/proc/self/cgroup` is `own`: its
/// containers' cgroups are made in it. Why not, when it was handed none.
pub(crate) fn base(root: &Path, own: &str, uid: u32) -> Result<String, String> {
    if !root.join("cgroup.controllers").exists() {
        return Err(
            "the server's cgroups are not cgroup v2, where a cgroup can be handed to a user".to_owned()
        );
    }
    let path = unified(own).ok_or("its cgroup is not one cgroup v2 path")?;
    let base = match path.rsplit_once('/') {
        Some((base, SUBGROUP)) if !base.is_empty() => base,
        _ => return Err(format!("it runs in {path}, not in a subgroup of a cgroup of its own: {}", unit())),
    };
    let dir = folder(root, base);
    let owner = dir.metadata().map_err(|e| format!("cannot read {}: {e}", dir.display()))?.uid();
    if owner != uid {
        return Err(format!("{base} is not its own to make cgroups in: {}", unit()));
    }
    let given = std::fs::read_to_string(dir.join("cgroup.controllers")).unwrap_or_default();
    let missing: Vec<&str> = CONTROLLERS
        .iter()
        .copied()
        .filter(|wanted| !given.split_whitespace().any(|c| c == *wanted))
        .collect();
    if !missing.is_empty() {
        return Err(format!("{base} is not handed the {} controllers: {}", missing.join(" and "), unit()));
    }
    Ok(base.to_owned())
}

/// Readies `base` (`base`'s answer) to give the containers made in it their limits: whatever runs in it rather than in
/// a cgroup of its own (an earlier agent's containers, made before the agent was handed it) is moved into the
/// agent's subgroup, since a cgroup that holds a process cannot give its children controllers; then their
/// controllers are turned on for its children.
pub(crate) fn claim(root: &Path, base: &str) -> Result<(), String> {
    let dir = folder(root, base);
    let subgroup = dir.join(SUBGROUP);
    std::fs::create_dir_all(&subgroup).map_err(|e| format!("it cannot make {}: {e}", subgroup.display()))?;
    // A process may start another as the last is moved: a few rounds empty it.
    for _ in 0..10 {
        let procs = std::fs::read_to_string(dir.join("cgroup.procs"))
            .map_err(|e| format!("it cannot read what runs in {base}: {e}"))?;
        let pids: Vec<&str> = procs.split_whitespace().collect();
        if pids.is_empty() {
            break;
        }
        for pid in pids {
            // One that ended meanwhile is gone already.
            if let Err(e) = std::fs::write(subgroup.join("cgroup.procs"), pid)
                && e.raw_os_error() != Some(ESRCH)
            {
                return Err(format!("it cannot move process {pid} out of {base}: {e}"));
            }
        }
    }
    let wanted: Vec<String> = CONTROLLERS.iter().map(|c| format!("+{c}")).collect();
    std::fs::write(dir.join("cgroup.subtree_control"), wanted.join(" "))
        .map_err(|e| format!("it cannot give the cgroups made in {base} their controllers: {e}"))
}

/// Where a runtime makes its containers' cgroups, `below` (`/builds`, or nothing) the cgroup they are made in:
/// `as_root` (`/weft`) where the agent is root, else the one systemd handed it, readied (`claim`). Why there is
/// none, when there is not.
pub(crate) fn parent(host: &Host, as_root: &str, below: &str) -> Result<String, String> {
    if host.root {
        return Ok(format!("{as_root}{below}"));
    }
    let base = host.delegated.clone()?;
    claim(Path::new(ROOT), &base)?;
    let parent = format!("{base}{below}");
    if !below.is_empty() {
        open(Path::new(ROOT), &parent)?;
    }
    Ok(parent)
}

/// Makes `group`, a cgroup that holds no process, below the one handed the agent, and turns its controllers on for
/// its children: what runc does on its way to a container's cgroup, and runsc run rootless does not.
pub(crate) fn open(root: &Path, group: &str) -> Result<(), String> {
    let dir = folder(root, group);
    std::fs::create_dir_all(&dir).map_err(|e| format!("it cannot make {}: {e}", dir.display()))?;
    let wanted: Vec<String> = CONTROLLERS.iter().map(|c| format!("+{c}")).collect();
    std::fs::write(dir.join("cgroup.subtree_control"), wanted.join(" "))
        .map_err(|e| format!("it cannot give the cgroups made in {group} their controllers: {e}"))
}

/// Whether the container `id` of `runtime` is in its own cgroup, as every one is but one an agent made before it was
/// handed its cgroup, in the agent's and held to nothing, which is then made again.
pub(crate) fn held(runtime: &RuncRuntime, id: &str) -> bool {
    match (&runtime.cgroups, crate::network::first_pid(runtime, id)) {
        (Ok(parent), Some(pid)) if !runtime.host.root => within(&format!("{parent}/{id}"), pid),
        _ => true,
    }
}

/// Whether the process `pid` is in the cgroup `group`.
pub(crate) fn within(group: &str, pid: u32) -> bool {
    let own = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap_or_default();
    unified(&own) == Some(group)
}

/// "No such process", which moving a process that ended answers.
const ESRCH: i32 = 3;

/// The cgroup v2 path in a `/proc/<pid>/cgroup`, when it is the only hierarchy there.
pub(crate) fn unified(proc_cgroup: &str) -> Option<&str> {
    let mut lines = proc_cgroup.lines().filter(|line| !line.trim().is_empty());
    let path = lines.next()?.strip_prefix("0::")?;
    (lines.next().is_none() && path.starts_with('/')).then_some(path)
}

/// The folder of the cgroup `path` under `root`.
fn folder(root: &Path, path: &str) -> PathBuf {
    root.join(path.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cgroup tree as plain files: enough for what `base` and `claim` read and write.
    fn tree(base: &str, controllers: &str) -> weft_testkit::TempDir {
        let root = weft_testkit::TempDir::new("delegation");
        std::fs::write(root.path().join("cgroup.controllers"), "cpuset cpu io memory pids\n").unwrap();
        let dir = folder(root.path(), base);
        std::fs::create_dir_all(dir.join(SUBGROUP)).unwrap();
        std::fs::write(dir.join("cgroup.controllers"), controllers).unwrap();
        root
    }

    fn uid() -> u32 {
        std::fs::metadata("/proc/self").unwrap().uid()
    }

    const UNIT_CGROUP: &str = "/system.slice/weft-agent.service";

    #[test]
    fn finds_the_cgroup_systemd_handed_the_agents_unit() {
        let root = tree(UNIT_CGROUP, "cpu memory pids\n");
        let own = "0::/system.slice/weft-agent.service/agent\n";
        assert_eq!(base(root.path(), own, uid()), Ok(UNIT_CGROUP.to_owned()));
    }

    #[test]
    fn says_why_an_agent_was_handed_no_cgroup() {
        let root = tree(UNIT_CGROUP, "cpu memory pids\n");
        let why = |own: &str, uid: u32| base(root.path(), own, uid).unwrap_err();
        // systemd before 254 starts it in the unit's cgroup itself, which then can give its children nothing.
        assert!(why("0::/system.slice/weft-agent.service\n", uid()).contains("DelegateSubgroup=agent"));
        assert!(why("0::/agent\n", uid()).contains("not in a subgroup"));
        // Without `Delegate=`, the unit's cgroup is root's.
        assert!(why("0::/system.slice/weft-agent.service/agent\n", uid() + 1).contains("not its own"));
        let hybrid = "1:memory:/system.slice/weft-agent.service\n0::/system.slice/weft-agent.service/agent\n";
        assert!(why(hybrid, uid()).contains("not one cgroup v2 path"));
        let v1 = weft_testkit::TempDir::new("delegation-v1");
        assert!(base(v1.path(), "0::/x/agent", uid()).unwrap_err().contains("not cgroup v2"));
    }

    #[test]
    fn names_the_controllers_the_agents_cgroup_is_not_handed() {
        let root = tree(UNIT_CGROUP, "pids\n");
        let why = base(root.path(), "0::/system.slice/weft-agent.service/agent", uid()).unwrap_err();
        assert!(why.contains("the cpu and memory controllers"), "{why}");
    }

    #[test]
    fn reads_the_unified_path_alone() {
        assert_eq!(unified("0::/system.slice/x.service/agent\n"), Some("/system.slice/x.service/agent"));
        assert_eq!(unified("0::/\n"), Some("/"));
        assert_eq!(unified("4:memory:/x\n0::/\n"), None);
        assert_eq!(unified(""), None);
    }

    #[test]
    fn turns_on_the_controllers_for_the_cgroups_made_beside_the_agent() {
        let root = tree(UNIT_CGROUP, "cpu memory pids\n");
        let dir = folder(root.path(), UNIT_CGROUP);
        std::fs::write(dir.join("cgroup.procs"), "").unwrap();
        claim(root.path(), UNIT_CGROUP).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("cgroup.subtree_control")).unwrap(),
            "+cpu +memory +pids"
        );
    }

    #[test]
    fn makes_the_cgroup_builds_are_made_in_and_turns_on_its_childrens_controllers() {
        let root = tree(UNIT_CGROUP, "cpu memory pids\n");
        let builds = format!("{UNIT_CGROUP}/builds");
        open(root.path(), &builds).unwrap();
        let control = folder(root.path(), &builds).join("cgroup.subtree_control");
        assert_eq!(std::fs::read_to_string(control).unwrap(), "+cpu +memory +pids");
    }
}

#[cfg(test)]
#[path = "delegation_tests.rs"]
mod on_systemd;
