//! `weft-ssh-keys-only`, which root runs on a server somebody connected to turn SSH passwords off, or on again (decision
//! 2034). It refuses when that could lock them out, and takes its setting away again wherever sshd does not follow it.
//! Nothing but root on the server runs it: no operation of the API's reaches it.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_adapter_crypto::ssh_fingerprint;
use weft_adapter_system::SystemClock;
use weft_domain::ssh::keys_only::{
    Account, KEYS_ONLY, KEYS_ONLY_FILE, Logged, MADE_FILE, SshdSettings, includes_drop_ins, lets_in,
    turning_on,
};
use weft_domain::{HostFile, Timestamp};
use weft_ports::Clock;

use crate::host_files;
use crate::ssh_guard_rules::{ensure_folder, run};

#[path = "ssh_keys_only_command.rs"]
mod command;
#[path = "ssh_keys_only_files.rs"]
mod key_files;

pub(crate) use command::{leave_commands, put};

const USAGE: &str = "usage: sudo weft-ssh-keys-only on | off | status";
const CONFIG: &str = "/etc/ssh/sshd_config";
const DROP_INS: &str = "/etc/ssh/sshd_config.d";
/// How long sshd or systemctl may take, and how long the journal, which is read for seven days.
const LIMIT: Duration = Duration::from_secs(30);
const JOURNAL_LIMIT: Duration = Duration::from_secs(120);
/// The lines the journal marks as sshd's and root's, in either of sshd's names. `Logged` holds them to that again.
const JOURNAL: [&str; 8] = [
    "--no-pager",
    "--quiet",
    "--output=json",
    "--output-fields=MESSAGE,_COMM,_UID",
    "--since=-7days",
    "_UID=0",
    "_COMM=sshd",
    "_COMM=sshd-session",
];

/// What the command says, and the code it ends with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub said: String,
    pub code: i32,
}

impl Answer {
    pub(crate) fn done(said: String) -> Self {
        Self { said, code: 0 }
    }

    /// Prints it, what went wrong apart from the rest, and answers the code to end with.
    pub(crate) fn print(self) -> i32 {
        let Self { said, code } = self;
        // `println!` would panic where nobody reads it any more.
        let _ = if code == 0 {
            writeln!(std::io::stdout(), "{said}")
        } else {
            writeln!(std::io::stderr(), "{said}")
        };
        code
    }
}

/// Runs the command with these `words`, prints what it says, and answers the code to end with.
#[must_use]
pub fn on_this_server(words: &[String]) -> i32 {
    // A connection that breaks, or a Ctrl-C, must not end this between writing the setting and asking sshd about it.
    let _ = ctrlc::set_handler(|| ());
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let server = SshKeysOnly::under(Path::new("/"), Path::new(""));
    server.answer(&words, rustix::process::geteuid().is_root(), SystemClock.now()).print()
}

/// The file at [`KEYS_ONLY_FILE`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Setting {
    Absent,
    Wefts,
    /// Somebody changed it since, or it cannot be read: it is left alone.
    Theirs,
}

/// The server the command runs on.
#[derive(Debug)]
pub struct SshKeysOnly {
    root: PathBuf,
    programs: PathBuf,
}

impl SshKeysOnly {
    /// The server whose files are under `root` and whose programs are in `programs`, or on the `PATH` where that is empty.
    #[must_use]
    pub fn under(root: &Path, programs: &Path) -> Self {
        Self { root: root.to_owned(), programs: programs.to_owned() }
    }

    /// Does what `words` ask, for root alone.
    #[must_use]
    pub fn answer(&self, words: &[&str], as_root: bool, now: Timestamp) -> Answer {
        let act = match words {
            ["on"] => Self::turn_on,
            ["off"] => Self::turn_off,
            ["status"] => |server: &Self, _| server.which(),
            _ => return Answer { said: USAGE.to_owned(), code: 2 },
        };
        if !as_root {
            return Answer { said: "run this as root, or with sudo".to_owned(), code: 1 };
        }
        act(self, now).map_or_else(|said| Answer { said, code: 1 }, Answer::done)
    }

