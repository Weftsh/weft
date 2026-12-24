//! Static gate: no script or workflow installs a Python package into the system's Python, or tells anybody to. There pip
//! stops at a package the system installed (#436), when it has already replaced others that the system's tools need.
//! Comments and messages count: `pip install 'moto[server]'` in one was what people pasted.

use std::path::Path;

const WHY: &str = "installs into the system's Python, where pip replaces what other tools need or stops halfway at a \
                   package the system installed (#436). Make a virtualenv, and use its pip: `python3 -m venv \
                   ~/.cache/weft-<tool>`, then `~/.cache/weft-<tool>/bin/pip install <package>`";

/// Where a `bin/pip` is the system's own, not a virtualenv's.
const SYSTEMS: [&str; 3] = ["/bin/", "/usr/bin/", "/usr/local/bin/"];

pub(crate) fn installs_into_the_system(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| is_script(file) || super::holds_steps(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if text.contains("pip") {
            problems.extend(found_in(file, &text));
        }
    }
    problems
}

fn is_script(file: &str) -> bool {
    file.ends_with(".sh") && (file.starts_with("tools/") || file.starts_with(".github/"))
}

fn found_in(file: &str, text: &str) -> Vec<String> {
    let lines = if super::holds_steps(file) { run_lines(text) } else { (1..).zip(text.lines()).collect() };
    lines
        .into_iter()
        .filter_map(|(number, line)| Some((number, system_pip(line)?)))
        .map(|(number, pip)| format!("{file}:{number}: `{pip} install` {WHY}"))
        .collect()
}

/// The lines of a workflow's or an action's `run:` scripts, each with its number.
fn run_lines(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    for step in super::steps(text) {
        let mut rest = (1..).zip(text.lines()).skip(step.line.saturating_sub(1));
        for said in step.run.iter().flat_map(|run| run.lines()).filter(|said| !said.is_empty()) {
            found.extend(rest.by_ref().find(|(_, line)| line.contains(said)));
        }
    }
    found
}

/// The pip that `line` installs with, when that is not a virtualenv's: `pip`, `pip3`, `pip3.12` or `/usr/bin/pip`.
fn system_pip(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace();
    while let Some(word) = words.next() {
        let Some(pip) = pip_of(word) else { continue };
        let next = words.clone().find(|word| !word.starts_with('-')).unwrap_or_default();
        if next.trim_end_matches(is_around) == "install" {
            return Some(pip);
        }
    }
    None
}

/// The pip a word names, unless it is a path into a virtualenv, which ends in `/bin/pip`.
fn pip_of(word: &str) -> Option<&str> {
    let word = word.trim_matches(is_around).rsplit(['(', ';', '&', '|', '`']).next()?;
    let (folder, name) = word.rfind('/').map_or(("", word), |at| word.split_at(at + 1));
    let version = name.strip_prefix("pip")?;
    let is_pip = version.chars().all(|c| c.is_ascii_digit() || c == '.');
    let in_a_virtualenv = folder.ends_with("/bin/") && !SYSTEMS.contains(&folder);
    (is_pip && !in_a_virtualenv).then_some(if folder.is_empty() { name } else { word })
}

/// What stands around a command and is no part of its name.
fn is_around(c: char) -> bool {
    matches!(c, '"' | '\'' | '`' | '(' | ')' | '{' | '}' | ';' | '&' | '|' | ',' | '.' | ':')
}

#[cfg(test)]
#[path = "workflows_pip_tests.rs"]
mod tests;
