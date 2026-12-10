//! A container's limits written to its cgroup's own files (decision 0107): what `runc update` does, for gVisor's
//! runsc, which has no such command. The cgroup is the agent's own (`/weft/<id>`, or one in the cgroup systemd
//! handed it), made by runsc from the container's config; cgroup v2's files, or v1's, whichever the server has. runsc
//! run rootless makes none (`entered`): the shell that starts it does.

use std::path::{Path, PathBuf};

use weft_domain::AppLimits;

use crate::cli::quote;
use crate::config::{PERIOD, quota};

/// Where the server's cgroups are.
const ROOT: &str = "/sys/fs/cgroup";

/// Holds the cgroup `group` (`/weft/<id>`) to `limits`, its swap with them where the kernel counts swap (`swap`).
pub(crate) fn write(group: &str, limits: AppLimits, swap: bool) -> Result<(), String> {
    write_under(Path::new(ROOT), group, limits, swap)
}

pub(crate) fn write_under(root: &Path, group: &str, limits: AppLimits, swap: bool) -> Result<(), String> {
    let group = group.trim_start_matches('/');
    let bytes = limits.memory_mb.saturating_mul(1024 * 1024).to_string();
    let v2 = root.join(group);
    if v2.join("memory.max").exists() {
        let swap = swap && v2.join("memory.swap.max").exists();
        return v2_files(limits, swap).iter().try_for_each(|(file, value)| set(&v2.join(file), value));
    }
    let memory = in_controller(root, "memory", group);
    let (limit, both) = (memory.join("memory.limit_in_bytes"), memory.join("memory.memsw.limit_in_bytes"));
    if swap && both.exists() {
        // Memory and swap together may never be below memory alone: whichever order the kernel takes.
        if set(&limit, &bytes).is_ok() {
            set(&both, &bytes)?;
        } else {
            set(&both, &bytes)?;
            set(&limit, &bytes)?;
        }
    } else {
        set(&limit, &bytes)?;
    }
    let cpu = in_controller(root, "cpu", group);
    set(&cpu.join("cpu.cfs_period_us"), &PERIOD.to_string())?;
    set(&cpu.join("cpu.cfs_quota_us"), &quota(limits).to_string())?;
    set(&in_controller(root, "pids", group).join("pids.max"), &limits.pids.to_string())
}

/// A cgroup v2's files that hold it to `limits`, and what each is set to, in the order they are written.
fn v2_files(limits: AppLimits, swap: bool) -> Vec<(&'static str, String)> {
    let mut files = vec![("memory.max", limits.memory_mb.saturating_mul(1024 * 1024).to_string())];
    if swap {
        // Memory and swap together no more than the limit: no swap at all, as runc reads `--memory-swap`.
        files.push(("memory.swap.max", "0".to_owned()));
    }
    files.push(("cpu.max", format!("{} {PERIOD}", quota(limits))));
    files.push(("pids.max", limits.pids.to_string()));
    files
}

/// What a shell runs, as the agent's user, before it starts runsc rootless, which makes no cgroup of its own: makes the
/// container's cgroup `group` in the one systemd handed the agent, holds it to `limits`, its swap with them where the
/// kernel counts swap (`swap`), and moves itself into it, so everything runsc then starts (its sandbox, its gofer, and
/// in them the app) is held from its first instruction. cgroup v2's files: the only cgroups a server hands a user.
pub(crate) fn entered(group: &str, limits: AppLimits, swap: bool) -> String {
    let folder = format!("{ROOT}/{}", group.trim_start_matches('/'));
    let file = |name: &str| quote(&format!("{folder}/{name}"));
    let mut steps = vec![format!("mkdir -p {}", quote(&folder))];
    steps.extend(
        v2_files(limits, swap).iter().map(|(name, value)| format!("echo {} >{}", quote(value), file(name))),
    );
    steps.push(format!("echo $$ >{}", file("cgroup.procs")));
    steps.join(" && ")
}

