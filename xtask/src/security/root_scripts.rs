//! What Weft's scripts do as root on a server. `/var/lib/weft` is the weft user's, who runs the agent, the router and
//! every app: what stands below it is whatever that user last put there, and a link there leads root wherever it points
//! (decision 0069). So a script that runs as root acts below that folder only as the weft user, inside
//! `as_weft ... <<'TAG'`. Removing a name that stands straight in the folder is allowed: `rm` follows no link there, and
//! the folder itself is root's to name.

use std::path::Path;

const DATA: &str = "/var/lib/weft/";
/// The variable the install names the releases' folder by.
const RELEASES: &str = "$releases";
const WRITES: [&str; 14] = [
    "install", "chown", "chgrp", "chmod", "cp", "mv", "ln", "tar", "mkdir", "touch", "tee", "dd", "cd",
    "rsync",
];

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
