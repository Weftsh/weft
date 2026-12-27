//! The access log (decision 0059): every decision the gate makes on a protected host, counted by the minute for
//! each host, outcome, person or credential, and address, and once the minute ends written beside the agent as
//! lines of the project's logs from the process `access`. A project's minute holds at most `LINES_A_MINUTE`
//! lines and one more that counts what it did not itemise; paths are never written, as they may carry tokens.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use weft_contracts::{ACCESS_LOG_DIR as ACCESS_DIR, ACCESS_PROCESS, AgentLogLine};
use weft_domain::canonical;

/// The most lines a project's minute itemises.
pub(crate) const LINES_A_MINUTE: usize = 200;

/// The most minutes kept waiting for the agent: a day.
const KEPT_MINUTES: usize = 1_440;

const MINUTE_MS: u64 = 60_000;

/// How long a minute the server's disk will not take is held in memory for it: past that the oldest are let go.
const HELD_FOR: u64 = 15 * MINUTE_MS;

/// What the gate decided about one request, and on whose word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// A person the project's policy lets in, by their GitHub sign-in.
    Person(String),
    /// A person signed in with GitHub whom the policy keeps out.
    Refused(String),
    /// A share link, by its id; one made before links had ids has none (decision 0186).
    ShareLink(Option<String>),
    BypassToken,
    /// The server's own request: a cron, a background job or a smoke test, made with the key its agent keeps.
    ThisServer,
    /// A call from another of the team's apps, which a network the two share let in (decision 0167).
    Network(String),
    /// A call from another of the team's apps that no network let in, and why.
    RefusedCall {
        caller: String,
        why: String,
    },
    SentToSignIn,
    NoCredential,
    BadShareLink,
    BadSignInLink,
    BadBypassToken,
}

impl Seen {
    /// Whether it let the request in.
    pub(crate) const fn allowed(&self) -> bool {
        match self {
            Self::Person(_)
            | Self::ShareLink(_)
            | Self::BypassToken
            | Self::ThisServer
            | Self::Network(_) => true,
            Self::Refused(_)
            | Self::RefusedCall { .. }
            | Self::SentToSignIn
            | Self::NoCredential
            | Self::BadShareLink
            | Self::BadSignInLink
            | Self::BadBypassToken => false,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::Person(login) => format!("allowed {login} (GitHub)"),
            Self::Refused(login) => format!("refused {login} (GitHub)"),
            Self::ShareLink(Some(id)) => format!("allowed share link {id}"),
            Self::ShareLink(None) => "allowed a share link".to_owned(),
            Self::BypassToken => "allowed a bypass token".to_owned(),
            Self::ThisServer => {
                "allowed this server's own request (a cron, a background job or a smoke test)".to_owned()
            }
            Self::Network(caller) => format!("allowed a call from {caller} (a private network)"),
            Self::RefusedCall { caller, why } => format!("refused a call from {caller} ({why})"),
            Self::SentToSignIn => "sent a browser to sign in".to_owned(),
            Self::NoCredential => "refused a request with no session or token".to_owned(),
            Self::BadShareLink => "refused a share link that does not work".to_owned(),
            Self::BadSignInLink => "refused a sign-in link that does not work".to_owned(),
            Self::BadBypassToken => "refused a bypass token that does not work".to_owned(),
        }
    }
}

/// Where the request was decided: its project, the revision its host routes to, and the host.
#[derive(Debug, Clone, Copy)]
pub(crate) struct At<'a> {
    pub(crate) project: &'a str,
    pub(crate) revision: &'a str,
    pub(crate) host: &'a str,
}

/// One line of a minute: its host, what was decided, and from where.
type Key = (String, String, String);

#[derive(Debug, Default)]
struct Minute {
    /// Each line's revision and how many requests it counts.
    lines: BTreeMap<Key, (String, u64)>,
    /// Requests past the itemised lines, and the revision of the first.
    untold: Option<(String, u64)>,
}

#[derive(Debug, Default)]
pub(crate) struct AccessLog {
    /// By minute (its start, in milliseconds since the epoch), then project.
    minutes: Mutex<BTreeMap<(u64, String), Minute>>,
    unwritten: Mutex<Unwritten>,
}

/// The minutes that ended and could not be written, by their start, and the minute in which that was last tried: they
/// are tried again in the one after.
#[derive(Debug, Default)]
struct Unwritten {
    minutes: BTreeMap<u64, Vec<AgentLogLine>>,
    tried_in: Option<u64>,
}

impl Unwritten {
    /// Writes `closed` and what an earlier turn could not, each minute whatever became of the others, and holds on to
    /// those the disk did not take; what the agent's folder has no room for is let go, as `write` says.
    fn write(
        &mut self,
        data_dir: &Path,
        closed: Vec<(u64, Vec<AgentLogLine>)>,
        now_ms: u64,
    ) -> std::io::Result<()> {
        for (minute, lines) in closed {
            self.minutes.entry(minute).or_default().extend(lines);
        }
        let mut failed = None;
        for (minute, lines) in std::mem::take(&mut self.minutes) {
            let Err(error) = write(data_dir, minute, &lines) else { continue };
            let no_room = error.get_ref().is_some_and(|why| why.is::<NoRoom>());
            if !no_room && minute.saturating_add(HELD_FOR) > now_ms {
                self.minutes.insert(minute, lines);
            }
            failed.get_or_insert(error);
        }
        self.tried_in = (!self.minutes.is_empty()).then_some(now_ms / MINUTE_MS);
        failed.map_or(Ok(()), Err)
    }
}

