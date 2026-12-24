//! Static gate: no step of a scenario waits up to a limit written as a number (#923). Each step wrote its own, 2 to 30
//! seconds sized for a quiet machine, and on a busy one it failed while the code was right (#913, #918). `ANSWERED_WITHIN`
//! is the one limit, which no busy machine needs, as a wait ends as soon as what it looks for is there.
//!
//! It reads what stands where a wait has its limit. A time under a name is taken, and so is one that is no limit: a pause
//! between two looks, how far a scenario's clock goes on.

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};

const STEPS: &str = "crates/features/src/steps/";
/// What stands before the limit of a wait, as `numbered` packs it.
const WAITS: [&str; 8] = [
    "Instant::now()+",
    "elapsed()<=",
    "elapsed()<",
    "elapsed()>=",
    "elapsed()>",
    "recv_timeout(",
    "timeout(",
    "timeout_global(Some(",
];
const TIMES: [&str; 2] = ["Duration::from_secs(", "Duration::from_millis("];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|file| has_steps(file))
        .filter_map(|file| Some((file, std::fs::read_to_string(root.join(file)).ok()?)))
        .flat_map(|(file, text)| {
            numbered(&text).into_iter().map(move |line| {
                format!(
                    "{file}:{line}: a step waits up to a number of its own, which a busy machine can need more than: \
                     wait up to `ANSWERED_WITHIN` ({STEPS}https.rs), best with `comes_to`; a time that is no limit gets \
                     a name that says what it is"
                )
            })
        })
        .collect()
}

fn has_steps(file: &str) -> bool {
    file.starts_with(STEPS) && file.ends_with(".rs") && !file.ends_with("_tests.rs")
}

/// The lines of `text` on which a wait's limit is written as a number.
fn numbered(text: &str) -> Vec<usize> {
    if !TIMES.iter().any(|time| text.contains(time)) {
        return Vec::new();
    }
    let code = blank_literals(&strip_comments_preserving_newlines(text));
    // Without its spaces, as a line may break anywhere in a wait, but for one between two words: `match timeout(` is not
    // `matchtimeout(`. And the line each byte left was on.
    let (mut packed, mut lines, mut line, mut spaced) = (String::new(), Vec::new(), 1, false);
    for c in code.chars() {
        line += usize::from(c == '\n');
        if c.is_whitespace() {
            spaced = true;
            continue;
        }
        if spaced && in_a_word(c) && packed.ends_with(in_a_word) {
            packed.push(' ');
        }
        spaced = false;
        packed.push(c);
        lines.resize(packed.len(), line);
    }
    let mut found: Vec<usize> = WAITS
        .iter()
        .flat_map(|wait| packed.match_indices(wait).map(move |(at, _)| (at, at + wait.len())))
        .filter(|(at, limit)| starts_a_name(&packed, *at) && is_a_number(&packed[*limit..]))
        .filter_map(|(_, limit)| lines.get(limit).copied())
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Whether what begins `at` is a whole name, not the end of a longer one: `build_timeout(` sets what is under test.
fn starts_a_name(packed: &str, at: usize) -> bool {
    !packed[..at].ends_with(in_a_word)
}

fn in_a_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `limit` begins with a time made of a number, or with a multiple of one.
fn is_a_number(limit: &str) -> bool {
    let time = limit.trim_start_matches(|c: char| c.is_ascii_digit() || c == '_' || c == '*');
    let time = ["std::time::", "core::time::", "tokio::time::", "time::"]
        .iter()
        .find_map(|path| time.strip_prefix(path))
        .unwrap_or(time);
    TIMES.iter().filter_map(|call| time.strip_prefix(call)).any(|given| {
        let given = given.split(')').next().unwrap_or_default();
        // Each word in it is a number, which may say its type: `10_u64`.
        let mut words = given.split(['*', '+', ',']).filter(|word| !word.is_empty()).peekable();
        words.peek().is_some() && words.all(|word| word.starts_with(|c: char| c.is_ascii_digit()))
    })
}

#[cfg(test)]
#[path = "timed_waits_tests.rs"]
mod tests;
