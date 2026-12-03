//! What a process and everything it started have used, from `/proc`: every process carrying the runtime's mark
//! for its id, its CPU time (its own and its waited-for children's) and the memory it holds now.

use weft_ports::Usage;

/// Clock ticks a second in `/proc/<pid>/stat`: Linux's `USER_HZ`, which is 100 on every architecture Weft
/// runs on.
const TICKS_PER_SECOND: u64 = 100;

/// What the processes in `pids` have used; `None` when none of them could be read.
pub(crate) fn of(pids: impl IntoIterator<Item = u32>) -> Option<Usage> {
    let mut usage: Option<Usage> = None;
    for pid in pids {
        let (Ok(stat), Ok(status)) = (
            std::fs::read_to_string(format!("/proc/{pid}/stat")),
            std::fs::read_to_string(format!("/proc/{pid}/status")),
        ) else {
            continue;
        };
        let (Some(ticks), Some(kilobytes)) = (cpu_ticks(&stat), resident_kilobytes(&status)) else {
            continue;
        };
        let sum = usage.get_or_insert(Usage { cpu_ms: 0, memory_mb: 0 });
        sum.cpu_ms = sum.cpu_ms.saturating_add(ticks.saturating_mul(1_000 / TICKS_PER_SECOND));
        // Kilobytes until the end, so many small processes are not each rounded up.
        sum.memory_mb = sum.memory_mb.saturating_add(kilobytes);
    }
    usage.map(|sum| Usage { memory_mb: sum.memory_mb.div_ceil(1_024), ..sum })
}

/// `utime + stime + cutime + cstime` from a `/proc/<pid>/stat` line. The command's name, in brackets, may hold
/// spaces and brackets of its own, so the fields are counted from the last `)`.
fn cpu_ticks(stat: &str) -> Option<u64> {
    let (_, after) = stat.rsplit_once(')')?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // After the name: state, ppid, pgrp, session, tty_nr, tpgid, flags, minflt, cminflt, majflt, cmajflt, then
    // utime, stime, cutime and cstime.
    let times = fields.get(11..15)?;
    times.iter().try_fold(0_u64, |sum, field| Some(sum.saturating_add(field.parse::<u64>().ok()?)))
}

/// `VmRSS` from `/proc/<pid>/status`, in kilobytes; absent for a kernel thread or a zombie.
fn resident_kilobytes(status: &str) -> Option<u64> {
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cpu_ticks_after_a_name_with_spaces_and_brackets() {
        let stat = "4242 (python3 (x) y) S 1 4242 4242 0 -1 4194304 1200 0 0 0 150 30 7 3 20 0 1 0 99 0 0";
        assert_eq!(cpu_ticks(stat), Some(190));
        assert_eq!(cpu_ticks("4242 (sh) S 1"), None);
    }

    #[test]
    fn reads_the_resident_set_and_nothing_from_a_zombie() {
        assert_eq!(resident_kilobytes("Name:\tpython3\nVmRSS:\t   20480 kB\n"), Some(20_480));
        assert_eq!(resident_kilobytes("Name:\tpython3\nState:\tZ (zombie)\n"), None);
    }

    #[test]
    fn reads_this_process_and_adds_up_processes() {
        let me = std::process::id();
        let one = of([me]).expect("this test's own process can be read");
        assert!(one.memory_mb > 0, "{one:?}");
        let twice = of([me, me]).unwrap();
        assert!(twice.memory_mb >= one.memory_mb && twice.memory_mb <= one.memory_mb * 2 + 1, "{twice:?}");
        assert_eq!(of([u32::MAX]), None, "no such process");
    }
}
