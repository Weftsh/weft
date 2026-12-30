//! `weft-ssh-guard`, which root runs to turn the block on SSH guessing on or off, on any server of Weft's (decision
//! 2042). It writes root's choice and waits until the runtime service reports that it follows it: nothing is said to be
//! on or off that the service has not done since (`specs/tla/SshGuardChoice.tla`). Nothing but root on the server runs
//! it: no operation of the API's reaches it.

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

use weft_adapter_system::SystemClock;
use weft_domain::Timestamp;
use weft_domain::ssh::guard::{CHOICE_FILE, GuardChoice, GuardReport};
use weft_domain::ssh::guesses::{BLOCK_LENGTH, GUESS_WINDOW, GUESSES, KNOWN_FOR};
use weft_ports::Clock;

use super::{Files, found};
use crate::ssh_keys_only::{Answer, put};

const USAGE: &str = "usage: sudo weft-ssh-guard on | off | status";
/// How long the service, which looks every five seconds, has to follow the choice.
const WITHIN: Duration = Duration::from_secs(15);
/// How often its report is read meanwhile.
const READ_EVERY: Duration = Duration::from_millis(100);
const SEE_WHY: &str = "To see why: journalctl -u weft-runtime";

/// Runs the command with these `words`, prints what it says, and answers the code to end with.
#[must_use]
pub fn on_this_server(words: &[String]) -> i32 {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    SshGuardCommand::under(Path::new("/"), WITHIN)
        .answer(&words, rustix::process::geteuid().is_root())
        .print()
}

/// The server the command runs on.
#[derive(Debug)]
pub struct SshGuardCommand {
    files: Files,
    within: Duration,
}

impl SshGuardCommand {
    /// The server whose files are under `root`, and whose service has as long as `within` to follow a choice.
    #[must_use]
    pub fn under(root: &Path, within: Duration) -> Self {
        Self { files: Files::under(root), within }
    }

    /// Does what `words` ask, for root alone.
    #[must_use]
    pub fn answer(&self, words: &[&str], as_root: bool) -> Answer {
        let act = match words {
            ["on"] => |server: &Self| server.choose(true),
            ["off"] => |server: &Self| server.choose(false),
            ["status"] => |server: &Self| Ok(server.which()),
            _ => return Answer { said: USAGE.to_owned(), code: 2 },
        };
        if !as_root {
            return Answer { said: "run this as root, or with sudo".to_owned(), code: 1 };
        }
        act(self).map_or_else(|said| Answer { said, code: 1 }, Answer::done)
    }

    fn choose(&self, on: bool) -> Result<String, String> {
        let text = format!("{}\n", word(on));
        // Written again it would be a new choice, from which the service counts anew: it would let go whom it blocks.
        if !self.holds(&text) {
            put(&self.files.choice, &text, 0o644)
                .map_err(|error| format!("Nothing was changed: cannot write {CHOICE_FILE}: {error}"))?;
        }
        let (written, began) = (SystemClock.now(), Instant::now());
        while !self.follows(on, written) {
            if began.elapsed() >= self.within {
                return Err(format!(
                    "The choice is written ({CHOICE_FILE} says {}), but it is not yet at work: Weft's runtime service did \
                     not say so within {} seconds.\n{SEE_WHY}",
                    word(on),
                    self.within.as_secs()
                ));
            }
            std::thread::sleep(READ_EVERY);
        }
        Ok(if on { is_on() } else { is_off() })
    }

    /// Whether the choice file is as this command writes it: root's, for nobody else to change.
    fn holds(&self, text: &str) -> bool {
        std::fs::symlink_metadata(&self.files.choice).is_ok_and(|is| {
            is.is_file() && is.uid() == rustix::process::geteuid().as_raw() && is.mode() & 0o022 == 0
        }) && found(&self.files.choice).is_ok_and(|found| found.as_deref() == Some(text))
    }

    /// Whether the service says so by a look it began after the choice was `written`, by the clock both go by.
    fn follows(&self, on: bool, written: Timestamp) -> bool {
        let now = SystemClock.now();
        self.report(now)
            .is_some_and(|report| report.on == on && report.written_at > written && report.written_at <= now)
    }

    fn report(&self, now: Timestamp) -> Option<GuardReport> {
        let text = found(&self.files.report).ok()??;
        GuardReport::known(serde_json::from_str(&text), now)
    }

    fn which(&self) -> String {
        let choice = self.files.choice();
        let chosen = match &choice {
            GuardChoice::Chosen(on) => format!("{}: root chose that ({CHOICE_FILE}).", word(*on)),
            GuardChoice::Default(true) => {
                "on: the default on a server Weft made. Nobody chose otherwise.".to_owned()
            }
            GuardChoice::Default(false) => {
                "off: the default on a server somebody connected. Nobody chose otherwise.".to_owned()
            }
            GuardChoice::Unclear(why) => format!("off, because {why}"),
        };
        let report = self.report(SystemClock.now());
        let blocked = match report.map(|report| report.blocked) {
            None => "How many addresses are blocked is not known.".to_owned(),
            Some(1) => "1 address is blocked.".to_owned(),
            Some(blocked) => format!("{blocked} addresses are blocked."),
        };
        let mut said = format!("The block on SSH guessing is set to {chosen}\n{blocked}");
        let last = match report {
            Some(report) if report.on == choice.on() => return said,
            Some(report) => format!("last said that it is {}", word(report.on)),
            None => "has left no report within the last five minutes".to_owned(),
        };
        said.push_str(&format!("\nThat choice is not at work: Weft's runtime service {last}.\n{SEE_WHY}"));
        said
    }
}

const fn word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn is_on() -> String {
    let minutes = |time: Duration| time.as_secs() / 60;
    format!(
        "The block on SSH guessing is on: {GUESSES} failed sign-ins from one address within {} minutes shut it out of SSH \
         for {} minutes.\nAn address somebody signed in from in the last {} days is never shut out.\n\
         To turn it off: sudo weft-ssh-guard off",
        minutes(GUESS_WINDOW),
        minutes(BLOCK_LENGTH),
        KNOWN_FOR.as_secs() / (24 * 60 * 60)
    )
}

fn is_off() -> String {
    "The block on SSH guessing is off, and every block is gone.\nTo turn it on: sudo weft-ssh-guard on"
        .to_owned()
}

#[cfg(test)]
#[path = "ssh_guard_command_tests.rs"]
mod tests;
