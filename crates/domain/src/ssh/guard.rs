//! The service that blocks SSH guessing: whether it is on, by root's choice or the server's default, and the report it
//! leaves for others to read. Its firewall rules are in [`super::guard_rules`].

use std::time::Duration;

use crate::lockdown::LOCKDOWN_TABLE;
use crate::one_line::SaidReason;
use crate::time::Timestamp;

/// The command root runs.
pub const COMMAND_FILE: &str = "/usr/local/bin/weft-ssh-guard";
/// Where root says `on` or `off`. Weft writes no such file by itself.
pub const CHOICE_FILE: &str = "/etc/weft/ssh-guard";
/// The firewall rules the install wrote: they hold [`LOCKDOWN_TABLE`] on a server Weft made (decision 0108).
pub const FIREWALL_FILE: &str = "/etc/weft/firewall.nft";
/// Where the service leaves its [`GuardReport`], as JSON.
pub const REPORT_FILE: &str = "/run/weft-runtime/ssh-guard.json";

/// How far from now, before or after, a report's time may be for it to be believed.
const REPORT_HOLDS: Duration = Duration::from_secs(5 * 60);

/// A file as its reader found it: its text, `None` where there is no such file, or why it could not be read.
pub type Found<'a> = Result<Option<&'a str>, &'a str>;

/// Whether the service blocks anybody, and who decided that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardChoice {
    /// Somebody wrote it in [`CHOICE_FILE`].
    Chosen(bool),
    /// Nobody did: on where Weft made the server, and off on one its owner connected.
    Default(bool),
    /// It cannot be known, for this reason: off, since blocking is what could shut somebody out.
    Unclear(SaidReason),
}

impl GuardChoice {
    /// The choice by what [`CHOICE_FILE`] and, where there is none, [`FIREWALL_FILE`] hold.
    #[must_use]
    pub fn read(choice: Found<'_>, firewall: Found<'_>) -> Self {
        let unread = |file, why| Self::Unclear(format!("{file} cannot be read: {why}").into());
        match choice {
            Ok(Some(text)) => match text.trim() {
                "on" => Self::Chosen(true),
                "off" => Self::Chosen(false),
                other => Self::Unclear(format!("{CHOICE_FILE} holds neither on nor off: `{other}`").into()),
            },
            Ok(None) => match firewall {
                Ok(rules) => Self::Default(rules.is_some_and(locks_down)),
                Err(why) => unread(FIREWALL_FILE, why),
            },
            Err(why) => unread(CHOICE_FILE, why),
        }
    }

    #[must_use]
    pub const fn on(&self) -> bool {
        matches!(self, Self::Chosen(true) | Self::Default(true))
    }
}

/// Whether `rules` fill Weft's lockdown table: a line that only names it, in a comment or to delete it, does not.
fn locks_down(rules: &str) -> bool {
    rules.lines().any(|line| line.split_whitespace().eq(["table", "inet", LOCKDOWN_TABLE, "{"]))
}

/// What the service says of itself in [`REPORT_FILE`]: how many addresses it blocks, and never which.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GuardReport {
    pub on: bool,
    /// How many addresses are blocked, an IPv6 /64 counted as one.
    pub blocked: u64,
    pub written_at: Timestamp,
}

impl GuardReport {
    /// The report as `read` from its file, where it still says how things stand at `now`: `None`, not known, for one
    /// older than 5 minutes, one from more than 5 minutes ahead, and what is no such report.
    pub fn known<E>(read: Result<Self, E>, now: Timestamp) -> Option<Self> {
        read.ok().filter(|report| {
            now.since(report.written_at) <= REPORT_HOLDS && report.written_at.since(now) <= REPORT_HOLDS
        })
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