/// Removes the cgroup `group` a shell made for a container runsc ran rootless, once nothing runs in it; one something
/// still runs in stays, and is made again (`mkdir -p`) for the next container under its name.
pub(crate) fn remove(group: &str) {
    drop(std::fs::remove_dir(Path::new(ROOT).join(group.trim_start_matches('/'))));
}

fn in_controller(root: &Path, controller: &str, group: &str) -> PathBuf {
    root.join(controller).join(group)
}

fn set(file: &Path, value: &str) -> Result<(), String> {
    std::fs::write(file, value).map_err(|e| format!("cannot write {}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    fn read(path: PathBuf) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn writes_a_v2_cgroups_limits() {
        let root = TempDir::new("limits-v2");
        let group = root.path().join("weft/app");
        std::fs::create_dir_all(&group).unwrap();
        for file in ["memory.max", "memory.swap.max", "cpu.max", "pids.max"] {
            std::fs::write(group.join(file), "max").unwrap();
        }
        let limits = AppLimits { memory_mb: 256, cpu_millis: 500, pids: 128 };
        write_under(root.path(), "/weft/app", limits, true).unwrap();
        assert_eq!(read(group.join("memory.max")), "268435456");
        assert_eq!(read(group.join("memory.swap.max")), "0");
        assert_eq!(read(group.join("cpu.max")), "50000 100000");
        assert_eq!(read(group.join("pids.max")), "128");
    }

    #[test]
    fn writes_a_v1_cgroups_limits_in_each_controller() {
        let root = TempDir::new("limits-v1");
        for controller in ["memory", "cpu", "pids"] {
            std::fs::create_dir_all(root.path().join(controller).join("weft/app")).unwrap();
        }
        let limits = AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 1024 };
        write_under(root.path(), "/weft/app", limits, false).unwrap();
        let at =
            |controller: &str, file: &str| read(root.path().join(controller).join("weft/app").join(file));
        assert_eq!(at("memory", "memory.limit_in_bytes"), "536870912");
        assert_eq!(at("cpu", "cpu.cfs_period_us"), "100000");
        assert_eq!(at("cpu", "cpu.cfs_quota_us"), "100000");
        assert_eq!(at("pids", "pids.max"), "1024");
    }

    #[test]
    fn has_the_shell_that_starts_runsc_make_its_cgroup_hold_it_and_enter_it() {
        let limits = AppLimits { memory_mb: 256, cpu_millis: 500, pids: 128 };
        let group = "/system.slice/weft-agent.service/prj_1.rev_1.web";
        let at = "/sys/fs/cgroup/system.slice/weft-agent.service/prj_1.rev_1.web";
        assert_eq!(
            entered(group, limits, false),
            format!(
                "mkdir -p '{at}' && echo '268435456' >'{at}/memory.max' && echo '50000 100000' >'{at}/cpu.max' && \
                 echo '128' >'{at}/pids.max' && echo $$ >'{at}/cgroup.procs'"
            )
        );
        let swapless = entered(group, limits, true);
        assert!(swapless.contains(&format!("echo '0' >'{at}/memory.swap.max'")), "{swapless}");
    }

    #[test]
    fn quotes_a_cgroup_whose_name_the_shell_would_read_otherwise() {
        let limits = AppLimits { memory_mb: 256, cpu_millis: 500, pids: 128 };
        let said = entered("/odd'unit $(reboot)/app", limits, false);
        assert!(said.starts_with("mkdir -p '/sys/fs/cgroup/odd'\\''unit $(reboot)/app' && "), "{said}");
    }

    #[test]
    fn says_which_file_it_could_not_write() {
        let root = TempDir::new("limits-none");
        let limits = AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 1024 };
        let said = write_under(root.path(), "/weft/gone", limits, false).unwrap_err();
        assert!(said.contains("memory/weft/gone/memory.limit_in_bytes"), "{said}");
    }
}
