//! How many files a Dockerfile build (and the agent process) may have open at once (decision 0204): the same
//! ceiling runc gives a running app (`weft-adapter-runc`'s `OPEN_FILES`), never above the process's hard limit
//! unless this process is root (the runtime service), so an upgrade without rewriting the systemd unit still
//! raises the soft limit that systemd left at 1,024.

use rustix::io::Errno;
use rustix::process::{Resource, Rlimit, getrlimit, getuid, setrlimit};

/// The most files a build step or the agent may have open at once: enough for a real `npm install`.
pub const OPEN_FILES: u64 = 65_536;

/// Soft and hard `nofile` for buildah's `--ulimit`, at most `OPEN_FILES` and never above the agent's hard limit.
pub(crate) fn for_host() -> Option<u64> {
    // Prefer the live hard limit (after `raise`), then `/proc/self/limits` as a fallback.
    let hard = getrlimit(Resource::Nofile).maximum.or_else(host_hard);
    for_hard(hard)
}

/// As `for_host`, from a hard limit already read (tests).
pub(crate) fn for_hard(hard: Option<u64>) -> Option<u64> {
    hard.map(|hard| hard.min(OPEN_FILES))
}

/// `nofile=soft:hard` as buildah's `--ulimit` takes it.
pub(crate) fn arg(n: u64) -> String {
    format!("nofile={n}:{n}")
}

/// `--ulimit` and its value for every `buildah build`, when the host's hard limit is known.
pub(crate) fn argv() -> Option<[String; 2]> {
    for_host().map(|n| ["--ulimit".to_owned(), arg(n)])
}

/// Raises this process's open-file soft limit toward [`OPEN_FILES`] (decision 0204).
///
/// Never asks for more than the current hard limit unless this process is root, in which case the hard limit is
/// raised too when it is below the ceiling. Root that may not raise it (no `CAP_SYS_RESOURCE`, as in many
/// containers) gets all the hard limit allows, as anyone else does. Idempotent: already-high limits are left alone. Returns the soft
/// limit in effect afterwards.
pub fn raise() -> Result<u64, String> {
    let root = getuid().as_raw() == 0;
    raise_from(getrlimit(Resource::Nofile), root, |next| setrlimit(Resource::Nofile, next))
}

/// As [`raise`], from limits already read and with what sets them handed in (tests).
fn raise_from(before: Rlimit, root: bool, set: impl Fn(Rlimit) -> Result<(), Errno>) -> Result<u64, String> {
    let Some(next) = desired(before.current, before.maximum, root) else {
        return Ok(before.current.unwrap_or(OPEN_FILES));
    };
    let soft = next.current.unwrap_or(OPEN_FILES);
    match set(next) {
        Ok(()) => Ok(soft),
        Err(Errno::PERM) if root => raise_from(before, false, set),
        Err(e) => Err(format!("cannot raise open-file limit: {e}")),
    }
}

/// The `Rlimit` to apply, if soft (and as root, hard) need raising toward [`OPEN_FILES`].
pub(crate) fn desired(soft: Option<u64>, hard: Option<u64>, root: bool) -> Option<Rlimit> {
    let hard_n = hard.unwrap_or(u64::MAX);
    let soft_n = soft.unwrap_or(hard_n);
    let (new_hard, new_soft) = if root && hard_n < OPEN_FILES {
        (OPEN_FILES, OPEN_FILES)
    } else {
        let want = OPEN_FILES.min(hard_n);
        if soft_n >= want {
            return None;
        }
        (hard_n, want)
    };
    if soft_n >= new_soft && hard_n >= new_hard {
        return None;
    }
    Some(Rlimit { current: Some(new_soft), maximum: (new_hard != u64::MAX).then_some(new_hard) })
}

/// The hard limit on open files in `/proc/self/limits`; `unlimited` counts as none at all.
fn host_hard() -> Option<u64> {
    hard_from(&std::fs::read_to_string("/proc/self/limits").unwrap_or_default())
}

