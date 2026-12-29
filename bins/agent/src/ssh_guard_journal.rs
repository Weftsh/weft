//! Who tries to sign in over SSH, by sshd's lines in the journal, and whom to block for it (decision 2042). The journal
//! is read in short runs of `journalctl`, each from where the last one ended, so there is none that has to be ended when
//! the service is. One that hangs ends with the thread that started it, however that ended (`setpriv --pdeathsig`).

use std::io::{ErrorKind, Read};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use weft_domain::Timestamp;
use weft_domain::ssh::guesses::{Block, GUESS_WINDOW, Guesses, KNOWN_FOR};
use weft_domain::ssh::lines::SshLine;

/// The lines the journal marks as sshd's and root's, in either of sshd's names. [`sshds`] holds them to that again.
const SSHDS: [&str; 6] = [
    "--quiet",
    "--output=json",
    "--output-fields=MESSAGE,_COMM,_UID",
    "_UID=0",
    "_COMM=sshd",
    "_COMM=sshd-session",
];

/// What `setpriv` ends with where the program it is to start is not there.
const NOT_THERE: i32 = 127;

/// How much of what it says went wrong is read, more than a pipe holds.
const MOST_ERRORS: u64 = 128 * 1024;

/// The programs the journal is read with.
#[derive(Debug, Clone)]
pub(crate) struct Programs {
    pub(crate) setpriv: PathBuf,
    pub(crate) journalctl: PathBuf,
    /// How long one run may take. What it read by then counts, and the next one goes on from there.
    pub(crate) limit: Duration,
}

/// The sign-ins of a server since the guard was turned on, and those that worked in the seven days before.
pub(crate) struct Count {
    journal: Journal,
    guesses: Guesses,
    /// When the guard was turned on: no failure from before it counts.
    began: Timestamp,
    /// Whether everything that was in the journal at first has been read.
    caught_up: bool,
}

impl Count {
    pub(crate) fn new(programs: Programs, began: Timestamp) -> Self {
        let journal = Journal { programs, last: None };
        Self { journal, guesses: Guesses::default(), began, caught_up: false }
    }

    /// Reads on, and answers the blocks that hold at `now`: `None` while there is more to read, since a sign-in that
    /// speaks for an address may be in it.
    pub(crate) fn blocks(&mut self, now: Timestamp) -> Result<Option<Vec<Block>>, String> {
        let (guesses, began) = (&mut self.guesses, if self.caught_up { None } else { Some(self.began) });
        let read_all = self.journal.read(&mut |line, at| match line {
            SshLine::Failed { from } if began.is_none_or(|began| at >= began) => {
                guesses.failed(from, at);
            }
            SshLine::SignedIn { from, .. } => guesses.signed_in(from, at),
            SshLine::Failed { .. } | SshLine::Neither => {}
        })?;
        self.caught_up |= read_all;
        Ok(read_all.then(|| self.guesses.blocks(now)))
    }
}

struct Journal {
    programs: Programs,
    /// The journal's own name for the last line that was read (its cursor).
    last: Option<String>,
}

impl Journal {
    /// Hands `heard` each line of sshd's that came after the last one read, and at first those of the days in which a
    /// sign-in counts. Answers whether that was all: at its limit it stops, and the next call goes on.
    fn read(&mut self, heard: &mut dyn FnMut(SshLine<'_>, Timestamp)) -> Result<bool, String> {
        // Who signed in seven days before a failure counts for it, also when that failure is read again later.
        let days = KNOWN_FOR + 2 * GUESS_WINDOW;
        let start = match &self.last {
            Some(last) => format!("--after-cursor={last}"),
            None => format!("--since=-{}s", days.as_secs()),
        };
        let words: Vec<&str> = std::iter::once(start.as_str()).chain(SSHDS).collect();
        let (programs, last) = (&self.programs, &mut self.last);
        let (mut held, mut moved) = (Vec::new(), false);
        let ended = programs.run(&words, &mut |printed| {
            held.extend_from_slice(printed);
            // What has no end yet waits for it. Where none comes, it was not read, and the next run starts with it.
            let Some(end) = held.iter().rposition(|byte| *byte == b'\n') else { return };
            for line in held.drain(..=end).collect::<Vec<_>>().split(|byte| *byte == b'\n') {
                let Ok(line) = serde_json::from_slice::<serde_json::Value>(line) else { continue };
                if let Some((said, at)) = sshds(&line) {
                    heard(SshLine::read(said), at);
                }
                if let Some(cursor) = text(&line, "__CURSOR") {
                    *last = Some(cursor.to_owned());
                    moved = true;
                }
            }
        })?;
        if !ended && !moved {
            return Err(format!("journalctl said nothing for {:?}, and was stopped", self.programs.limit));
        }
        if ended && self.last.is_none() {
            self.programs.has_a_journal()?;
        }
        Ok(ended)
    }
}

impl Programs {
    /// Runs `journalctl`, and answers whether it ended by itself, or was stopped at its limit.
    fn run(&self, words: &[&str], printed: &mut dyn FnMut(&[u8])) -> Result<bool, String> {
        let not_run = |error: std::io::Error| match error.kind() {
            ErrorKind::NotFound => "setpriv is not installed".to_owned(),
            _ => format!("journalctl did not run: {error}"),
        };
        let (errors, its_errors) = std::io::pipe().map_err(not_run)?;
        let mut command = Command::new(&self.setpriv);
        command.args(["--pdeathsig", "KILL"]).arg(&self.journalctl).arg("--no-pager").args(words);
        let ended = weft_os::printing_within(command.stderr(its_errors), self.limit, printed);
        // Its end of the pipe goes, so that reading what it said ends too.
        drop(command);
        let Some(status) = ended.map_err(not_run)? else { return Ok(false) };
        if status.success() {
            return Ok(true);
        }
        if status.code() == Some(NOT_THERE) {
            return Err("journalctl is not installed".to_owned());
        }
        let mut said = Vec::new();
        errors.take(MOST_ERRORS).read_to_end(&mut said).map_err(not_run)?;
        Err(format!("journalctl failed ({status}): {}", weft_os::output::ending(&said)))
    }

    /// An error where the journal has no line of anybody's: `journalctl` calls that a success, also where there is no
    /// journal.
    fn has_a_journal(&self) -> Result<(), String> {
        let mut any = false;
        self.run(&["--quiet", "--lines=1", "--output=cat"], &mut |printed| any |= !printed.is_empty())?;
        if any { Ok(()) } else { Err("this server keeps no journal".to_owned()) }
    }
}

/// What sshd says in a line of the journal, and when, by the fields the journal itself fills in: any user can write a
/// line that reads as sshd's, and none but root one that is marked as root's. A message that is not text (journalctl
/// gives bytes as numbers, and what is too long as null) says nothing.
fn sshds(line: &serde_json::Value) -> Option<(&str, Timestamp)> {
    let by_sshd = matches!(text(line, "_COMM")?, "sshd" | "sshd-session") && text(line, "_UID")? == "0";
    let micros: u64 = text(line, "__REALTIME_TIMESTAMP")?.parse().ok()?;
    let said = text(line, "MESSAGE").filter(|_| by_sshd)?;
    Some((said, Timestamp::from_millis(micros / 1000)))
}

fn text<'a>(line: &'a serde_json::Value, field: &str) -> Option<&'a str> {
    line.get(field)?.as_str()
}

#[cfg(test)]
#[path = "ssh_guard_journal_tests.rs"]
pub(crate) mod tests;
