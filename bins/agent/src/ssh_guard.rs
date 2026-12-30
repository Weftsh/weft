//! The SSH guard of the runtime service: on a server Weft made, or where root chose it, whoever keeps guessing SSH
//! passwords is shut out of SSH alone for ten minutes (`weft_domain::ssh`, decision 2042). It runs on a thread of its
//! own, so that apps never wait for it. Root turns it on or off with the [`command`] `weft-ssh-guard`.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use weft_adapter_system::SystemClock;
use weft_domain::Timestamp;
use weft_domain::ssh::guard::{CHOICE_FILE, FIREWALL_FILE, GuardChoice, GuardReport, REPORT_FILE};
use weft_ports::Clock;

use crate::lasting::lasting;
use crate::ssh_guard_rules::{Programs, Table};
use crate::ssh_keys_only::put;

#[path = "ssh_guard_command.rs"]
pub mod command;
#[path = "ssh_guard_journal.rs"]
mod journal;

use journal::Count;

/// How often root's choice and the journal are read: the choice is followed within 10 seconds.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How long after one look at the table and sshd's ports comes the next, also when something failed: what changed is
/// followed within a minute.
const AGAIN: Duration = Duration::from_secs(40);
/// How long sshd, nft or one run of journalctl may take.
const LIMIT: Duration = Duration::from_secs(5);

/// Why wrong passwords through keyboard-interactive are not counted on some servers.
const HOST_NAMES: &str = "sshd writes host names in place of addresses (`UseDNS yes`)";

