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
    /// Whether it reads keys only where nobody but the user and root may change them (`StrictModes`).
    pub strict: bool,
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
            strict: value("strictmodes") != Some("no"),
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
    pub id: u32,
    pub group: u32,
    pub home: String,
}

/// Who may change a file or a folder: its owner, its group and its mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    pub owner: u32,
    pub group: u32,
    pub mode: u32,
}

impl Account {
    /// `user`, by its line of the passwd database and the line of the group `sudo`: `None` unless it is root or in that
    /// group, and its shell is one to administer a server from.
    #[must_use]
    pub fn of_an_administrator(user: &str, passwd: &str, sudo: &str) -> Option<Self> {
        let mut fields = passwd.trim().split(':');
        // The database finds a number as a user's id too: what it answered may be somebody else.
        let name = fields.next().filter(|name| *name == user)?;
        let id = fields.nth(1)?.parse().ok()?;
        let group = fields.next()?.parse().ok()?;
        let home = fields.nth(1)?;
        let shell = fields.next().unwrap_or_default();
        let mut sudo = sudo.trim().split(':').skip(2);
        let may = name == "root"
            || sudo.next().and_then(|id| id.parse().ok()) == Some(group)
            || sudo.next().is_some_and(|members| members.split(',').any(|member| member == name));
        let turned_away = shell.ends_with("/nologin") || shell.ends_with("/false");
        (may && !turned_away).then(|| Self { name: name.to_owned(), id, group, home: home.to_owned() })
    }

    /// The program and its words by which root reads `file` as the account does, in all its groups: so sshd opens the
    /// files with its keys, and passes over one that is shut to the account.
    #[must_use]
    pub fn reads(&self, file: &str) -> (&'static str, [String; 5]) {
        let (id, group) = (format!("--reuid={}", self.id), format!("--regid={}", self.group));
        ("setpriv", [id, group, "--init-groups".to_owned(), "cat".to_owned(), file.to_owned()])
    }

    /// Whether nobody but the account and root may change what is `kept` so, as Debian's and Ubuntu's sshd see it: the
    /// account's group may, by `group`, its line of the group database, where that is its own and nobody else is in it.
    #[must_use]
    pub fn alone_changes(&self, kept: Kept, group: &str) -> bool {
        let mut fields = group.trim().split(':');
        let named = fields.next() == Some(self.name.as_str());
        let same = fields.nth(1).and_then(|id| id.parse().ok()) == Some(kept.group);
        let alone = fields.next().is_some_and(|members| members.is_empty() || members == self.name);
        let by_group = kept.mode & 0o020 == 0 || (named && same && alone);
        (kept.owner == 0 || kept.owner == self.id) && kept.mode & 0o002 == 0 && by_group
    }
}

/// Whether `authorized_keys` with this `text` lets whoever holds the key `print` in for good, to a shell. `fingerprint`
/// makes a key's fingerprint from its kind and its base64: `None` where that is no key of this kind.
///
/// Weft's own key does not count: Weft gives it up by itself (decision 0251). It is known by its comment, `weft@` and
/// the server. Nor does one that only runs a command its line names, or that ends on a day, or whose line sshd passes
/// over, as a comment or for an option it does not know.
#[must_use]
pub fn lets_in(text: &str, print: &str, fingerprint: &dyn Fn(&str, &str) -> Option<String>) -> bool {
    let is_it = |line: &KeyLine<'_>| fingerprint(line.kind, line.key).as_deref() == Some(print);
    let mut lines = text.lines().filter_map(KeyLine::read).filter(is_it).peekable();
    // Named twice, which of its lines sshd goes by depends on their order: each has to do.
    lines.peek().is_some() && lines.all(|line| line.lasts)
}

/// What may stand between the parts of a line of `authorized_keys`: sshd takes any other blank for a letter.
const BLANKS: [char; 2] = [' ', '\t'];

/// A line of `authorized_keys`: its key in base64 and of what kind, and whether that is a way in that lasts.
struct KeyLine<'a> {
    kind: &'a str,
    key: &'a str,
    lasts: bool,
}

impl<'a> KeyLine<'a> {
    /// `None` for a comment, and for what holds no key.
    fn read(line: &'a str) -> Option<Self> {
        let is_kind = |word: &str| ["ssh-", "ecdsa-", "sk-"].iter().any(|start| word.starts_with(start));
        let line = line.trim_start_matches(BLANKS);
        if line.starts_with('#') {
            return None;
        }
        let (options, rest) = if is_kind(line) { (None, line) } else { options(line)? };
        let mut words = rest.split(BLANKS).filter(|word| !word.is_empty());
        let kind = words.next().filter(|word| is_kind(word))?;
        let key = words.next()?;
        let lasts = options.is_none_or(all_last) && !words.any(|word| word.starts_with("weft@"));
        Some(Self { kind, key, lasts })
    }
}

/// The options a line of `authorized_keys` begins with, and what follows them.
fn options(line: &str) -> Option<(Option<&str>, &str)> {
    let mut quoted = Quoted::default();
    let end = line.find(|letter| !quoted.holds(letter) && BLANKS.contains(&letter))?;
    let (options, rest) = line.split_at_checked(end)?;
    Some((Some(options), rest))
}

/// Whether sshd knows every one of these options, and none of them ends the key's way in or keeps it from a shell. sshd
/// passes over a whole line for one option it cannot read, so what is not known here does not count.
fn all_last(options: &str) -> bool {
    let mut quoted = Quoted::default();
    let mut addresses = 0;
    options.split(|letter| !quoted.holds(letter) && letter == ',').all(|option| {
        let option_and_value = option.split_once('=');
        let name = option_and_value.map_or(option, |(name, _)| name).to_ascii_lowercase();
        let Some((_, value)) = option_and_value else {
            return name == "restrict" || FLAGS.contains(&name.strip_prefix("no-").unwrap_or(&name));
        };
        let Some(value) = in_quotes(value) else { return false };
        addresses += usize::from(name == "from");
        match name.as_str() {
            "from" => addresses == 1,
            "environment" => value.split_once('=').is_some_and(|(name, _)| {
                !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
            }),
            _ => false,
        }
    })
}

/// The options that sshd knows with and without `no-` before them.
const FLAGS: [&str; 7] = [
    "pty",
    "agent-forwarding",
    "port-forwarding",
    "x11-forwarding",
    "user-rc",
    "touch-required",
    "verify-required",
];

/// What stands between the quotes, where `value` is nothing but that.
fn in_quotes(value: &str) -> Option<&str> {
    let mut quoted = Quoted::default();
    let inside = value.strip_prefix('"')?.strip_suffix('"')?;
    (quoted.holds('"') && inside.chars().all(|letter| quoted.holds(letter)) && !quoted.holds('"'))
        .then_some(inside)
}

/// Where in a line of `authorized_keys` its reader is: a quote begins or ends what is quoted, unless a backslash stands
/// before it.
#[derive(Default)]
struct Quoted {
    now: bool,
    escaped: bool,
}

impl Quoted {
    /// Whether what follows this letter, the next one of the line, is quoted.
    fn holds(&mut self, letter: char) -> bool {
        self.now ^= letter == '"' && !self.escaped;
        self.escaped = letter == '\\';
        self.now
    }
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
