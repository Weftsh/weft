//! Static gate: a script, a workflow or a flow never runs `pkill -f` with a pattern that may stand anywhere in a command
//! line. The shell that runs it is `bash -c "<the whole script>"` for an agent and for some of CI, so its own command line
//! holds the pattern and it is ended too: exit code 143, and nothing said (issue 450).

use std::path::Path;

use crate::scan::strip_hash_comments;

/// The flows a person or an agent runs by hand. Its lines are read whole: a `#` starts a heading there.
const FLOWS: &str = "docs/e2e.md";
/// The options of `pkill` whose value is the word after them.
const TAKES_A_VALUE: &str = "FGPUgrstu";

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| scanned(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if text.contains("pkill") {
            problems.extend(found_in(file, &text));
        }
    }
    problems
}

fn scanned(file: &str) -> bool {
    file.ends_with(".sh") || file.starts_with(crate::workflows::DIR) || file == FLOWS
}

fn found_in(file: &str, text: &str) -> Vec<String> {
    let code = if file == FLOWS { text.to_owned() } else { strip_hash_comments(text) };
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

/// Whether a line runs `pkill` on whole command lines with a pattern that does not start with `^`.
fn ends_its_own_shell(line: &str) -> bool {
    line.match_indices("pkill").any(|(at, name)| {
        let (before, after) = (line.get(..at).unwrap_or(""), line.get(at + name.len()..).unwrap_or(""));
        let is_a_command = !before.ends_with(|c: char| c.is_alphanumeric() || "-_.".contains(c))
            && after.starts_with(char::is_whitespace);
        is_a_command && matches_anywhere(&words(after))
    })
}

/// Whether these arguments of `pkill` have `-f` and no pattern that starts with `^`.
fn matches_anywhere(words: &[String]) -> bool {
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
            pattern = pattern.or(Some(word));
        }
    }
    full && !pattern.is_some_and(|pattern| pattern.trim_start_matches(['"', '\'']).starts_with('^'))
}

/// The words up to the end of the command, without their quotes.
fn words(text: &str) -> Vec<String> {
    let (mut words, mut word, mut quote) = (Vec::new(), String::new(), None);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if quote != Some('\'') => word.extend(chars.next()),
            _ if quote == Some(c) => quote = None,
            _ if quote.is_some() => word.push(c),
            '"' | '\'' => quote = Some(c),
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
