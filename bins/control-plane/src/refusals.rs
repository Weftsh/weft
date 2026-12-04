//! The control plane's part of the access log (decision 0059). A person signed in with GitHub whom a project's
//! policy keeps out is refused here, at sign-in, before any grant reaches a router, so the refusal is logged from
//! here: the project's logs, as the process `access`, once a minute for each person and host, and at most
//! `LINES_A_MINUTE` lines a minute for a project, as a router writes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

/// The most refusals logged for one project in a minute.
pub(crate) const LINES_A_MINUTE: usize = 200;

const MINUTE_MS: u64 = 60_000;

#[derive(Debug, Default)]
struct Minute {
    start: u64,
    /// Project, host and person already logged this minute.
    logged: BTreeSet<(String, String, String)>,
    /// Lines logged this minute, by project.
    lines: BTreeMap<String, usize>,
}

/// The refusals logged this minute, in this control plane.
#[derive(Debug, Default)]
pub(crate) struct Refusals {
    minute: Mutex<Minute>,
}

impl Refusals {
    /// Whether refusing `login` at `host` of `project` at `now_ms` is logged: the first such refusal this minute,
    /// while the project has room.
    pub(crate) fn first(&self, now_ms: u64, project: &str, host: &str, login: &str) -> bool {
        let start = now_ms - now_ms % MINUTE_MS;
        let mut minute = self.minute.lock().unwrap_or_else(PoisonError::into_inner);
        if minute.start != start {
            *minute = Minute { start, ..Minute::default() };
        }
        let lines = minute.lines.get(project).copied().unwrap_or(0);
        if lines >= LINES_A_MINUTE
            || !minute.logged.insert((project.to_owned(), host.to_owned(), login.to_ascii_lowercase()))
        {
            return false;
        }
        minute.lines.insert(project.to_owned(), lines + 1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: u64 = 1_796_400_000_000;

    #[test]
    fn logs_a_person_once_a_minute_for_each_host() {
        let refusals = Refusals::default();
        assert!(refusals.first(AT, "prj_shop", "a.test", "monalisa"));
        assert!(!refusals.first(AT + 30_000, "prj_shop", "a.test", "MonaLisa"), "the same person, again");
        assert!(refusals.first(AT + 30_000, "prj_shop", "b.test", "monalisa"), "another host");
        assert!(refusals.first(AT + 30_000, "prj_blog", "a.test", "monalisa"), "another project");
        assert!(refusals.first(AT + 60_000, "prj_shop", "a.test", "monalisa"), "the next minute");
    }

    #[test]
    fn logs_at_most_two_hundred_a_minute_for_a_project() {
        let refusals = Refusals::default();
        let logged =
            (0..250).filter(|i| refusals.first(AT, "prj_shop", "a.test", &format!("bot{i}"))).count();
        assert_eq!(logged, LINES_A_MINUTE);
        assert!(refusals.first(AT, "prj_blog", "a.test", "bot1"), "another project has its own room");
        assert!(refusals.first(AT + 60_000, "prj_shop", "a.test", "bot249"));
    }
}
