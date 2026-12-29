//! Turning SSH passwords off on a server somebody connected (decision 2034): the setting, what proves that somebody can
//! still get in without them, and where a server's own settings turn them on. No I/O.

use std::time::Duration;

use crate::hygiene_sshd::{KEYBOARD, PASSWORDS, is_yes, known, setting};
use crate::ssh::lines::SshLine;
use crate::time::Timestamp;

/// Where the setting is written. sshd keeps the first value it reads of each setting, and reads this file early.
pub const KEYS_ONLY_FILE: &str = "/etc/ssh/sshd_config.d/00-weft-keys-only.conf";
/// What a server Weft made has from its first boot (decision 0108).
pub const MADE_FILE: &str = "/etc/ssh/sshd_config.d/00-weft.conf";
/// The command root runs.
pub const COMMAND_FILE: &str = "/usr/local/bin/weft-ssh-keys-only";

/// The setting. It names no `PermitRootLogin`: read first, one here would let root in where the owner's own says `no`.
pub const KEYS_ONLY: &str = "\
# Weft's, because root ran `weft-ssh-keys-only on` (decision 2034): SSH takes keys and no passwords.
# To undo it, `sudo weft-ssh-keys-only off`, or remove this file and run `sudo systemctl reload ssh`.
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitEmptyPasswords no
";

/// How long ago a sign-in may be and still prove that its key works.
const PROOF_HOLDS: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What sshd says its settings are (`sshd -T`), of those that matter here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshdSettings {
    /// Whether it takes passwords, asked for as such or by the keyboard.
    pub passwords: bool,
    /// Whether a key by itself signs anybody in.
    pub keys: bool,
    /// Whether one signs root in, to a shell.
    pub root_by_key: bool,
    key_files: Vec<String>,
}

impl SshdSettings {
    /// `None` when `said` does not say whether passwords are taken.
    #[must_use]
    pub fn read(said: &str) -> Option<Self> {
        let value = |name: &str| said.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(' '));
        let methods = value("authenticationmethods").unwrap_or("any");
        let by_key_alone = |list: &str| list == "any" || list.split(',').all(|method| method == "publickey");
        Some(Self {
            passwords: value("passwordauthentication")? != "no"
                || value("kbdinteractiveauthentication")? != "no",
            keys: value("pubkeyauthentication") == Some("yes")
                && methods.split_whitespace().any(by_key_alone),
            root_by_key: matches!(
                value("permitrootlogin"),
                Some("yes" | "prohibit-password" | "without-password")
            ),
            key_files: value("authorizedkeysfile")?.split_whitespace().map(ToOwned::to_owned).collect(),
        })
    }

    /// The files where sshd looks for `account`'s keys.
    #[must_use]
    pub fn key_files(&self, account: &Account) -> Vec<String> {
        let whole = |file: &String| {
            let file = file.replace("%h", &account.home).replace("%u", &account.name);
            if file.starts_with('/') { file } else { format!("{}/{file}", account.home) }
        };
        self.key_files.iter().filter(|file| *file != "none").map(whole).collect()
    }
}

/// A line of the journal, by the fields the journal itself fills in: who wrote it and when.
#[derive(Debug, Clone, Copy)]
pub struct Logged<'a> {
    pub program: &'a str,
    pub user_id: &'a str,
    pub at: Timestamp,
    pub message: &'a str,
}

impl<'a> Logged<'a> {
    /// The user and the key's fingerprint, when sshd says here that somebody signed in by a key in the last seven days.
    /// Any user can write a line that reads so, and none but root one that the journal marks as root's.
    #[must_use]
    pub fn signed_in_by_key(&self, now: Timestamp) -> Option<(&'a str, &'a str)> {
        let sshds = matches!(self.program, "sshd" | "sshd-session") && self.user_id == "0";
        match SshLine::read(self.message) {
            SshLine::SignedIn { user, key: Some(key), .. } if sshds && now.since(self.at) <= PROOF_HOLDS => {
                Some((user, key))
            }
            _ => None,
        }
    }
}

/// An account that can administer the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub home: String,
}

