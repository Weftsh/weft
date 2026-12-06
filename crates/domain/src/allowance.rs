//! How much a team adds in a day on a hosted control plane (decision 0088): its allowance of projects and of
//! servers, counted over the 24 hours before now whether or not what it added is still there
//! (`specs/tla/Allowance.tla`).

use std::fmt;
use std::time::Duration;

/// The window an allowance counts over.
pub const DAY: Duration = Duration::from_secs(24 * 3600);

/// What a team's allowance counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Added {
    Project,
    Server,
}

impl Added {
    pub const ALL: [Self; 2] = [Self::Project, Self::Server];

    /// As a store keeps it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Server => "server",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// "1 project", "10 projects".
    fn counted(self, count: u32) -> String {
        format!("{count} {}{}", self.as_str(), if count == 1 { "" } else { "s" })
    }
}

/// How many of each a team may add in a day; `None` for any number, as on a self-hosted control plane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Allowances {
    pub projects: Option<u32>,
    pub servers: Option<u32>,
}

impl Allowances {
    pub const fn of(self, kind: Added) -> Option<u32> {
        match kind {
            Added::Project => self.projects,
            Added::Server => self.servers,
        }
    }
}

/// A team at its allowance: what it added, and how long until the next may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spent {
    pub kind: Added,
    pub allowance: u32,
    pub wait: Duration,
}

impl fmt::Display for Spent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "This team has added {} in the last 24 hours, as many as this control plane allows in a day: the next \
             can be added {}.",
            self.kind.counted(self.allowance),
            wait_words(self.wait)
        )
    }
}

impl std::error::Error for Spent {}

/// How long to wait, in words, rounded up: "in a minute", "in 5 minutes", "in 1 hour", "in 24 hours".
pub fn wait_words(wait: Duration) -> String {
    let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    if seconds <= 60 {
        return "in a minute".to_owned();
    }
    if seconds < 3600 {
        return format!("in {} minutes", seconds.div_ceil(60));
    }
    match seconds.div_ceil(3600) {
        1 => "in 1 hour".to_owned(),
        hours => format!("in {hours} hours"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_to_wait_rounded_up() {
        let words = |seconds| wait_words(Duration::from_secs(seconds));
        assert_eq!(words(0), "in a minute");
        assert_eq!(words(60), "in a minute");
        assert_eq!(words(61), "in 2 minutes");
        assert_eq!(words(3599), "in 60 minutes");
        assert_eq!(words(3600), "in 1 hour");
        assert_eq!(words(3601), "in 2 hours");
        assert_eq!(words(24 * 3600), "in 24 hours");
        assert_eq!(wait_words(Duration::from_millis(60_001)), "in 2 minutes");
    }

    #[test]
    fn a_spent_allowance_says_what_was_added_and_when_the_next_may_be() {
        let spent = Spent { kind: Added::Project, allowance: 10, wait: Duration::from_secs(3 * 3600) };
        assert_eq!(
            spent.to_string(),
            "This team has added 10 projects in the last 24 hours, as many as this control plane allows in a day: \
             the next can be added in 3 hours."
        );
        let one = Spent { kind: Added::Server, allowance: 1, wait: DAY };
        assert!(one.to_string().starts_with("This team has added 1 server in the last 24 hours"), "{one}");
    }

    #[test]
    fn reads_back_what_a_store_keeps() {
        for kind in Added::ALL {
            assert_eq!(Added::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(Added::parse("build"), None);
    }

    #[test]
    fn counts_only_what_the_operator_set() {
        let allowances = Allowances { projects: Some(10), servers: None };
        assert_eq!(allowances.of(Added::Project), Some(10));
        assert_eq!(allowances.of(Added::Server), None);
        assert_eq!(Allowances::default().of(Added::Project), None);
    }
}
