//! Static gate: a script, a workflow or a flow never runs `pkill -f` with a pattern that may stand anywhere in a command
//! line. The shell that runs it is `bash -c "<the whole script>"` for an agent and for some of CI, so its own command line
//! holds the pattern and it is ended too: exit code 143, and nothing said (issue 450).
//!
//! Nor do the scripts that stop the test stack look for its programs past their own process namespace: `pkill` and `pgrep`
//! see those of every namespace below it, and ended the stack of a run in a view of its own (issue 1315).

use std::path::Path;

use crate::agent_reading::is_a_flow;
use crate::scan::strip_hash_comments;

/// The options of `pkill` whose value is the word after them.
const TAKES_A_VALUE: &str = "FGPUgrstu";

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| scanned(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if text.contains("pkill") {
            problems.extend(found_in(file, &text));
        }
        problems.extend(past_its_namespace(file, &text));
    }
    problems
}

fn scanned(file: &str) -> bool {
    file.ends_with(".sh") || crate::workflows::holds_steps(file) || is_a_flow(file)
}

fn found_in(file: &str, text: &str) -> Vec<String> {
    // The flows a person or an agent runs by hand are read whole: a `#` starts a heading there.
    let code = if is_a_flow(file) { text.to_owned() } else { strip_hash_comments(text) };
    (1..)
        .zip(code.lines())
        .filter(|(_, line)| ends_its_own_shell(line))
        .map(|(at, _)| {
            format!(
                "{file}:{at}: `pkill -f` looks for its pattern anywhere in a command line, so it also matches the shell \
                 that runs it and ends it with nothing said: name the program (`pkill -x weft-agent`, 15 characters at \
                 most), or start the pattern where its command line starts (`pkill -f \"^$BIN/weft-\"`)"
            )
        })
        .collect()
}

/// The scripts that stop the test stack.
const STOPS: [&str; 3] = [STOPS_ALL, "tools/factory/stack.sh", "tools/walk/run.sh"];
/// The one whose every `pkill` and `pgrep` looks for the stack's programs. The others look for more: run.sh also for what
/// runc and pasta left, some of it in namespaces of its own.
const STOPS_ALL: &str = "tools/lib/e2e-stop.sh";
/// What `STOPS_ALL` keeps to its own process namespace with, where the machine has any.
const HERE: &str = "weft_e2e_here ";

/// The lines of a script in `STOPS` that look for the stack's programs in every process namespace below their own.
fn past_its_namespace(file: &str, text: &str) -> Vec<String> {
    if !STOPS.contains(&file) {
        return Vec::new();
    }
    let of_the_stack =
        |pattern: &str| file == STOPS_ALL || pattern.contains("weft-") || pattern.contains("tools/e2e/");
    (1..)
        .zip(strip_hash_comments(text).lines())
        .filter(|(_, line)| {
            ["pkill", "pgrep"].iter().flat_map(|name| runs_of(line, name)).any(|(before, after)| {
                let words = words(before, after);
                // `pgrep -a` in a message is for a person, who sees what is whose.
                let ends = by_command_line(&words).is_some_and(|pattern| pattern.is_none_or(&of_the_stack))
                    && !words.iter().any(|word| word == "-af");
                let kept = before.ends_with(HERE) || words.iter().any(|word| word.starts_with("--ns="));
                ends && !kept
            })
        })
        .map(|(at, _)| {
            format!(
                "{file}:{at}: this also finds the programs of a stack that runs in a process namespace of its own, as \
                 tools/e2e/edge.sh makes one, and ends it: `weft_e2e_here pkill` after tools/lib/e2e-stop.sh, or `pkill \
                 --ns=$$ --nslist=pid`"
            )
        })
        .collect()
}

/// Where a line runs the program `name`: what stands before it, and after.
fn runs_of<'a>(line: &'a str, name: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    line.match_indices(name)
        .map(move |(at, _)| (line.get(..at).unwrap_or(""), line.get(at + name.len()..).unwrap_or("")))
        .filter(|(before, after)| {
            !before.ends_with(|c: char| c.is_alphanumeric() || "-_.".contains(c))
                && after.starts_with(char::is_whitespace)
        })
}

/// Whether a line runs `pkill` on whole command lines with a pattern that does not start with `^`.
fn ends_its_own_shell(line: &str) -> bool {
    runs_of(line, "pkill").any(|(before, after)| {
        by_command_line(&words(before, after)).is_some_and(|pattern| {
            !pattern.is_some_and(|pattern| pattern.trim_start_matches(['"', '\'']).starts_with('^'))
        })
    })
}

/// The pattern among these arguments of `pkill` or `pgrep`, if they have `-f`, and none if they have `-f` without one.
fn by_command_line(words: &[String]) -> Option<Option<&str>> {
    let (mut full, mut pattern) = (false, None);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "--signal" {
            words.next();
        } else if let Some(long) = word.strip_prefix("--") {
            full |= long == "full";
        } else if let Some(short) = word.strip_prefix('-') {
            full |= short.contains('f');
            // `-KILL` is a signal; `-u` and `-fu` are followed by a value.
            let signal = short.len() > 1 && !short.contains(|c: char| c.is_ascii_lowercase());
            if !signal && short.ends_with(|c| TAKES_A_VALUE.contains(c)) {
                words.next();
            }
        } else {
            pattern = pattern.or(Some(word.as_str()));
        }
    }
    full.then_some(pattern)
}

/// The words after a program up to the end of its command, without their quotes. A substitution among them is part of its
/// word; a backtick ends the command where one `before` it started it.
fn words(before: &str, text: &str) -> Vec<String> {
    let in_backticks = before.matches('`').count() % 2 == 1;
    let (mut words, mut word, mut quote) = (Vec::new(), String::new(), None);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if quote != Some('\'') => word.extend(chars.next()),
            _ if quote == Some(c) => quote = None,
            _ if quote.is_some() => word.push(c),
            '"' | '\'' => quote = Some(c),
            '$' | '<' if chars.as_str().starts_with('(') => {
                word.push(c);
                let mut open = 0_usize;
                for c in chars.by_ref() {
                    word.push(c);
                    match c {
                        '(' => open += 1,
                        ')' => open = open.saturating_sub(1),
                        _ => {}
                    }
                    if open == 0 {
                        break;
                    }
                }
            }
            '`' if !in_backticks => word.extend(chars.by_ref().take_while(|c| *c != '`')),
            ';' | '|' | '&' | ')' | '`' => break,
            _ if c.is_whitespace() => words.push(std::mem::take(&mut word)),
            _ => word.push(c),
        }
    }
    words.push(word);
    words.retain(|word| !word.is_empty());
    words
}

#[cfg(test)]
#[path = "orphan_kills_shells_tests.rs"]
mod tests;
