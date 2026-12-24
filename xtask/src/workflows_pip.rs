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
    whole_lines(lines)
        .into_iter()
        .filter_map(|(number, line)| Some((number, system_pip(&line)?)))
        .map(|(number, pip)| format!("{file}:{number}: `{pip} install` {WHY}"))
        .collect()
}

/// The lines with those that a `\` continues joined to one, under the number of the first.
fn whole_lines(lines: Vec<(usize, &str)>) -> Vec<(usize, String)> {
    let mut whole: Vec<(usize, String)> = Vec::new();
    for (number, line) in lines {
        match whole.last_mut() {
            Some((_, before)) if before.ends_with('\\') => {
                before.pop();
                before.push_str(line);
            }
            _ => whole.push((number, line.to_owned())),
        }
    }
    whole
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

/// The pip that `line` installs with, when that is not a virtualenv's: `pip`, `pip3`, `pip3.12` or `/usr/bin/pip`. A
/// message counts wherever it is held, so quotes are left out and a written line break or tab is a space.
fn system_pip(line: &str) -> Option<String> {
    let line = line.replace("\\n", " ").replace("\\t", " ").replace(['"', '\'', '\\'], "");
    let mut words = line.split_whitespace();
    while let Some(word) = words.next() {
        if let Some(pip) = pip_of(word).filter(|_| installs(words.clone())) {
            return Some(pip.to_owned());
        }
    }
    None
}

/// Whether the words after a pip make it install: `install` is the first, or comes after options in the same command.
/// Which options take a value is pip's to know, so with an option every word up to the command's end is looked at.
fn installs<'a>(words: impl Iterator<Item = &'a str>) -> bool {
    let mut has_options = false;
    for word in words {
        if word.starts_with([';', '&', '|', '#']) {
            return false;
        }
        if is_install(word) {
            return true;
        }
        has_options |= word.starts_with('-');
        if !has_options || word.ends_with([';', '&', '|']) {
            return false;
        }
    }
    false
}

/// `install`, also with something right after it that is no part of a name: `install${QUIET:+ -q}`.
fn is_install(word: &str) -> bool {
    let after = word.trim_start_matches(is_around).strip_prefix("install");
    after.is_some_and(|after| {
        !after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '/'))
    })
}

/// The pip a word names, unless it is a path into a virtualenv, which ends in `/bin/pip`. What comes before the name in
/// the same word is left out: `msg=pip`, `$(pip`, `-mpip`, and `${PIP:-pip}`, which is pip when PIP is not set.
fn pip_of(word: &str) -> Option<&str> {
    let word = word.trim_matches(is_around).rsplit(['(', '[', ';', '&', '|', '`', '=', ':']).next()?;
    let word = word.strip_prefix("-m").or_else(|| word.strip_prefix('-')).unwrap_or(word);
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
