//! Whether sshd takes a password (decision 0212), judged from its config as sshd reads it: the main file from the top,
//! each `Include` where it stands, and the first value of a setting the one that counts. No I/O: the agent hands over
//! what it read, and says which files it could not.

use std::collections::BTreeMap;

use crate::hygiene_parse::HostFile;

/// How deep sshd follows an `Include` inside an `Include` before it gives up.
const DEEPEST: u8 = 16;

pub(crate) const PASSWORDS: &str = "passwordauthentication";
/// Asks through PAM, which asks for the password: turned on with PAM, it is a password by another name, and it is on
/// unless something turns it off.
pub(crate) const KEYBOARD: &str = "kbdinteractiveauthentication";
const PAM: &str = "usepam";
/// What a sign-in takes when one key or password is not enough.
const METHODS: &str = "authenticationmethods";

/// `Some(true)` when sshd signs someone in on a password, `Some(false)` when it signs nobody in on one, and `None` when
/// a file that could have said so was not read. `included` is each file an `Include` pattern names, in name order.
///
/// A `Match` block that turns passwords on counts as on: it does for whomever it matches. One in a file nobody could
/// read, included after the settings were decided, is not seen.
#[must_use]
pub fn sshd_takes_passwords(main: &HostFile, included: &dyn Fn(&str) -> Vec<HostFile>) -> Option<bool> {
    // sshd does not start without its config, so a server with none is one this cannot judge.
    if *main == HostFile::Absent {
        return None;
    }
    let mut config = Config { first: BTreeMap::new(), matched: Vec::new(), included };
    config.read(main, false, 0);
    config.takes_passwords()
}

struct Config<'a> {
    /// The first value of each setting outside any `Match`; `None` where a file that could have held one was not read.
    first: BTreeMap<&'static str, Option<String>>,
    /// The settings some `Match` block turns on.
    matched: Vec<&'static str>,
    included: &'a dyn Fn(&str) -> Vec<HostFile>,
}

impl Config<'_> {
    fn read(&mut self, file: &HostFile, mut in_match: bool, depth: u8) {
        let text = match file {
            HostFile::Absent => return,
            HostFile::Said(text) if depth <= DEEPEST => text,
            HostFile::Said(_) | HostFile::Unreadable => {
                for setting in [PASSWORDS, KEYBOARD, PAM, METHODS] {
                    self.first.entry(setting).or_insert(None);
                }
                return;
            }
        };
        for (keyword, value) in text.lines().filter_map(setting) {
            match keyword.as_str() {
                // A `Match` runs to the next one or to its file's end, and holds the files included inside it.
                "match" => in_match = true,
                "include" => {
                    for pattern in value.split_whitespace().map(unquoted) {
                        for file in (self.included)(pattern) {
                            self.read(&file, in_match, depth + 1);
                        }
                    }
                }
                keyword => {
                    let Some(setting) = known(keyword) else { continue };
                    if !in_match {
                        self.first.entry(setting).or_insert_with(|| Some(value.to_ascii_lowercase()));
                    } else if is_yes(value) == Some(true) {
                        self.matched.push(setting);
                    }
                }
            }
        }
    }

    fn takes_passwords(&self) -> Option<bool> {
        let pam = self.flag(PAM, false);
        if self.matched.contains(&PASSWORDS) || (self.matched.contains(&KEYBOARD) && pam != Some(false)) {
            return Some(true);
        }
        let asks = both(self.flag(KEYBOARD, true), pam);
        both(either(self.flag(PASSWORDS, true), asks), Some(self.a_password_is_enough()))
    }

    /// `AuthenticationMethods` lists what a sign-in takes, one list after another: where every list names a key, a
    /// password alone opens nothing. A file nobody could read may hold such a list: passwords that are on are said to
    /// be on all the same, rather than not known.
    fn a_password_is_enough(&self) -> bool {
        self.first.get(METHODS).and_then(Option::as_ref).is_none_or(|lists| {
            lists.split_whitespace().any(|list| !unquoted(list).split(',').any(|m| m == "publickey"))
        })
    }

    fn flag(&self, setting: &str, unset: bool) -> Option<bool> {
        match self.first.get(setting) {
            None => Some(unset),
            Some(said) => is_yes(said.as_deref()?),
        }
    }
}

/// The setting a keyword names, its old names too.
pub(crate) fn known(keyword: &str) -> Option<&'static str> {
    match keyword {
        "passwordauthentication" => Some(PASSWORDS),
        "kbdinteractiveauthentication" | "challengeresponseauthentication" | "skeyauthentication" => {
            Some(KEYBOARD)
        }
        "usepam" => Some(PAM),
        "authenticationmethods" => Some(METHODS),
        _ => None,
    }
}

/// A line's keyword, in lower case, and what follows it: a space or one `=` parts them.
pub(crate) fn setting(line: &str) -> Option<(String, &str)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let (keyword, value) = line.split_once(|c: char| c.is_whitespace() || c == '=')?;
    let value = value.trim_start();
    Some((keyword.to_ascii_lowercase(), value.strip_prefix('=').unwrap_or(value).trim_start()))
}

/// A yes or no, or `None` for a word sshd would not take.
pub(crate) fn is_yes(value: &str) -> Option<bool> {
    match unquoted(value.split_whitespace().next()?).to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" => Some(true),
        "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn unquoted(word: &str) -> &str {
    word.trim_matches('"')
}

/// On when either is on, whatever is not known of the other.
fn either(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    if a == Some(true) || b == Some(true) { Some(true) } else { a.zip(b).map(|_| false) }
}

/// Off when either is off, whatever is not known of the other.
fn both(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    if a == Some(false) || b == Some(false) { Some(false) } else { a.zip(b).map(|_| true) }
}

#[cfg(test)]
#[path = "hygiene_sshd_tests.rs"]
mod tests;
