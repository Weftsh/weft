//! Static gate: a node program that asks whether it was started or imported asks by a path without links (#884). Node
//! gives `import.meta.url` without the links on the way and `process.argv[1]` as it was typed, so a program that compared
//! the two did nothing, and ended well, when a link led to it. A URL's `pathname` is no path either, wherever it stands:
//! a space is `%20`, so the file it names is not there in a folder with a space in its name.
//!
//! It reads a comparison that names both, and a `pathname` taken where the URL is made. One whose sides, or whose URL,
//! were put in constants first is not seen.

use std::path::Path;

use crate::scan::strip_ts_comments;

const TYPED: &str = "process.argv[1]";
const OWN: &str = "import.meta.";
const OWN_URL: &str = "import.meta.url";
const MADE: &str = "new URL(";
const ENCODED: &str = ".pathname";
const SCRIPTS: [&str; 5] = [".mjs", ".js", ".mts", ".ts", ".tsx"];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| SCRIPTS.iter().any(|end| file.ends_with(end))) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        let typed = as_typed(&text);
        let encoded: Vec<usize> =
            as_encoded(&text).into_iter().filter(|line| !typed.contains(line)).collect();
        problems.extend(typed.into_iter().map(|line| {
            format!(
                "{file}:{line}: compares `{TYPED}`, the path as it was typed, with this file's own, which has no links \
                 in it and is percent-encoded in a URL: started through a link it does nothing and ends well. Write \
                 `existsSync({TYPED} ?? \"\") && realpathSync({TYPED}) === fileURLToPath(import.meta.url)`"
            )
        }));
        problems.extend(encoded.into_iter().map(|line| {
            format!(
                "{file}:{line}: takes the `{ENCODED}` of a URL made from `{OWN_URL}` for a path: it is percent-encoded, \
                 so in a folder with a space in its name there is no such file. Write `import.meta.dirname`, or \
                 `fileURLToPath(...)` around the URL"
            )
        }));
    }
    problems
}

/// The lines of `text` that take the `pathname` of a URL made from the file's own.
fn as_encoded(text: &str) -> Vec<usize> {
    if !text.contains(OWN_URL) || !text.contains(ENCODED) {
        return Vec::new();
    }
    let code = strip_ts_comments(text);
    let mut lines: Vec<usize> = code
        .match_indices(MADE)
        .filter(|(at, _)| {
            let from = &code[at + MADE.len()..];
            let given = &from[..closes(from)];
            let after = from[given.len()..].strip_prefix(')').unwrap_or_default();
            given.contains(OWN_URL) && after.trim_start().starts_with(ENCODED)
        })
        .map(|(at, _)| line_of(&code, at))
        .collect();
    lines.dedup();
    lines
}

/// Where the bracket that was opened right before `code` closes, or where `code` ends.
fn closes(code: &str) -> usize {
    let mut open = 0usize;
    for (at, c) in code.char_indices() {
        match c {
            '(' => open += 1,
            ')' if open == 0 => return at,
            ')' => open -= 1,
            _ => {}
        }
    }
    code.len()
}

fn line_of(code: &str, at: usize) -> usize {
    code[..at].matches('\n').count() + 1
}

/// The lines of `text` that compare the path a program was started by with its own, where a link on the way makes
/// the two differ.
fn as_typed(text: &str) -> Vec<usize> {
    // Few files name it, and reading comments out of every one is most of what this check would take.
    if !text.contains(TYPED) {
        return Vec::new();
    }
    let code = strip_ts_comments(text);
    let mut lines: Vec<usize> = ["==", "!="]
        .iter()
        .flat_map(|sign| code.match_indices(sign))
        .filter(|(at, sign)| {
            // `===` and `!==` hold a sign and one `=` more, on either side of it.
            let before = left(code[..*at].trim_end_matches(['=', '!']));
            let after = right(code[at + sign.len()..].trim_start_matches('='));
            misses(before, after) || misses(after, before)
        })
        .map(|(at, _)| line_of(&code, at))
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// Whether `typed` is the path as it was typed, links and all, and `own` this file's.
fn misses(typed: &str, own: &str) -> bool {
    typed.contains(TYPED) && own.contains(OWN) && !typed.contains("realpath")
}

/// The side of a comparison that ends where `code` does.
fn left(code: &str) -> &str {
    let mut open = 0usize;
    for (at, c) in code.char_indices().rev() {
        match c {
            ')' | ']' | '}' => open += 1,
            '(' | '[' | '{' if open > 0 => open -= 1,
            _ if open == 0 && ends_a_side(c) => return &code[at + c.len_utf8()..],
            _ => {}
        }
    }
    code
}

/// The side of a comparison that starts where `code` does.
fn right(code: &str) -> &str {
    let mut open = 0usize;
    for (at, c) in code.char_indices() {
        match c {
            '(' | '[' | '{' => open += 1,
            ')' | ']' | '}' if open > 0 => open -= 1,
            _ if open == 0 && ends_a_side(c) => return &code[..at],
            _ => {}
        }
    }
    code
}

/// What stands beside a comparison and is no part of it, outside every bracket opened in it.
fn ends_a_side(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | ')' | ']' | '}' | '&' | '|' | '?' | ';' | ',' | '=')
}

#[cfg(test)]
#[path = "started_by_path_tests.rs"]
mod tests;