/// A minute left out on purpose: a day of them waits for the agent already.
#[derive(Debug, thiserror::Error)]
#[error("{folder} holds a day of access lines the agent has not taken: the minute at {minute} is dropped")]
struct NoRoom {
    folder: String,
    minute: u64,
}

impl AccessLog {
    fn minutes(&self) -> MutexGuard<'_, BTreeMap<(u64, String), Minute>> {
        self.minutes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a decision made at `at_ms` about a request from `address` (none when no connection says).
    pub(crate) fn saw(&self, at_ms: u64, at: At<'_>, seen: &Seen, address: Option<IpAddr>) {
        let from = address.map_or_else(|| "an unknown address".to_owned(), |a| canonical(a).to_string());
        let key = (at.host.to_owned(), seen.said(), from);
        let mut minutes = self.minutes();
        let minute = minutes.entry((at_ms - at_ms % MINUTE_MS, at.project.to_owned())).or_default();
        let full = minute.lines.len() >= LINES_A_MINUTE;
        match minute.lines.get_mut(&key) {
            Some((_, requests)) => *requests += 1,
            None if !full => {
                minute.lines.insert(key, (at.revision.to_owned(), 1));
            }
            None => minute.untold.get_or_insert_with(|| (at.revision.to_owned(), 0)).1 += 1,
        }
    }

    /// Writes every minute that ended by `now_ms` beside the agent, with those the disk did not take before.
    pub(crate) fn write_closed(&self, data_dir: &Path, now_ms: u64) -> std::io::Result<()> {
        let mut unwritten = self.unwritten.lock().unwrap_or_else(PoisonError::into_inner);
        if unwritten.tried_in == Some(now_ms / MINUTE_MS) {
            return Ok(());
        }
        unwritten.write(data_dir, self.closed(now_ms), now_ms)
    }

    /// Writes every minute there is, the one in progress too: the router is stopping.
    pub(crate) fn write_every(&self, data_dir: &Path, now_ms: u64) -> std::io::Result<()> {
        let mut unwritten = self.unwritten.lock().unwrap_or_else(PoisonError::into_inner);
        unwritten.write(data_dir, self.every(), now_ms)
    }

    /// Takes every minute that ended by `now_ms`, each as the lines it is logged as.
    pub(crate) fn closed(&self, now_ms: u64) -> Vec<(u64, Vec<AgentLogLine>)> {
        let current = now_ms - now_ms % MINUTE_MS;
        let mut minutes = self.minutes();
        let open = minutes.split_off(&(current, String::new()));
        Self::logged(std::mem::replace(&mut *minutes, open))
    }

    /// Takes every minute, the one in progress too: for a router that stops, whose part of that minute the router
    /// after it adds to.
    fn every(&self) -> Vec<(u64, Vec<AgentLogLine>)> {
        Self::logged(std::mem::take(&mut *self.minutes()))
    }

    fn logged(taken: BTreeMap<(u64, String), Minute>) -> Vec<(u64, Vec<AgentLogLine>)> {
        let mut by_minute: BTreeMap<u64, Vec<AgentLogLine>> = BTreeMap::new();
        for ((start, project), minute) in taken {
            by_minute.entry(start).or_default().extend(lines(start, &project, minute));
        }
        by_minute.into_iter().collect()
    }
}

fn requests(count: u64) -> String {
    if count == 1 { "1 request".to_owned() } else { format!("{count} requests") }
}

fn lines(start: u64, project: &str, minute: Minute) -> Vec<AgentLogLine> {
    let line = |revision: String, text: String| AgentLogLine {
        project: project.to_owned(),
        revision,
        process: ACCESS_PROCESS.to_owned(),
        at: start,
        text,
    };
    let mut lines: Vec<AgentLogLine> = minute
        .lines
        .into_iter()
        .map(|((host, said, from), (revision, count))| {
            line(revision, format!("{said} from {from} at {host}: {}", requests(count)))
        })
        .collect();
    if let Some((revision, count)) = minute.untold {
        let text = format!(
            "{} not itemised this minute: a router writes {LINES_A_MINUTE} access lines a minute for each project",
            requests(count)
        );
        lines.push(line(revision, text));
    }
    lines
}

/// Writes a minute's lines beside the agent, written beside and renamed into place, joining any already there
/// for that minute. A day of minutes the agent has not taken is as many as are kept: past that, the minute is
/// refused.
fn write(data_dir: &Path, minute: u64, lines: &[AgentLogLine]) -> std::io::Result<()> {
    let dir = data_dir.join(ACCESS_DIR);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{minute}.json"));
    let mut kept: Vec<AgentLogLine> = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let waiting = std::fs::read_dir(&dir)?.count();
            if waiting >= KEPT_MINUTES {
                return Err(std::io::Error::other(NoRoom { folder: dir.display().to_string(), minute }));
            }
            Vec::new()
        }
        Err(error) => return Err(error),
    };
    kept.extend_from_slice(lines);
    crate::whole::write(&path, &serde_json::to_vec(&kept).map_err(std::io::Error::other)?)
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