    fn turn_on(&self, now: Timestamp) -> Result<String, String> {
        let sshd = self.sshd().map_err(|why| format!("Nothing was changed: {why}"))?;
        let setting = self.setting();
        if !sshd.passwords && setting == Setting::Wefts {
            return Ok(format!("SSH passwords are off already.{}", self.exceptions()));
        }
        if !sshd.passwords && self.wefts_own_server() {
            return Ok(format!(
                "SSH passwords are off already: Weft made this server, and it has taken keys alone since its first \
                 boot. Nothing was changed.{}",
                self.exceptions()
            ));
        }
        if setting == Setting::Theirs {
            return Err(theirs());
        }
        let user = self.proof(&sshd, now).map_err(|why| refusal(&why, &sshd))?;
        self.write_setting()?;
        if let Err(why) = self.run("sshd", &["-t"]) {
            return Err(format!("sshd does not start with this setting: {why}\n{}", self.take_back(false)));
        }
        if let Err(why) = self.reload() {
            return Err(format!("sshd could not be told of the setting: {why}\n{}", self.take_back(true)));
        }
        match self.sshd() {
            Ok(sshd) if !sshd.passwords => Ok(format!(
                "SSH passwords are off: sshd takes keys alone.{}\n\
                 Keep this connection open, and try a second one now, as {user} did this week with a key. If it does not \
                 let you in, turn passwords on again here: sudo weft-ssh-keys-only off",
                self.exceptions()
            )),
            asked => {
                let undone = self.take_back(true);
                let why = asked.map_or_else(|why| format!("{why}\n"), |_| String::new());
                let lines = self.where_they_are_on();
                Err(format!(
                    "SSH passwords are still on, whatever Weft's setting says.\n{why}{lines}\n{undone}"
                ))
            }
        }
    }

    fn turn_off(&self, _: Timestamp) -> Result<String, String> {
        let done = match self.setting() {
            Setting::Theirs => return Err(theirs()),
            Setting::Absent => format!("Nothing was changed: there is no {KEYS_ONLY_FILE}."),
            Setting::Wefts => {
                self.remove_setting()?;
                self.reload().map_err(|why| {
                    format!("{KEYS_ONLY_FILE} is removed, but sshd could not be told: {why}")
                })?;
                format!("{KEYS_ONLY_FILE} is removed, and nothing else was changed.")
            }
        };
        Ok(format!("{}\n{done}", self.standing()?))
    }

    fn which(&self) -> Result<String, String> {
        let file = match self.setting() {
            Setting::Absent if self.wefts_own_server() => {
                format!("Weft made this server, whose setting is {MADE_FILE}.")
            }
            Setting::Absent => format!("Weft's setting is not there ({KEYS_ONLY_FILE})."),
            Setting::Wefts => format!("Weft's setting is there: {KEYS_ONLY_FILE}."),
            Setting::Theirs => theirs(),
        };
        Ok(format!("{}\n{file}", self.standing()?))
    }

    /// Whether passwords are on, as sshd says it.
    fn standing(&self) -> Result<String, String> {
        let on = self.sshd()?.passwords;
        Ok(if on {
            "SSH passwords are on.".to_owned()
        } else {
            format!("SSH passwords are off.{}", self.exceptions())
        })
    }

