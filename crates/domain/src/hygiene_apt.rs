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
/// file nobody could read may hold either, so it leaves the answer unknown.
#[must_use]
pub fn apt_upgrades_itself(files: &[HostFile]) -> UnattendedStanding {
    let (mut enable, mut upgrade) = (None, None);
    for file in files {
        let text = match file {
            HostFile::Said(text) => text,
            HostFile::Absent => continue,
            HostFile::Unreadable => return UnattendedStanding::Unknown,
        };
        for (name, value) in statements(text) {
            match name.as_str() {
                ENABLE => enable = Some(value),
                UPGRADE => upgrade = Some(value),
                // A scope cleared takes what is under it.
                "#clear" => {
                    enable = enable.filter(|_| !ENABLE.starts_with(&value));
                    upgrade = upgrade.filter(|_| !UPGRADE.starts_with(&value));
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

/// Each statement of an apt.conf file, in order: a setting's whole name in lower case, whichever way its scopes are
/// written (`APT::Periodic::Enable "0";` or `APT { Periodic { Enable "0"; }; };`), and its value.
fn statements(text: &str) -> Vec<(String, String)> {
    let (mut out, mut scopes, mut words) = (Vec::new(), Vec::<String>::new(), Vec::<String>::new());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = rest.get(c.len_utf8()..).unwrap_or_default();
        if rest.starts_with("/*") {
            rest = rest.split_once("*/").map_or("", |(_, after)| after);
        } else if rest.starts_with("//")
            || (c == '#' && !rest.starts_with("#clear") && !rest.starts_with("#include"))
        {
            rest = rest.split_once('\n').map_or("", |(_, after)| after);
        } else if c == '"' {
            let (quoted, after) = after.split_once('"').unwrap_or((after, ""));
            words.push(quoted.to_owned());
            rest = after;
        } else if matches!(c, ';' | '{' | '}') {
            let mut said = std::mem::take(&mut words).into_iter();
            match (c, said.next()) {
                (';', Some(name)) => {
                    let path =
                        scopes.iter().chain([&name]).map(String::as_str).collect::<Vec<_>>().join("::");
                    out.push((
                        path.to_ascii_lowercase(),
                        said.next().unwrap_or_default().to_ascii_lowercase(),
                    ));
                }
                ('{', name) => scopes.push(name.unwrap_or_default()),
                ('}', _) => drop(scopes.pop()),
                _ => {}
            }
            rest = after;
        } else if c.is_whitespace() {
            rest = after;
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || matches!(c, ';' | '{' | '}' | '"'));
            let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
            words.push(word.to_owned());
            rest = after;
        }
    }
    out
}

#[cfg(test)]
#[path = "hygiene_apt_tests.rs"]
mod tests;