/// Starts the guard and comes back at once. Whatever happens to it, the service goes on.
pub(crate) fn start() {
    let mut guard = Guard::under(Path::new("/"), Path::new(""));
    let follow = move || {
        loop {
            guard.look_now();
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

/// The files the guard reads, and the one it writes.
#[derive(Debug)]
struct Files {
    choice: PathBuf,
    firewall: PathBuf,
    report: PathBuf,
}

impl Files {
    fn under(root: &Path) -> Self {
        let at = |file: &str| root.join(file.trim_start_matches('/'));
        Self { choice: at(CHOICE_FILE), firewall: at(FIREWALL_FILE), report: at(REPORT_FILE) }
    }

    fn choice(&self) -> GuardChoice {
        let (choice, firewall) = (found(&self.choice), found(&self.firewall));
        GuardChoice::read(
            choice.as_ref().map(Option::as_deref).map_err(String::as_str),
            firewall.as_ref().map(Option::as_deref).map_err(String::as_str),
        )
    }
}

/// Root's choice, and when its file was written: written again it is a new one, whatever it said before.
type Chosen = (GuardChoice, Option<Timestamp>);

/// The guard of one server, as the service keeps it from one look to the next.
pub struct Guard {
    files: Files,
    table: Table,
    reader: journal::Programs,
    /// The choice last followed.
    chosen: Option<Chosen>,
    /// When the table was last brought in line with it.
    kept: Option<Instant>,
    /// Who tries to sign in, counted while the guard is on.
    count: Option<Count>,
    /// When the guard was last seen to be off, also by the service before this one.
    off_at: Option<Timestamp>,
    /// Whether the service before this one may have left a table.
    left: bool,
    table_wrong: Warned,
    uncounted: Warned,
    blocking_wrong: Warned,
    reading_wrong: Warned,
    report_wrong: Warned,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guard").field("files", &self.files).finish_non_exhaustive()
    }
}

impl Guard {
    /// The guard of the server whose files are under `root` and whose programs are in `programs`, or on the `PATH` where
    /// that is empty.
    #[must_use]
    pub fn under(root: &Path, programs: &Path) -> Self {
        let table = Programs {
            nft: programs.join("nft"),
            sshd: programs.join("sshd"),
            sshd_folder: root.join("run/sshd"),
            limit: LIMIT,
        };
        let reader = journal::Programs {
            setpriv: programs.join("setpriv"),
            journalctl: programs.join("journalctl"),
            limit: LIMIT,
        };
        Self::new(Files::under(root), table, reader)
    }

    fn new(files: Files, programs: Programs, reader: journal::Programs) -> Self {
        // `/run` is emptied as the server starts, and so is the firewall: no report, no table.
        let before = found(&files.report);
        let off_at = before.as_ref().ok().and_then(Option::as_deref).and_then(|text| {
            let report: GuardReport = serde_json::from_str(text).ok()?;
            (!report.on).then_some(report.written_at)
        });
        Self {
            files,
            table: Table::new(programs),
            reader,
            chosen: None,
            kept: None,
            count: None,
            off_at,
            left: before != Ok(None) && off_at.is_none(),
            table_wrong: Warned::default(),
            uncounted: Warned::default(),
            blocking_wrong: Warned::default(),
            reading_wrong: Warned::default(),
            report_wrong: Warned::default(),
        }
    }

    /// One look of the service's, now.
    pub fn look_now(&mut self) {
        self.look(Instant::now(), SystemClock.now());
    }

    /// Reads the choice and follows it: the table where the choice changed or the last time was long enough ago, and
    /// while it is on the journal, each time. Then says how that stands, as of `clock`, the time from before all this: a
    /// report from after root's choice was written goes by that choice (`specs/tla/SshGuardChoice.tla`).
    fn look(&mut self, now: Instant, clock: Timestamp) {
        let chosen = self.choice();
        let anew = self.chosen.as_ref() != Some(&chosen);
        if anew || self.kept.is_none_or(|at| now.duration_since(at) >= AGAIN) {
            self.see_to_the_table(&chosen.0);
            self.kept = Some(now);
        }
        let standing = if chosen.0.on() {
            if anew {
                // A time that is still to come would leave out every failure until then.
                let began = chosen.1.max(self.off_at).unwrap_or(Timestamp::from_millis(0)).min(clock);
                self.count = Some(Count::new(self.reader.clone(), began));
            }
            self.block(clock).map(|blocked| (true, blocked))
        } else {
            self.count = None;
            self.off_at = Some(clock);
            (self.table.gone() || self.untouched(&chosen.0)).then_some((false, 0))
        };
        self.chosen = Some(chosen);
        let reported = self.report(standing, clock);
        if let Some(error) = self.report_wrong.news(reported.map_err(|error| error.to_string())) {
            tracing::warn!(error, "cannot write how the SSH guard stands: trying again");
        }
    }

    /// Brings the table in line with `choice`, and warns of what is wrong with it and of whom it cannot count.
    fn see_to_the_table(&mut self, choice: &GuardChoice) {
        let done = self.follow(choice);
        if let Some(error) = self.table_wrong.news(done) {
            tracing::warn!(error, "the firewall table that guards SSH is not as it should be: trying again");
        }
        let counted = if self.table.uncounted() { Err(HOST_NAMES.to_owned()) } else { Ok(()) };
        if let Some(error) = self.uncounted.news(counted) {
            tracing::warn!(
                error,
                "wrong passwords through keyboard-interactive are not counted on this server, so the SSH guard \
                 blocks nobody for them: `UseDNS no` in sshd's settings makes them count"
            );
        }
    }

    fn follow(&mut self, choice: &GuardChoice) -> Result<(), String> {
        match choice {
            on if on.on() => self.table.keep(),
            _ if self.untouched(choice) => Ok(()),
            GuardChoice::Unclear(why) => self.table.remove().and(Err(why.to_string())),
            _ => self.table.remove(),
        }
    }

    /// A server its owner connected, whose root said nothing: nothing is run there.
    fn untouched(&self, choice: &GuardChoice) -> bool {
        matches!(choice, GuardChoice::Default(false)) && !self.table.touched() && !self.left
    }

    /// Blocks whom the journal says to, and answers how many are blocked: `None` while the rules are not loaded or the
    /// journal is not read to its end.
    fn block(&mut self, clock: Timestamp) -> Option<usize> {
        let count = self.count.as_mut().filter(|_| self.table.loaded())?;
        let (blocks, unread) = match count.blocks(clock) {
            Ok(blocks) => (blocks, Ok(())),
            Err(why) => (None, Err(why)),
        };
        if let Some(error) = self.reading_wrong.news(unread) {
            tracing::warn!(
                error,
                "cannot read who tries to sign in over SSH, so nobody new is blocked: trying again"
            );
        }
        let blocks = blocks?;
        let held = self.table.hold(&blocks, clock);
        let holds = held.is_ok();
        if let Some(error) = self.blocking_wrong.news(held) {
            tracing::warn!(error, "cannot shut anybody out of SSH in the firewall: trying again");
        }
        if !holds {
            // Somebody may have removed the table: the next look sees to it.
            self.kept = None;
        }
        holds.then_some(blocks.len())
    }

    /// Leaves for others whether the guard is on and how many it blocks. Where neither on nor off is true, there is no
    /// report.
    fn report(&self, standing: Option<(bool, usize)>, written_at: Timestamp) -> std::io::Result<()> {
        let Some((on, blocked)) = standing else {
            return match std::fs::remove_file(&self.files.report) {
                Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        };
        let report = GuardReport { on, blocked: u64::try_from(blocked).unwrap_or(u64::MAX), written_at };
        put(&self.files.report, &serde_json::to_string(&report)?, 0o644)
    }

    fn choice(&self) -> Chosen {
        // Its time first: a file that is replaced in between is a new choice at the next look.
        let written = std::fs::metadata(&self.files.choice).and_then(|is| is.modified()).ok();
        let written = written.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        let written = written.and_then(|since| u64::try_from(since.as_millis()).ok());
        (self.files.choice(), written.map(Timestamp::from_millis))
    }
}

/// What was last warned of, until it is over.
#[derive(Default)]
struct Warned(Option<String>);

impl Warned {
    /// What went wrong, where that was not said yet: it is warned of once, not at each try.
    fn news(&mut self, done: Result<(), String>) -> Option<String> {
        let before = std::mem::replace(&mut self.0, done.err());
        self.0.clone().filter(|_| self.0 != before)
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
