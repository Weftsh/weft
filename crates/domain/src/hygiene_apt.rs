//! Whether a server installs security updates by itself (decision 0212), judged from apt's config as apt reads it, and
//! the updates it says are waiting. No I/O: the agent hands over what it read, and says which files it could not.

use crate::hygiene::UnattendedStanding;
use crate::hygiene_parse::HostFile;

const ENABLE: &str = "apt::periodic::enable";
const UPGRADE: &str = "apt::periodic::unattended-upgrade";

/// Whether apt reads a file of this name in `apt.conf.d`: one ending in `.conf` or with no dot at all, in plain
/// letters. What an upgrade or an editor leaves beside it (`20auto-upgrades.ucf-dist`, `.dpkg-old`, `~`) says nothing.
#[must_use]
pub fn apt_reads(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.');
    !name.starts_with('.')
        && name.chars().all(plain)
        && name.rsplit_once('.').is_none_or(|(_, extension)| extension == "conf")
}

/// What apt's daily job does with `files`, in the order apt reads them (the last value of a setting counts): nothing
/// unless `APT::Periodic::Unattended-Upgrade` asks for it, and nothing at all once `APT::Periodic::Enable` is 0. A
/// file nobody could read may hold either, so it leaves the answer unknown; so does one that apt refuses, which stops
/// every run of apt.
#[must_use]
pub fn apt_upgrades_itself(files: &[HostFile]) -> UnattendedStanding {
    let (mut enable, mut upgrade) = (None, None);
    for file in files {
        let text = match file {
            HostFile::Said(text) => text,
            HostFile::Absent => continue,
            HostFile::Unreadable => return UnattendedStanding::Unknown,
        };
        let Some(statements) = statements(text) else { return UnattendedStanding::Unknown };
        for (name, value) in statements {
            match name.as_str() {
                ENABLE => enable = Some(value),
                UPGRADE => upgrade = Some(value),
                // A scope cleared takes what is under it.
                "#clear" => {
                    enable = enable.filter(|_| !is_under(&value, ENABLE));
                    upgrade = upgrade.filter(|_| !is_under(&value, UPGRADE));
                }
                // Another file's settings, which this has not read.
                "#include" => return UnattendedStanding::Unknown,
                _ => {}
            }
        }
    }
    match (enable.as_deref().map(every), upgrade.as_deref().map_or(Some(false), every)) {
        (Some(Some(false)), _) | (_, Some(false)) => UnattendedStanding::Inactive,
        (_, Some(true)) => UnattendedStanding::Active,
        (_, None) => UnattendedStanding::Unknown,
    }
}

/// Whether an interval of apt's (`1`, `7d`, `always`, `0`) ever comes round.
fn every(interval: &str) -> Option<bool> {
    let digits: String = interval.chars().take_while(char::is_ascii_digit).collect();
    if interval == "always" { Some(true) } else { digits.parse::<u32>().ok().map(|n| n > 0) }
}

/// Whether `name` is `scope` itself or a setting inside it.
fn is_under(scope: &str, name: &str) -> bool {
    name.strip_prefix(scope).is_some_and(|inside| inside.is_empty() || inside.starts_with("::"))
}

/// Each statement of an apt.conf file that says a value, in order: a setting's whole name in lower case, whichever way
/// its scopes are written (`APT::Periodic::Enable "0";` or `APT { Periodic { Enable "0"; }; };`), and its value.
/// Only a `;` or a brace ends a statement, never the end of its line, and that goes for `#clear` and `#include` too.
/// `None` for a file apt refuses, as it does one that ends inside a statement ("Extra junk at end of file"), and for
/// the few that apt takes and this does not know.
fn statements(text: &str) -> Option<Vec<(String, String)>> {
    let (mut out, mut scopes, mut words) = (Vec::new(), Vec::<&str>::new(), Vec::<&str>::new());
    let mut rest = text.trim_start();
    while let Some(c) = rest.chars().next() {
        if let Some(after) = past_comment(rest) {
            rest = after;
        } else if matches!(c, ';' | '{' | '}') {
            let (name, value) = match words.as_slice() {
                [] => (None, None),
                [name] => (Some(*name), None),
                [name, value] => (Some(*name), Some(*value)),
                _ => return None,
            };
            words.clear();
            if let Some(name) = name.filter(|name| name.starts_with('#')) {
                let known = matches!(name, "#clear" | "#include");
                if !known || value.is_none() || !scopes.is_empty() {
                    return None;
                }
            }
            if let (Some(name), Some(value)) = (name, value) {
                let path = scopes.iter().copied().chain([name]).collect::<Vec<_>>().join("::");
                out.push((path.to_ascii_lowercase(), value.to_ascii_lowercase()));
            }
            match c {
                '{' => scopes.push(name?),
                '}' => drop(scopes.pop()),
                _ => {}
            }
            rest = rest.get(1..)?;
        } else {
            let (word, after) = word(rest)?;
            words.push(word);
            rest = after;
        }
        rest = rest.trim_start();
    }
    words.is_empty().then_some(out)
}

/// What follows the comment `rest` starts with, if it does: `#clear` and `#include` start none.
fn past_comment(rest: &str) -> Option<&str> {
    let directive = rest.starts_with("#clear") || rest.starts_with("#include");
    let (inside, end) = match rest.strip_prefix("/*") {
        Some(inside) => (inside, "*/"),
        None if rest.starts_with("//") || (rest.starts_with('#') && !directive) => (rest, "\n"),
        None => return None,
    };
    Some(inside.split_once(end).map_or("", |(_, after)| after))
}

/// The word `rest` starts with, quoted or bare, and what follows it. `None` for a quote still open at its line's end,
/// or one against another word, which apt reads as one.
fn word(rest: &str) -> Option<(&str, &str)> {
    let ends = |at: &str| {
        at.is_empty()
            || at.starts_with(|c: char| c.is_whitespace() || matches!(c, ';' | '{' | '}'))
            || past_comment(at).is_some()
    };
    if let Some(quoted) = rest.strip_prefix('"') {
        let (word, after) = quoted.split_once('"')?;
        return (!word.contains('\n') && ends(after)).then_some((word, after));
    }
    let end = rest.char_indices().map(|(at, _)| at).find(|at| rest.get(*at..).is_none_or(ends));
    let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
    (!word.contains('"')).then_some((word, after))
}

#[cfg(test)]
#[path = "hygiene_apt_tests.rs"]
mod tests;