/// The hard limit on a `/proc/self/limits` text.
fn hard_from(limits: &str) -> Option<u64> {
    let line = limits.lines().find(|line| line.starts_with("Max open files"))?;
    let hard = line.trim_start_matches("Max open files").split_whitespace().nth(1)?;
    let n = hard.parse().unwrap_or(u64::MAX);
    (n > 0 && n != u64::MAX).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raises_to_sixty_five_thousand_when_the_host_allows_more() {
        assert_eq!(for_hard(Some(524_288)), Some(OPEN_FILES));
        assert_eq!(for_hard(Some(1_048_576)), Some(OPEN_FILES));
        assert_eq!(arg(OPEN_FILES), "nofile=65536:65536");
    }

    #[test]
    fn never_asks_for_more_than_the_hosts_hard_limit() {
        assert_eq!(for_hard(Some(20_000)), Some(20_000));
        assert_eq!(for_hard(Some(1_024)), Some(1_024));
        assert_eq!(for_hard(Some(1)), Some(1));
        assert_eq!(arg(20_000), "nofile=20000:20000");
    }

    #[test]
    fn skips_a_raise_when_the_hard_limit_is_unknown_or_unlimited() {
        assert_eq!(for_hard(None), None);
        assert_eq!(
            hard_from("Max open files            unlimited            unlimited            files\n"),
            None
        );
        assert_eq!(hard_from(""), None);
        assert_eq!(argv().is_some(), for_host().is_some());
    }

    #[test]
    fn reads_the_hard_limit_from_procs_limits() {
        let limits = "Limit                     Soft Limit           Hard Limit           Units\n\
                      Max open files            1024                 524288               files\n";
        assert_eq!(hard_from(limits), Some(524_288));
        assert_eq!(for_hard(hard_from(limits)), Some(OPEN_FILES));
    }

    #[test]
    fn desired_raises_a_soft_1024_under_a_high_hard_limit_on_upgrade() {
        let next = desired(Some(1_024), Some(524_288), false).expect("soft must rise");
        assert_eq!(next.current, Some(OPEN_FILES));
        assert_eq!(next.maximum, Some(524_288), "hard left alone for a non-root agent");
        assert!(desired(Some(OPEN_FILES), Some(524_288), false).is_none());
        assert!(desired(Some(524_288), Some(524_288), false).is_none());
    }

    #[test]
    fn desired_never_exceeds_a_low_hard_limit_unless_root() {
        assert_eq!(
            desired(Some(1_024), Some(1_024), false).map(|r| (r.current, r.maximum)),
            None,
            "non-root cannot raise hard"
        );
        let as_root = desired(Some(1_024), Some(1_024), true).expect("root raises hard");
        assert_eq!((as_root.current, as_root.maximum), (Some(OPEN_FILES), Some(OPEN_FILES)));
    }

    #[test]
    fn desired_treats_unlimited_hard_as_room_for_the_ceiling() {
        let next = desired(Some(1_024), None, false).expect("soft rises under unlimited hard");
        assert_eq!(next.current, Some(OPEN_FILES));
        assert_eq!(next.maximum, None);
    }

    /// Root in a container or on a cloud machine often lacks `CAP_SYS_RESOURCE`: it asked for a higher hard limit,
    /// was refused, and kept the soft limit it had.
    #[test]
    fn root_that_may_not_raise_the_hard_limit_gets_all_it_allows() {
        let set = std::cell::Cell::new((Some(1_024), Some(20_000)));
        let refuses = |next: Rlimit| {
            if next.maximum != Some(20_000) {
                return Err(Errno::PERM);
            }
            set.set((next.current, next.maximum));
            Ok(())
        };
        let before = Rlimit { current: Some(1_024), maximum: Some(20_000) };
        assert_eq!(raise_from(before, true, refuses), Ok(20_000));
        assert_eq!(set.get(), (Some(20_000), Some(20_000)));
        // The next start finds nothing left to raise, and is refused the same.
        let before = Rlimit { current: Some(20_000), maximum: Some(20_000) };
        assert_eq!(raise_from(before, true, refuses), Ok(20_000));
    }

    #[test]
    fn root_that_may_raise_the_hard_limit_ends_at_the_ceiling() {
        let before = Rlimit { current: Some(1_024), maximum: Some(20_000) };
        let set = |next: Rlimit| {
            assert_eq!((next.current, next.maximum), (Some(OPEN_FILES), Some(OPEN_FILES)));
            Ok(())
        };
        assert_eq!(raise_from(before, true, set), Ok(OPEN_FILES));
    }

    #[test]
    fn a_raise_refused_within_the_hard_limit_is_said() {
        let before = Rlimit { current: Some(1_024), maximum: Some(20_000) };
        assert!(raise_from(before, false, |_| Err(Errno::PERM)).is_err());
    }
}
