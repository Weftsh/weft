//! The processes a container's network is made of, pasta and the holder it runs (`network`), each known by its pid
//! and when it started: what is ended is the process that was started, never one the system has since given its pid,
//! however long ago (an agent that stopped mid-build, a server's apps taken over by the next agent).

use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};

/// A process as the system knows it: its pid, and when it started (clock ticks after boot, the 22nd field of
/// `/proc/<pid>/stat`), which no later process given the same pid shares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Proc {
    pub(crate) pid: u32,
    start: u64,
}

impl Proc {
    /// The process that has `pid` now, if one has.
    pub(crate) fn now(pid: u32) -> Option<Self> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        Some(Self { pid, start: started(&stat)? })
    }

    /// As a file keeps it: `<pid> <start>`.
    pub(crate) fn kept(&self) -> String {
        format!("{} {}", self.pid, self.start)
    }

    /// Read back from what `kept` wrote.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let (pid, start) = text.trim().split_once(' ')?;
        Some(Self { pid: pid.parse().ok()?, start: start.parse().ok()? })
    }

    /// Whether it still runs, whatever it is named now: the same process, not ended.
    pub(crate) fn runs(&self) -> bool {
        std::fs::read_to_string(format!("/proc/{}/stat", self.pid))
            .is_ok_and(|stat| parsed(&stat).is_some_and(|(name, ..)| still(&stat, self.start, &[name])))
    }

    /// Whether it still runs, named one of `names`: the same process, not ended.
    pub(crate) fn runs_as(&self, names: &[&str]) -> bool {
        std::fs::read_to_string(format!("/proc/{}/stat", self.pid))
            .is_ok_and(|stat| still(&stat, self.start, names))
    }

    /// Sends it `KILL`, while it still runs named one of `names`.
    pub(crate) fn kill_as(&self, names: &[&str]) {
        if self.runs_as(names) {
            let pid = i32::try_from(self.pid).ok().and_then(Pid::from_raw);
            let _ = pid.map(|pid| kill_process(pid, Signal::KILL));
        }
    }
}

/// Whether a `/proc/<pid>/stat` line is of the process that started at `start`, named one of `names`, and has not
/// ended (`Z`: ended, and waiting to be reaped).
fn still(stat: &str, start: u64, names: &[&str]) -> bool {
    parsed(stat).is_some_and(|(name, state, _)| names.contains(&name) && state != 'Z')
        && started(stat) == Some(start)
}

/// When the process of a `/proc/<pid>/stat` line started: the 22nd field, the 20th after its name.
fn started(stat: &str) -> Option<u64> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// A process `parent` started, by its name: read from each process's `/proc/<pid>/stat`.
pub(crate) fn child_named(parent: u32, name: &str) -> Option<u32> {
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
        let (named, state, ppid) = parsed(&stat)?;
        (named == name && state != 'Z' && ppid == parent).then_some(pid)
    })
}

/// Waits until no process of the process group `group` runs, for no longer than `limit`.
pub(crate) fn group_ended(group: u32, limit: Duration) {
    let deadline = Instant::now() + limit;
    while group_runs(group) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Whether a process of the process group `group` runs: one that ended has let go of its files, reaped or not.
fn group_runs(group: u32) -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|entry| {
        std::fs::read_to_string(entry.path().join("stat")).is_ok_and(|stat| runs_in(&stat, group))
    })
}

/// Whether a `/proc/<pid>/stat` line is of a process that has not ended, in the process group `group`: the 5th field,
/// the 3rd after its name.
fn runs_in(stat: &str, group: u32) -> bool {
    let in_group = |rest: &str| rest.split_whitespace().nth(2)?.parse().ok().map(|its: u32| its == group);
    stat.rsplit_once(')').and_then(|(_, rest)| in_group(rest)) == Some(true)
        && parsed(stat).is_some_and(|(_, state, _)| !matches!(state, 'Z' | 'X'))
}

