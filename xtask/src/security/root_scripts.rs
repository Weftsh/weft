//! What Weft's scripts do as root on a server. `/var/lib/weft` is the weft user's, who runs the agent, the router and
//! every app: what stands below it is whatever that user last put there, and a link there leads root wherever it points
//! (decision 0069). So a script that runs as root acts below that folder only as the weft user, inside
//! `as_weft ... <<'TAG'`. Removing a name that stands straight in the folder is allowed: `rm` follows no link there, and
//! the folder itself is root's to name.
//!
//! And nothing gives a whole tree to `weft`'s group, which every app on the server runs in: what else stands in it, a
//! secret of the control plane's or of whoever comes next, would be theirs to read (decision 0205). Files are given to
//! it by name.
//!
//! And a script that stops a service says first, in what it runs however it ends, how that service starts again: the
//! step after the stop is the one that fails on a full disk, and a stopped agent is one nobody hears from (decision
//! 0069).
//!
//! And a file of the server's own is written beside the one it replaces and moved into its place, as `whole` does it: a
//! redirect empties the file first, and one a full disk or a stopped script leaves so is what the agent, the router or
//! the control plane starts from next (decision 0069).

use std::path::Path;

const DATA: &str = "/var/lib/weft/";
/// The variable the install names the releases' folder by.
const RELEASES: &str = "$releases";
const WRITES: [&str; 14] = [
    "install", "chown", "chgrp", "chmod", "cp", "mv", "ln", "tar", "mkdir", "touch", "tee", "dd", "cd",
    "rsync",
];

/// The one script that gives a tree to `weft`'s group, once: only where the control plane reads it as `weft`, which it
/// asks systemd first.
const ASKS_FIRST: &str = ".github/deploy/etc-weft.sh";

/// Shell that runs as the weft user from its first line.
const NOT_ROOT: [&str; 1] = [
    // `ExecStartPre` of the agent's unit, whose `User` is weft.
    "crates/application/src/agent_trial.rs",
];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| scripts(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        for (number, line) in followed_as_root(&text) {
            problems.push(format!(
                "{file}:{number}: `{line}` acts below /var/lib/weft as root, where the weft user may have left a link \
                 to anywhere: do it as that user, inside `as_weft ... <<'TAG'` (decision 0069)"
            ));
        }
        for (number, line) in trees_given_to_weft(&text).into_iter().skip(usize::from(file == ASKS_FIRST)) {
            problems.push(format!(
                "{file}:{number}: `{line}` lets every app on the server read whatever stands in that folder: give \
                 weft's group the files that are the agent's, by name (decision 0205)"
            ));
        }
        for (number, line) in stopped_for_good(&text) {
            problems.push(format!(
                "{file}:{number}: `{line}` leaves it stopped when what follows fails: start it again in a `trap ... \
                 EXIT` set before this (decision 0069)"
            ));
        }
        for (number, line) in written_in_place(&text) {
            problems.push(format!(
                "{file}:{number}: `{line}` empties the file before it writes it, which a full disk leaves so: `whole \
                 <path> <mode> <<'TAG'` replaces it whole (decision 0069)"
            ));
        }
    }
    problems
}

fn scripts(file: &str) -> bool {
    let within = |dir: &str, end: &str| file.starts_with(dir) && file.ends_with(end);
    (within("crates/application/src/", ".rs") && !file.ends_with("_tests.rs") && !NOT_ROOT.contains(&file))
        || within("install/", ".sh")
        || within(".github/deploy/", ".sh")
}

/// The lines of `text`, each with its number, that act below the weft user's folder outside every `as_weft` block.
fn followed_as_root(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut as_weft_until = None;
    for (number, line) in text.lines().map(str::trim).enumerate() {
        if let Some(end) = as_weft_until {
            if line == end {
                as_weft_until = None;
            }
        } else if line.starts_with("as_weft ") {
            as_weft_until = line.split_once("<<'").and_then(|(_, tag)| tag.split('\'').next());
        } else if !line.starts_with('#') && !line.starts_with("//") && acts_below(line) {
            found.push((number + 1, line));
        }
    }
    found
}

