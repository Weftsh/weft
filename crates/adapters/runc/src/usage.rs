//! What a container has used, from its cgroup (decision 0054): its CPU time since it started and the memory the
//! cgroup holds now, from cgroup v2's `cpu.stat` and `memory.current`, or v1's `cpuacct.usage` and
//! `memory.usage_in_bytes`, whichever the server has; the processes it runs, from `cgroup.procs`; and how often
//! something in it was stopped for memory, from v2's `memory.events` or v1's `memory.oom_control`; and the memory it
//! uses without its file cache, from `memory.stat`.

use std::path::Path;

use weft_ports::{MemoryStops, Usage};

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

/// How often something in the cgroup `group` (`/weft/<id>`) was stopped for memory, how often its own limit was
/// reached, and that limit; `None` when any of them cannot be read, as on a v1 kernel before 4.13, which counts no
/// stops. The files outlive the processes: they go with the cgroup, as the container is deleted. Under gVisor the
/// sandbox and all in it are one group of processes here, so what is counted is the sandbox, stopped as a whole.
pub(crate) fn memory_stops(group: &str) -> Option<MemoryStops> {
    memory_stops_under(Path::new(ROOT), group)
}

fn memory_stops_under(root: &Path, group: &str) -> Option<MemoryStops> {
    let group = group.trim_start_matches('/');
    let v2 = root.join(group);
    if let Ok(events) = std::fs::read_to_string(v2.join("memory.events")) {
        return Some(MemoryStops {
            stopped: counted(&events, "oom_kill")?,
            at_limit: counted(&events, "oom")?,
            limit_mb: megabytes(read_number(&v2.join("memory.max"))?),
        });
    }
    let v1 = root.join("memory").join(group);
    let control = std::fs::read_to_string(v1.join("memory.oom_control")).ok()?;
    let limit = read_number(&v1.join("memory.limit_in_bytes"))?;
    // Memory and swap together are held to a limit only where the kernel counts swap.
    let both = |file: &str| read_number(&v1.join(format!("memory.memsw.{file}")));
    // A recent kernel (seen on 6.18) no longer counts how often that limit was reached. The most ever used says it was,
    // though not how often: there only the first stop of a container is known for its own.
    let full =
        both("max_usage_in_bytes").zip(both("limit_in_bytes")).is_some_and(|(most, limit)| most >= limit);
    let reached = both("failcnt").unwrap_or(0).max(u64::from(full));
    Some(MemoryStops {
        stopped: counted(&control, "oom_kill")?,
        at_limit: read_number(&v1.join("memory.failcnt"))?.saturating_add(reached),
        limit_mb: megabytes(limit),
    })
}

/// The memory the cgroup `group` (`/weft/<id>`) holds without its file cache, in MB; `None` when it cannot be read.
pub(crate) fn without_file_cache(group: &str) -> Option<u64> {
    without_file_cache_under(Path::new(ROOT), group)
}

/// The cache is the files' pages the kernel has listed to take back (`active_file` and `inactive_file`), never all it
/// calls `file` or `cache`: those count shared memory too, which it cannot drop.
fn without_file_cache_under(root: &Path, group: &str) -> Option<u64> {
    let group = group.trim_start_matches('/');
    let (v2, v1) = (root.join(group), root.join("memory").join(group));
    let (stat, held, listed) = match std::fs::read_to_string(v2.join("memory.stat")) {
        Ok(stat) => (stat, v2.join("memory.current"), ["active_file", "inactive_file"]),
        Err(_) => (
            std::fs::read_to_string(v1.join("memory.stat")).ok()?,
            v1.join("memory.usage_in_bytes"),
            ["total_active_file", "total_inactive_file"],
        ),
    };
    let [active, inactive] = listed.map(|name| counted(&stat, name));
    // Read a moment apart, there may be more cache than there was memory in use.
    Some(megabytes(read_number(&held)?.saturating_sub(active?.saturating_add(inactive?))))
}

/// The number beside `name` in a file of a cgroup that counts several things, one a line.
fn counted(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(' ')?.trim().parse().ok())
}

/// `usage_usec` from a cgroup v2 `cpu.stat`.
fn cpu_stat_micros(stat: &str) -> Option<u64> {
    counted(stat, "usage_usec")
}

