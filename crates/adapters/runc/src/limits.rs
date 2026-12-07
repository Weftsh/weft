//! A container's limits written to its cgroup's own files (decision 0107): what `runc update` does, for gVisor's
//! runsc, which has no such command. The cgroup is the agent's own (`/weft/<id>`, or one in the cgroup systemd
//! handed it), made by runsc from the container's config; cgroup v2's files, or v1's, whichever the server has.

use std::path::{Path, PathBuf};

use weft_domain::AppLimits;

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
        set(&v2.join("memory.max"), &bytes)?;
        if swap && v2.join("memory.swap.max").exists() {
            // Memory and swap together no more than the limit: no swap at all, as runc reads `--memory-swap`.
            set(&v2.join("memory.swap.max"), "0")?;
        }
        set(&v2.join("cpu.max"), &format!("{} {PERIOD}", quota(limits)))?;
        return set(&v2.join("pids.max"), &limits.pids.to_string());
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
    fn says_which_file_it_could_not_write() {
        let root = TempDir::new("limits-none");
        let limits = AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 1024 };
        let said = write_under(root.path(), "/weft/gone", limits, false).unwrap_err();
        assert!(said.contains("memory/weft/gone/memory.limit_in_bytes"), "{said}");
    }
}