/// The lines of `text`, each with its number, that change the group of a whole tree to `weft`.
fn trees_given_to_weft(text: &str) -> Vec<(usize, &str)> {
    let gives = |line: &str| {
        let mut words = line.split_whitespace().map(|word| word.trim_matches('"'));
        words.any(|word| matches!(word, "chown" | "chgrp"))
            && words.clone().any(|word| {
                word == "--recursive"
                    || word.strip_prefix('-').is_some_and(|flags| !flags.starts_with('-') && flags.contains('R'))
            })
            && words.any(|word| word == "weft" || word.ends_with(":weft"))
    };
    let shell = |line: &&str| !line.starts_with('#') && !line.starts_with("//");
    let lines = text.lines().map(str::trim).enumerate();
    lines.filter(|(_, line)| shell(line) && gives(line)).map(|(at, line)| (at + 1, line)).collect()
}

/// The lines of `text`, each with its number, that stop a service before an `EXIT` trap is set and a start of that same
/// service written, which is what the trap runs. `systemctl disable` is meant to last.
fn stopped_for_good(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<_> = text.lines().map(str::trim).enumerate().collect();
    let shell = |line: &str| !line.starts_with('#') && !line.starts_with("//");
    let stops = |line: &str| {
        let rest = line.split_once("systemctl stop ")?.1;
        rest.split_whitespace().next().map(str::to_owned)
    };
    let starts_again = |at: usize, unit: &str| {
        let before = || lines.iter().take(at).filter(|(_, line)| shell(line)).map(|(_, line)| *line);
        before().any(|line| line.starts_with("trap ") && line.ends_with("EXIT"))
            && before().any(|line| line.contains(&format!("systemctl start {unit}")))
    };
    lines
        .iter()
        .filter(|(at, line)| shell(line) && stops(line).is_some_and(|unit| !starts_again(*at, &unit)))
        .map(|(at, line)| (at + 1, *line))
        .collect()
}

/// The lines of `text`, each with its number, that send output straight into a file of the server's: one named by its
/// path, or by a constant of Weft's that holds it, and not the new one written beside it.
fn written_in_place(text: &str) -> Vec<(usize, &str)> {
    let in_place = |line: &str| {
        let after = line.match_indices('>').filter(|(at, _)| {
            // Not Rust's `=>` and `->`, nor an error's way out.
            !line.get(..*at).is_some_and(|before| before.ends_with(['=', '-', '2']))
        });
        after.map(|(at, _)| line.get(at + 1..).unwrap_or_default().trim_start_matches(' ')).any(|target| {
            let target = target.split([' ', ';', ')']).next().unwrap_or_default().trim_matches('"');
            let constant = target.strip_prefix('{').is_some_and(|name| name.starts_with(char::is_uppercase));
            (constant || target.starts_with("/etc/") || target.starts_with("/usr/")) && !target.ends_with(".new")
        })
    };
    let shell = |line: &str| !line.starts_with('#') && !line.starts_with("//");
    let lines = text.lines().map(str::trim).enumerate();
    lines.filter(|(_, line)| shell(line) && in_place(line)).map(|(at, line)| (at + 1, line)).collect()
}

fn acts_below(line: &str) -> bool {
    let mut words =
        line.split(|c: char| c.is_whitespace() || ";&|()".contains(c)).map(|w| w.trim_matches('"'));
    let below = |word: &str| word.contains(DATA) || word.contains(RELEASES);
    if !line.split_whitespace().any(below) {
        return false;
    }
    let written_to =
        line.split('>').skip(1).any(|target| below(target.split_whitespace().next().unwrap_or_default()));
    // `rm` follows a folder on the way to what it names, never the name itself.
    let deeper = |word: &str| {
        word.contains(RELEASES) || word.split_once(DATA).is_some_and(|(_, rest)| rest.contains('/'))
    };
    written_to
        || words.clone().any(|word| WRITES.contains(&word))
        || (words.clone().any(|word| word == "rm") && words.any(deeper))
}

#[cfg(test)]
#[path = "root_scripts_tests.rs"]
mod tests;
