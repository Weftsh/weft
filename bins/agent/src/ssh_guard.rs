//! The SSH guard of the runtime service: on a server Weft made, or where root chose it, a firewall table that can shut an
//! address out of SSH alone (`weft_domain::ssh`). Nothing puts an address in it yet (#2031). It runs on a thread of its
//! own, so that apps never wait for it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use weft_domain::ssh::guard::{CHOICE_FILE, FIREWALL_FILE, GuardChoice};

use crate::lasting::lasting;
use crate::ssh_guard_rules::{Programs, Table};

/// How often root's choice is read, which is followed within 10 seconds.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How long after one look at the table and sshd's ports comes the next, also when something failed: what changed is
/// followed within a minute.
const AGAIN: Duration = Duration::from_secs(40);
/// How long sshd or nft may take.
const LIMIT: Duration = Duration::from_secs(5);

/// Starts the guard and comes back at once. Whatever happens to it, the service goes on.
pub(crate) fn start() {
    let programs = Programs {
        nft: PathBuf::from("nft"),
        sshd: PathBuf::from("sshd"),
        sshd_folder: PathBuf::from("/run/sshd"),
        limit: LIMIT,
    };
    let mut guard = Guard::new(PathBuf::from(CHOICE_FILE), PathBuf::from(FIREWALL_FILE), programs);
    let follow = move || {
        loop {
            guard.look(Instant::now());
            std::thread::sleep(LOOK_EVERY);
        }
    };
    let ended = || {
        tracing::error!(
            "the SSH guard ended: its firewall table stays as it is until this service starts again"
        );
    };
    if let Err(error) = lasting("weft-ssh-guard", follow, ended) {
        tracing::error!(%error, "cannot start the thread that guards SSH");
    }
}

struct Guard {
    choice_file: PathBuf,
    firewall_file: PathBuf,
    table: Table,
    /// The choice last followed, and when.
    followed: Option<(GuardChoice, Instant)>,
    /// What was last warned of, until it is over.
    warned: Option<String>,
}

impl Guard {
    fn new(choice_file: PathBuf, firewall_file: PathBuf, programs: Programs) -> Self {
        Self { choice_file, firewall_file, table: Table::new(programs), followed: None, warned: None }
    }

    /// Reads the choice, and follows it where it changed or the last time was long enough ago.
    fn look(&mut self, now: Instant) {
        let choice = self.choice();
        if let Some((followed, at)) = &self.followed
            && *followed == choice
            && now.duration_since(*at) < AGAIN
        {
            return;
        }
        let done = self.follow(&choice);
        self.followed = Some((choice, now));
        self.say(done);
    }

    fn follow(&mut self, choice: &GuardChoice) -> Result<(), String> {
        match choice {
            on if on.on() => self.table.keep(),
            // A server its owner connected, whose root said nothing: nothing is run there.
            GuardChoice::Default(_) if !self.table.touched() => Ok(()),
            GuardChoice::Unclear(why) => self.table.remove().and(Err(why.to_string())),
            _ => self.table.remove(),
        }
    }

    /// Warns of what went wrong once, not at each try.
    fn say(&mut self, done: Result<(), String>) {
        let wrong = done.err();
        if let Some(error) = wrong.as_ref().filter(|_| wrong != self.warned) {
            tracing::warn!(error, "the firewall table that guards SSH is not as it should be: trying again");
        }
        self.warned = wrong;
    }

    fn choice(&self) -> GuardChoice {
        let (choice, firewall) = (found(&self.choice_file), found(&self.firewall_file));
        GuardChoice::read(
            choice.as_ref().map(Option::as_deref).map_err(String::as_str),
            firewall.as_ref().map(Option::as_deref).map_err(String::as_str),
        )
    }
}

/// The text of `file`, `None` where there is no such file, or why it cannot be read.
fn found(file: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
#[path = "ssh_guard_tests.rs"]
mod tests;