fn read_number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1_024 * 1_024)
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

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
        assert_eq!(memory_stops("/weft-tests/no-such-cgroup"), None);
        assert_eq!(without_file_cache("/weft-tests/no-such-cgroup"), None);
    }

    /// Writes `files` as the cgroup `/weft/app` under `root` has them.
    fn write(root: &TempDir, controller: &str, files: &[(&str, &str)]) {
        let group = root.path().join(controller).join("weft/app");
        std::fs::create_dir_all(&group).unwrap();
        for (file, text) in files {
            std::fs::write(group.join(file), text).unwrap();
        }
    }

    fn stops_of(root: &TempDir, controller: &str, files: &[(&str, &str)]) -> Option<MemoryStops> {
        write(root, controller, files);
        memory_stops_under(root.path(), "/weft/app")
    }

    #[test]
    fn counts_a_v2_stop_as_the_apps_own_only_when_its_limit_was_reached_too() {
        let root = TempDir::new("usage-v2");
        let events = |oom: u64, killed: u64| {
            format!("low 0\nhigh 0\nmax 97\noom {oom}\noom_kill {killed}\noom_group_kill 0\n")
        };
        let read = |events: &str| {
            stops_of(&root, "", &[("memory.max", "536870912\n"), ("memory.events", events)]).unwrap()
        };
        let before = read(&events(1, 1));
        assert_eq!(before, MemoryStops { stopped: 1, at_limit: 1, limit_mb: 512 });
        assert!(!read(&events(1, 2)).over_since(&before), "the server ran out of memory, not the app");
        assert!(read(&events(2, 2)).over_since(&before));
    }

    #[test]
    fn counts_a_v1_stop_as_the_apps_own_only_when_a_limit_was_reached_too() {
        let root = TempDir::new("usage-v1");
        let read = |killed: &str, alone: &str, with_swap: &str| {
            let control = format!("oom_kill_disable 0\nunder_oom 0\noom_kill {killed}\n");
            let files = [
                ("memory.oom_control", control.as_str()),
                ("memory.limit_in_bytes", "268435456\n"),
                ("memory.failcnt", alone),
                ("memory.memsw.failcnt", with_swap),
            ];
            stops_of(&root, "memory", &files).unwrap()
        };
        let before = read("0", "7\n", "2\n");
        assert_eq!(before, MemoryStops { stopped: 0, at_limit: 9, limit_mb: 256 });
        assert!(!read("1", "7\n", "2\n").over_since(&before), "the server ran out of memory, not the app");
        assert!(read("1", "8\n", "2\n").over_since(&before), "its memory");
        assert!(read("1", "7\n", "3\n").over_since(&before), "its memory and swap together");
    }

    /// As the 6.18 kernel leaves them for a container held to one limit for both, with something in it stopped.
    #[test]
    fn takes_the_most_ever_used_for_a_v1_limit_whose_reaching_the_kernel_did_not_count() {
        let root = TempDir::new("usage-v1-uncounted");
        let read = |killed: &str, most: &str| {
            let control = format!("oom_kill_disable 0\nunder_oom 0\noom_kill {killed}\n");
            let files = [
                ("memory.oom_control", control.as_str()),
                ("memory.limit_in_bytes", "33554432\n"),
                ("memory.failcnt", "0\n"),
                ("memory.memsw.failcnt", "0\n"),
                ("memory.memsw.limit_in_bytes", "33554432\n"),
                ("memory.memsw.max_usage_in_bytes", most),
            ];
            stops_of(&root, "memory", &files).unwrap()
        };
        let before = read("0", "20000000\n");
        assert!(read("1", "33554432\n").over_since(&before));
        assert!(!read("1", "20000000\n").over_since(&before), "the server ran out of memory, not the app");
    }

    #[test]
    fn says_nothing_of_stops_where_the_kernel_counts_none() {
        let root = TempDir::new("usage-uncounted");
        let old = [("memory.oom_control", "oom_kill_disable 0\nunder_oom 0\n"), ("memory.failcnt", "3\n")];
        assert_eq!(stops_of(&root, "memory", &old), None);
        let unlimited = [("memory.events", "oom 0\noom_kill 0\n"), ("memory.max", "max\n")];
        assert_eq!(stops_of(&root, "", &unlimited), None);
    }

    /// What an app holds of 300 MB: 40 of its own, 200 it shares (`shmem`), and 60 of files the kernel can drop.
    #[test]
    fn counts_shared_memory_as_used_and_the_file_cache_as_not() {
        let root = TempDir::new("usage-cache-v2");
        let stat = "anon 41943040\nfile 272629760\nshmem 209715200\ninactive_anon 251658240\nactive_anon 0\n\
                    inactive_file 41943040\nactive_file 20971520\n";
        write(&root, "", &[("memory.current", "314572800\n"), ("memory.stat", stat)]);
        assert_eq!(without_file_cache_under(root.path(), "/weft/app"), Some(240));
    }

    /// v1's own lines leave out the cgroups below, which `memory.usage_in_bytes` counts: `total_` has them.
    #[test]
    fn takes_a_v1_cgroups_whole_file_cache_off() {
        let root = TempDir::new("usage-cache-v1");
        let stat = "cache 272629760\nshmem 209715200\ninactive_file 1048576\nactive_file 0\n\
                    total_cache 272629760\ntotal_shmem 209715200\ntotal_inactive_file 41943040\n\
                    total_active_file 20971520\n";
        write(&root, "memory", &[("memory.usage_in_bytes", "314572800\n"), ("memory.stat", stat)]);
        assert_eq!(without_file_cache_under(root.path(), "/weft/app"), Some(240));
    }

    #[test]
    fn says_nothing_of_the_memory_used_where_a_line_is_missing_and_never_less_than_none() {
        let root = TempDir::new("usage-cache-odd");
        let read = |stat: &str| {
            write(&root, "", &[("memory.current", "1048576\n"), ("memory.stat", stat)]);
            without_file_cache_under(root.path(), "/weft/app")
        };
        assert_eq!(read("anon 0\nfile 4096\ninactive_file 4096\n"), None);
        assert_eq!(read("anon 0\nfile 4096\nactive_file 4096\n"), None);
        assert_eq!(read("inactive_file 1048576\nactive_file 4096\n"), Some(0), "more cache than was in use");
    }
}