    /// An administrator who signed in within seven days by a key that still lets them in and is not Weft's, and after the
    /// last change to what sshd goes by; or why there is none.
    fn proof(&self, sshd: &SshdSettings, now: Timestamp) -> Result<String, String> {
        if !sshd.keys {
            return Err(
                "sshd lets nobody in by a key alone here (PubkeyAuthentication, AuthenticationMethods)."
                    .into(),
            );
        }
        let journal = run(&self.programs.join("journalctl"), &JOURNAL, JOURNAL_LIMIT)
            .map_err(|why| format!("The journal, which holds who signed in, cannot be read: {why}."))?;
        // On a server with no such group, root alone administers it.
        let sudo = self.run("getent", &["group", "sudo"]).unwrap_or_default();
        let mut last = BTreeMap::new();
        for (who, at) in journal.lines().filter_map(|line| signed_in(line, now)) {
            let known = last.entry(who).or_insert(at);
            *known = at.max(*known);
        }
        let mut why = "In the last seven days, nobody who administers this server signed in to it with a key that still \
                       lets them in."
            .to_owned();
        for ((user, key), at) in last {
            let passwd = self.run("getent", &["passwd", &user]).unwrap_or_default();
            let account = Account::of_an_administrator(&user, &passwd, &sudo)
                .filter(|account| account.name != "root" || sshd.root_by_key)
                .filter(|account| lets_in(&self.keys_of(account, sshd), &key, &ssh_fingerprint));
            let Some(account) = account else { continue };
            let Some(file) = self.changed_since(at, &account, sshd) else { return Ok(user) };
            why = format!(
                "{user} signed in with a key, but {file} was changed after that: sign in with it once more, to show that \
                 it still works."
            );
        }
        Err(why)
    }

    fn at(&self, file: &str) -> PathBuf {
        self.root.join(file.trim_start_matches('/'))
    }

    fn run(&self, program: &str, words: &[&str]) -> Result<String, String> {
        run(&self.programs.join(program), words, LIMIT)
    }

    fn sshd(&self) -> Result<SshdSettings, String> {
        ensure_folder(&self.at("/run/sshd"))?;
        let said = self.run("sshd", &["-T"])?;
        SshdSettings::read(&said).ok_or_else(|| "sshd does not say whether it takes passwords".to_owned())
    }

    /// Has sshd read its settings again. Its open connections stay. Where nobody has connected yet it may not run, and
    /// reads them as it starts.
    fn reload(&self) -> Result<(), String> {
        self.run("systemctl", &["try-reload-or-restart", "ssh.service"]).map(drop)
    }

    fn setting(&self) -> Setting {
        let file = self.at(KEYS_ONLY_FILE);
        match (host_files::is_there(&file), host_files::file(&file)) {
            (Some(false), _) => Setting::Absent,
            (_, HostFile::Said(text)) if text == KEYS_ONLY => Setting::Wefts,
            _ => Setting::Theirs,
        }
    }

    fn wefts_own_server(&self) -> bool {
        host_files::is_there(&self.at(MADE_FILE)) == Some(true)
    }

    fn write_setting(&self) -> Result<(), String> {
        put(&self.at(KEYS_ONLY_FILE), KEYS_ONLY, 0o644)
            .map_err(|error| format!("Nothing was changed: cannot write {KEYS_ONLY_FILE}: {error}"))
    }

    fn remove_setting(&self) -> Result<(), String> {
        std::fs::remove_file(self.at(KEYS_ONLY_FILE))
            .map_err(|error| format!("{KEYS_ONLY_FILE} could not be removed: {error}"))
    }

    /// Takes the setting away again while it is as Weft wrote it, and has sshd read its settings once more where it may
    /// have read this one. Says how that went.
    fn take_back(&self, reload: bool) -> String {
        let removed = match self.setting() {
            Setting::Wefts => self.remove_setting(),
            Setting::Absent => Ok(()),
            Setting::Theirs => Err(theirs()),
        };
        if let Err(why) = removed {
            return format!(
                "Weft's setting could not be taken away again: {why}\nMake sure that {KEYS_ONLY_FILE} is gone, then: \
                 sudo systemctl reload ssh"
            );
        }
        match if reload { self.reload() } else { Ok(()) } {
            Ok(()) => "Weft's setting is taken away again: SSH is as it was.".to_owned(),
            Err(why) => format!(
                "Weft's setting is taken away again, but sshd could not be told: {why}\nHave it read its settings: \
                 sudo systemctl reload ssh"
            ),
        }
    }

