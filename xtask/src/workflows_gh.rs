//! Static gate: a question to GitHub that gets no answer never passes for an answer. `set -e` does not see a
//! `$(gh ...)` that fails inside another command (in its arguments, a `case`, the list of a `for`, or behind `local`),
//! and the script goes on with an empty text: two failed reads were equal, and passed for an exact revert (PR #224).
//! So it stands only as the whole right side of an assignment, whose failure is the command's own, and not where bash
//! skips `set -e` for that too: before a `&&`, after a `!` that no `if` or `while` asks, or before the last command that
//! one asks.
//!
//! It reads the line the assignment is on and what follows it, not the commands around it: one inside a longer
//! `x=$(...)`, or in a function called before a `&&`, passes, though bash drops `set -e` in there.

use std::path::Path;

use crate::scan::strip_hash_comments;

const WHY: &str = "`$(gh ...)` inside another command, before `&&`, after `!` or before the last command an `if` asks: \
                   `set -e` does not see it fail there, and the script goes on with an empty text \
                   for GitHub's answer. Ask on a line of its own, `answer=$(gh ...)`, with no `local`, `export`, \
                   `readonly` or `declare` before it, then use \"$answer\" (PR #224)";

/// The words a command may follow on the same line, and a workflow's `run:`.
const BEFORE_A_COMMAND: [&str; 9] = ["then", "do", "else", "if", "elif", "while", "until", "{", "run:"];

/// The words that ask how a command ended, so that a `!` between them and it hides nothing.
const ASKS_HOW_IT_ENDED: [&str; 4] = ["if", "elif", "while", "until"];

pub(crate) fn loses_githubs_answer(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| file.ends_with(".sh") || file.starts_with(super::DIR)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        // Most ask GitHub nothing, and reading comments out of every one is most of what this check takes.
        if text.contains("gh ") {
            problems.extend(found_in(file, &text));
        }
    }
    problems
}

fn found_in(file: &str, text: &str) -> Vec<String> {
    let code = strip_hash_comments(text);
    code.match_indices("$(")
        .filter_map(|(at, open)| Some((code.get(..at)?, code.get(at + open.len()..)?)))
        .filter(|(before, inside)| asks_github(inside) && !is_an_assignment(before, inside))
        .map(|(before, _)| format!("{file}:{}: {WHY}", before.matches('\n').count() + 1))
        .collect()
}

fn asks_github(inside: &str) -> bool {
    inside.trim_start().strip_prefix("gh").is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

/// Whether the substitution between `before` and the end of `inside` is all that a plain assignment gives its name.
fn is_an_assignment(before: &str, inside: &str) -> bool {
    let (before, quoted) = before.strip_suffix('"').map_or((before, false), |before| (before, true));
    let Some(target) = before.strip_suffix('=') else { return false };
    let target = target.strip_suffix('+').unwrap_or(target);
    let ahead = target.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let after = after_its_end(inside)
        .and_then(|after| if quoted { after.strip_prefix('"') } else { Some(after) })
        .is_some_and(ends_the_command);
    ahead.len() < target.len() && starts_a_command(ahead) && after && !is_asked_with_more(ahead, inside)
}

/// Whether an `if` or a `while` asks this assignment and then another command, whose end alone decides:
/// `if x=$(gh ...); y; then`.
fn is_asked_with_more(ahead: &str, inside: &str) -> bool {
    let asks = ahead.split_whitespace().rev().find(|word| *word != "!");
    if !asks.is_some_and(|word| ASKS_HOW_IT_ENDED.contains(&word)) {
        return false;
    }
    let after = after_its_end(inside).unwrap_or_default();
    let next = after.trim_start_matches(['"', ' ', '\t', '\n', ';', '\\']);
    !next.starts_with("||") && !matches!(next.split_whitespace().next(), Some("then" | "do"))
}

/// Whether what follows `ahead` on its line, or on the lines a `\` makes one with it, is a command of its own.
fn starts_a_command(ahead: &str) -> bool {
    let mut from = 0;
    for (at, _) in ahead.rmatch_indices('\n') {
        if !ahead.get(..at).is_some_and(|text| text.ends_with('\\')) {
            from = at + 1;
            break;
        }
    }
    let line = ahead.get(from..).unwrap_or_default();
    let said = line.trim_end();
    let opens_a_subshell = said.ends_with('(') && !said.ends_with("$(");
    let ends_a_case = said.ends_with(')') && said.matches(')').count() > said.matches('(').count();
    let mut words = said.split_whitespace().rev();
    let follows_a_word = said.len() < line.len()
        && match words.next() {
            Some("!") => words.next().is_some_and(|word| ASKS_HOW_IT_ENDED.contains(&word)),
            word => word.is_some_and(|word| BEFORE_A_COMMAND.contains(&word)),
        };
    said.is_empty()
        || said.ends_with([';', '&'])
        || said.ends_with("||")
        || opens_a_subshell
        || ends_a_case
        || follows_a_word
}

/// Whether nothing more of the same command follows: `x=$(gh ...) other` runs `other`, whose end hides the failure.
/// Nor may a `&&`, also behind the `}` or `)` of a group: `set -e` skips every command of such a list but the last.
fn ends_the_command(after: &str) -> bool {
    let after = after.trim_start_matches([' ', '\t']);
    let after = after.strip_prefix("\\\n").unwrap_or(after).trim_start_matches([' ', '\t']);
    let behind_a_group = after.trim_start_matches([' ', '\t', '\n', ';', ')', '}']);
    !behind_a_group.starts_with("&&")
        && (after.is_empty() || after.starts_with(['\n', ';', ')']) || after.starts_with("||"))
}

/// What stands after the `)` that ends a substitution, whose text `inside` begins with.
fn after_its_end(inside: &str) -> Option<&str> {
    let mut open = vec!['('];
    let (mut last, mut escaped) = ('(', false);
    for (at, c) in inside.char_indices() {
        let within = open.last().copied()?;
        if escaped {
            escaped = false;
        } else if within == '\'' {
            if c == '\'' {
                open.pop();
            }
        } else {
            match c {
                '\\' => escaped = true,
                '"' if within == '"' => drop(open.pop()),
                '\'' if within == '"' => {}
                '"' | '\'' => open.push(c),
                '(' if within == '(' || last == '$' => open.push(c),
                ')' if within == '(' => drop(open.pop()),
                _ => {}
            }
        }
        if open.is_empty() {
            return inside.get(at + c.len_utf8()..);
        }
        last = c;
    }
    None
}

#[cfg(test)]
#[path = "workflows_gh_tests.rs"]
mod tests;