impl Account {
    /// `user`, by its line of the passwd database and the line of the group `sudo`: `None` unless it is root or in that
    /// group.
    #[must_use]
    pub fn of_an_administrator(user: &str, passwd: &str, sudo: &str) -> Option<Self> {
        let mut fields = passwd.trim().split(':');
        // The database finds a number as a user's id too: what it answered may be somebody else.
        let name = fields.next().filter(|name| *name == user)?;
        let own_group = fields.nth(2)?;
        let home = fields.nth(1)?;
        let mut group = sudo.trim().split(':').skip(2);
        let may = name == "root"
            || group.next() == Some(own_group)
            || group.next().is_some_and(|members| members.split(',').any(|member| member == name));
        may.then(|| Self { name: name.to_owned(), home: home.to_owned() })
    }
}

/// Whether the `authorized_keys` file with this `text` lets whoever holds the key `print` in for good, to a shell.
/// `fingerprint` makes a key's fingerprint from its base64.
///
/// Weft's own key does not count: Weft gives it up by itself (decision 0251). It is known by its comment, `weft@` and
/// the server. Nor does one that only runs a command its line names, or that ends on a day.
#[must_use]
pub fn lets_in(text: &str, print: &str, fingerprint: &dyn Fn(&str) -> Option<String>) -> bool {
    let is_it = |line: &KeyLine<'_>| fingerprint(line.key).as_deref() == Some(print);
    let mut lines = text.lines().filter_map(KeyLine::read).filter(is_it).peekable();
    // Named twice, which of its lines sshd goes by depends on their order: each has to do.
    lines.peek().is_some() && lines.all(|line| line.lasts)
}

/// A line of `authorized_keys`: its key in base64, and whether that is a way in that lasts.
struct KeyLine<'a> {
    key: &'a str,
    lasts: bool,
}

impl<'a> KeyLine<'a> {
    fn read(line: &'a str) -> Option<Self> {
        let is_kind = |word: &str| ["ssh-", "ecdsa-", "sk-"].iter().any(|start| word.starts_with(start));
        let line = line.trim();
        let (options, rest) = if is_kind(line) { (String::new(), line) } else { options(line)? };
        let mut words = rest.split_ascii_whitespace();
        words.next().filter(|word| is_kind(word))?;
        let key = words.next()?;
        let limited = options.split(',').any(|one| {
            ["command=", "expiry-time=", "cert-authority"].iter().any(|name| one.starts_with(name))
        });
        Some(Self { key, lasts: !limited && !words.any(|word| word.starts_with("weft@")) })
    }
}

/// The options a line of `authorized_keys` begins with, in lower case and without what they quote, and what follows them.
fn options(line: &str) -> Option<(String, &str)> {
    let (mut names, mut quoted, mut escaped) = (String::new(), false, false);
    for (at, letter) in line.char_indices() {
        match letter {
            '"' if !escaped => quoted = !quoted,
            ' ' | '\t' if !quoted => return Some((names, line.get(at..)?)),
            _ if !quoted => names.push(letter.to_ascii_lowercase()),
            _ => {}
        }
        escaped = letter == '\\';
    }
    None
}

/// The lines of an sshd config that turn passwords on, each with its number and whether a `Match` above it says for whom.
#[must_use]
pub fn turning_on(config: &str) -> Vec<(usize, &str, bool)> {
    let mut matched = false;
    let mut found = Vec::new();
    for (line, number) in config.lines().zip(1..) {
        let Some((keyword, value)) = setting(line) else { continue };
        matched |= keyword == "match";
        if matches!(known(&keyword), Some(PASSWORDS | KEYBOARD)) && is_yes(value) == Some(true) {
            found.push((number, line.trim(), matched));
        }
    }
    found
}

/// Whether an sshd config includes the folder of [`KEYS_ONLY_FILE`].
#[must_use]
pub fn includes_drop_ins(config: &str) -> bool {
    config
        .lines()
        .filter_map(setting)
        .any(|(keyword, value)| keyword == "include" && value.contains("sshd_config.d/"))
}

#[cfg(test)]
#[path = "keys_only_tests.rs"]
mod tests;