/// A `/proc/<pid>/stat` line (`<pid> (<name>) <state> <ppid> ...`) as its name, state and parent.
pub(crate) fn parsed(stat: &str) -> Option<(&str, char, u32)> {
    let (head, rest) = stat.rsplit_once(')')?;
    let (_, name) = head.split_once('(')?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    Some((name, state, fields.next()?.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::Command;

    use super::*;

    /// A stat line as the kernel writes one, of a process named `name` in `state`, started at `start`.
    fn stat(name: &str, state: char, start: u64) -> String {
        format!(
            "2855 ({name}) {state} 1 2854 2854 0 -1 4194624 92 0 0 0 1 0 0 0 20 0 1 0 {start} 2793472 393 18446744"
        )
    }

    #[test]
    fn knows_the_process_it_started_from_one_given_its_pid_since() {
        let pastas = ["pasta", "pasta.avx2"];
        assert!(still(&stat("pasta.avx2", 'S', 4711), 4711, &pastas));
        assert!(still(&stat("pasta", 'R', 4711), 4711, &pastas));
        assert!(
            !still(&stat("pasta", 'S', 9001), 4711, &pastas),
            "started later: another process, its pid reused"
        );
        assert!(!still(&stat("pasta", 'Z', 4711), 4711, &pastas), "ended, waiting to be reaped");
        assert!(!still(&stat("sleep", 'S', 4711), 4711, &pastas), "its pid since given another program");
        assert!(!still(&stat("not pasta", 'S', 4711), 4711, &pastas));
        assert!(!still("2855 (pasta) S 1", 4711, &pastas), "a line too short to say when it started");
        assert!(!still("", 4711, &pastas));
    }

    #[test]
    fn reads_a_process_name_state_and_parent_from_its_stat_line() {
        assert_eq!(parsed("2856 (sleep) S 2855 2854 2854 0"), Some(("sleep", 'S', 2855)));
        assert_eq!(parsed("7 (a (b) c) R 1 7"), Some(("a (b) c", 'R', 1)), "a name may hold brackets");
        assert_eq!(parsed("7 (sleep)"), None);
        assert_eq!(started(&stat("a (b) c", 'S', 77)), Some(77), "counted after the name, brackets and all");
    }

    #[test]
    fn keeps_a_process_in_a_file_and_reads_it_back() {
        let me = Proc::now(std::process::id()).unwrap();
        assert_eq!(Proc::read(&format!("{}\n", me.kept())), Some(me));
        assert_eq!(Proc::read("4242"), None, "a pid alone does not say which process it was");
        assert_eq!(Proc::read("x 1"), None);
        assert_eq!(Proc::now(u32::MAX), None);
    }

    /// Ended only while it is the process that was started, by name: a process started after it with its pid, or
    /// running another program, is left alone.
    #[test]
    fn kills_only_the_process_it_kept() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let kept = Proc::now(child.id()).unwrap();
        let later = Proc { start: kept.start + 1, ..kept };
        assert!(!later.runs_as(&["sleep"]));
        assert!(!kept.runs_as(&["nc"]));
        assert!(kept.runs_as(&["sleep"]));
        assert!(kept.runs() && !later.runs());
        kept.kill_as(&["sleep"]);
        assert_eq!(child.wait().unwrap().signal(), Some(9));
        assert!(!kept.runs_as(&["sleep"]) && !kept.runs(), "gone");
    }

    /// What pasta started still has the app's port once pasta itself was reaped, until it ends too (`PastaTries.tla`).
    #[test]
    fn waits_for_all_that_a_process_that_ended_had_started() {
        let started = |seconds: &str| {
            let mut leader = Command::new("sh");
            leader.args(["-c", &format!("sleep {seconds} & exit 1")]);
            let mut leader =
                std::os::unix::process::CommandExt::process_group(&mut leader, 0).spawn().unwrap();
            leader.wait().unwrap();
            leader.id()
        };
        let group = started("0.3");
        assert!(group_runs(group), "its child does, though it was reaped");
        group_ended(group, Duration::from_secs(600));
        assert!(!group_runs(group));
        let group = started("60");
        group_ended(group, Duration::from_millis(20));
        assert!(group_runs(group), "waited for no longer than it is told");
        weft_os::signal_group(group, weft_os::Signal::KILL);
    }

    #[test]
    fn reads_whether_a_process_of_a_group_runs_from_its_stat_line() {
        assert!(runs_in(&stat("a (b) c", 'S', 1), 2854));
        assert!(!runs_in(&stat("pasta", 'S', 1), 2855), "its pid, not its group");
        assert!(!runs_in(&stat("pasta", 'Z', 1), 2854), "ended: its files are closed");
        assert!(!runs_in("7 (pasta) S 1", 7) && !runs_in("", 0));
    }

    /// The holder is found as pasta's own child by name, never another program's.
    #[test]
    fn finds_a_child_by_its_name() {
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        let me = std::process::id();
        crate::runtime::tests::eventually(|| child_named(me, "sleep") == Some(child.id()));
        assert_eq!(child_named(me, "nc"), None);
        assert_eq!(child_named(child.id(), "sleep"), None);
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
