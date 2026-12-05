//! What a container has used, from its cgroup (decision 0054): its CPU time since it started and the memory the
//! cgroup holds now, from cgroup v2's `cpu.stat` and `memory.current`, or v1's `cpuacct.usage` and
//! `memory.usage_in_bytes`, whichever the server has; and the processes it runs, from `cgroup.procs`.

use std::path::Path;

use weft_ports::Usage;

const ROOT: &str = "/sys/fs/cgroup";

/// What the cgroup `group` (`/weft/<id>`) holds; `None` when it cannot be read.
pub(crate) fn of(group: &str) -> Option<Usage> {
    let group = group.trim_start_matches('/');
    let v2 = Path::new(ROOT).join(group);
    if let Ok(stat) = std::fs::read_to_string(v2.join("cpu.stat")) {
        let micros = cpu_stat_micros(&stat)?;
        let bytes = read_number(&v2.join("memory.current"))?;
        return Some(Usage { cpu_ms: micros / 1_000, memory_mb: megabytes(bytes) });
    }
    let nanos = read_number(&Path::new(ROOT).join("cpuacct").join(group).join("cpuacct.usage"))?;
    let bytes = read_number(&Path::new(ROOT).join("memory").join(group).join("memory.usage_in_bytes"))?;
    Some(Usage { cpu_ms: nanos / 1_000_000, memory_mb: megabytes(bytes) })
}

/// The pids in the cgroup `group` (`/weft/<id>`), from v2's `cgroup.procs` or v1's memory controller's; `None`
/// when neither can be read.
pub(crate) fn pids(group: &str) -> Option<Vec<u32>> {
    let group = group.trim_start_matches('/');
    let procs = std::fs::read_to_string(Path::new(ROOT).join(group).join("cgroup.procs"))
        .or_else(|_| std::fs::read_to_string(Path::new(ROOT).join("memory").join(group).join("cgroup.procs")))
        .ok()?;
    Some(procs.lines().filter_map(|line| line.trim().parse().ok()).collect())
}

/// `usage_usec` from a cgroup v2 `cpu.stat`.
fn cpu_stat_micros(stat: &str) -> Option<u64> {
    let line = stat.lines().find(|line| line.starts_with("usage_usec "))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

fn read_number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1_024 * 1_024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_cpu_time_from_a_v2_cpu_stat() {
        let stat = "usage_usec 1234567\nuser_usec 1000000\nsystem_usec 234567\nnr_periods 0\n";
        assert_eq!(cpu_stat_micros(stat), Some(1_234_567));
        assert_eq!(cpu_stat_micros("nr_periods 0\n"), None);
    }

    #[test]
    fn rounds_memory_up_to_the_megabyte() {
        assert_eq!((megabytes(0), megabytes(1), megabytes(1_048_576), megabytes(1_048_577)), (0, 1, 1, 2));
    }

    #[test]
    fn reads_nothing_of_a_cgroup_that_is_not_there() {
        assert_eq!(of("/weft-tests/no-such-cgroup"), None);
    }
}