    /// sshd's own config and its drop-ins that can be read, each with its name.
    fn configs(&self) -> Vec<(String, String)> {
        let drop_ins = host_files::names(&self.at(DROP_INS)).unwrap_or_default();
        let drop_ins = drop_ins.iter().filter(|name| name.ends_with(".conf"));
        std::iter::once(CONFIG.to_owned())
            .chain(drop_ins.map(|name| format!("{DROP_INS}/{name}")))
            .filter_map(|file| match host_files::file(&self.at(&file)) {
                HostFile::Said(text) => Some((file, text)),
                HostFile::Absent | HostFile::Unreadable => None,
            })
            .collect()
    }

    /// The lines that turn passwords on, for those a `Match` names or for all, each after its file and number.
    fn lines_on(&self, only_matched: bool) -> String {
        let mut said = String::new();
        for (file, text) in self.configs() {
            for (number, line, matched) in turning_on(&text) {
                if matched || !only_matched {
                    said.push_str(&format!("\n  {file}:{number}: {line}"));
                }
            }
        }
        said
    }

    /// With passwords off, for whom a `Match` turns them on all the same: `sshd -T` does not say that.
    fn exceptions(&self) -> String {
        let lines = self.lines_on(true);
        if lines.is_empty() {
            lines
        } else {
            format!("\nThey stay on for whom the `Match` above these lines names:{lines}")
        }
    }

    fn where_they_are_on(&self) -> String {
        let lines = self.lines_on(false);
        let includes = self.configs().first().is_some_and(|(_, text)| includes_drop_ins(text));
        let mut said = if lines.is_empty() {
            format!("No line in {CONFIG} or {DROP_INS} turns them on: sshd takes them unless told not to.")
        } else {
            format!("They are turned on here:{lines}")
        };
        if !includes {
            said.push_str(&format!(
                "\n{CONFIG} does not read {DROP_INS}, where Weft's setting goes. It does with this as its first line:\n  \
                 Include {DROP_INS}/*.conf"
            ));
        }
        said
    }
}

fn theirs() -> String {
    format!("{KEYS_ONLY_FILE} is not as Weft wrote it, so it is left alone. Look at it, and move it away.")
}

fn refusal(why: &str, sshd: &SshdSettings) -> String {
    let root = if sshd.root_by_key { "root" } else { "root (whom sshd lets in by no key now)" };
    format!(
        "Nothing was changed, because turning SSH passwords off could lock you out.\n{why}\n\
         1. Add your key to ~/.ssh/authorized_keys of {root}, or of a user in the group sudo.\n\
         2. Sign in with it once.\n\
         3. Run this again: sudo weft-ssh-keys-only on\n\
         Weft's own key (its line ends in weft@ and the server) does not count: Weft gives it up."
    )
}

/// The user and key of a line of `journalctl --output=json` that says somebody signed in by one, and
/// when. Fields that are not text (journalctl writes bytes as numbers, and what is too long as null) say nothing.
fn signed_in(line: &str, now: Timestamp) -> Option<((String, String), Timestamp)> {
    let line: serde_json::Value = serde_json::from_str(line).ok()?;
    let field = |name: &str| line.get(name)?.as_str();
    let micros: u64 = field("__REALTIME_TIMESTAMP")?.parse().ok()?;
    let logged = Logged {
        program: field("_COMM")?,
        user_id: field("_UID")?,
        at: Timestamp::from_millis(micros / 1000),
        message: field("MESSAGE")?,
    };
    logged.signed_in_by_key(now).map(|(user, key)| ((user.to_owned(), key.to_owned()), logged.at))
}

#[cfg(test)]
#[path = "ssh_keys_only_tests.rs"]
mod tests;
