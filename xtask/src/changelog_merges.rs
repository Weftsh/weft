//! What a merge leaves in the changelog when both sides of it are kept (decision 0110): an entry that is there twice,
//! and the end of an old wording under the one that took its place. Git joins either without a conflict.

use std::collections::HashMap;

use super::FILE;

/// How many words in a row two entries may not share. On 2026-12-22, over the 409 versions the file had had, two
/// entries that were each their own shared at most 11, and two that were one entry at least 22.
const SAME: usize = 16;

/// One entry under `## Unreleased`: its lines, each with its number in the file.
type Entry<'a> = Vec<(usize, &'a str)>;

/// What a merge left under `## Unreleased` in `text`.
pub(super) fn problems(text: &str) -> Vec<String> {
    let (entries, strays) = unreleased(text);
    let mut problems = said_twice(&entries);
    problems.extend(strays.iter().map(|(at, line)| {
        format!(
            "{FILE}:{at}: \"{line}\" is in no entry, as when a merge keeps the end of an old one: delete it, or start the \
             entry it belongs to with `- `"
        )
    }));
    problems.extend(entries.iter().flat_map(|entry| ends_left(entry)));
    problems
}

/// The entries under `## Unreleased`, each from its `- ` to the next one or to a heading, and the indented lines there
/// that are in none.
fn unreleased(text: &str) -> (Vec<Entry<'_>>, Entry<'_>) {
    let mut entries: Vec<Entry<'_>> = Vec::new();
    let mut strays = Entry::new();
    let mut open = false;
    let section = text
        .lines()
        .enumerate()
        .skip_while(|(_, line)| *line != "## Unreleased")
        .skip(1)
        .take_while(|(_, line)| !line.starts_with("## "));
    for (at, line) in section {
        if let Some(first) = line.strip_prefix("- ") {
            entries.push(vec![(at + 1, first)]);
            open = true;
        } else if line.starts_with('#') {
            open = false;
        } else if line.trim().is_empty() {
            continue;
        } else if let (true, Some(entry)) = (open, entries.last_mut()) {
            entry.push((at + 1, line.trim()));
        } else if line.starts_with(char::is_whitespace) {
            strays.push((at + 1, line.trim()));
        }
    }
    (entries, strays)
}

/// Each entry that says what one above it does: [`SAME`] words in a row of it, whatever the lines they are on.
fn said_twice(entries: &[Entry<'_>]) -> Vec<String> {
    let said: Vec<(usize, Vec<String>)> = entries
        .iter()
        .filter_map(|entry| {
            let (first, _) = entry.first()?;
            Some((*first, entry.iter().flat_map(|(_, line)| words(line)).collect()))
        })
        .collect();
    let mut above: HashMap<&[String], usize> = HashMap::new();
    let mut problems = Vec::new();
    for (line, words) in &said {
        let again = words.windows(SAME).find_map(|run| Some((run, *above.get(run)?)));
        if let Some((run, first)) = again {
            problems.push(format!(
                "{FILE}:{line}: this entry says what the one on line {first} says (\"{}\"), as when a merge keeps both \
                 sides: keep one entry, with what either adds, or word it another way if they are two things",
                run.join(" ")
            ));
        }
        for run in words.windows(SAME) {
            above.entry(run).or_insert(*line);
        }
    }
    problems
}

/// The words of `line`, without their case and what stands between them.
fn words(line: &str) -> impl Iterator<Item = String> + '_ {
    line.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase)
}

/// Each line of `entry` that goes on with a sentence the line above it does not hold: that one ended, and this one
/// starts with a small letter.
fn ends_left(entry: &Entry<'_>) -> Vec<String> {
    entry
        .iter()
        .zip(entry.iter().skip(1))
        .filter(|((_, above), (_, line))| ends(above) && goes_on(line))
        .map(|(_, (at, line))| {
            format!(
                "{FILE}:{at}: \"{line}\" goes on with a sentence that is not there, as when a merge keeps the end of an \
                 old entry under a new one: delete what is left of the old one"
            )
        })
        .collect()
}

/// Whether a sentence ends with `line`. The dot of `e.g.` and its like ends none.
fn ends(line: &str) -> bool {
    let line = line.trim_end_matches(')');
    let last = line.split_whitespace().next_back().unwrap_or_default().trim_start_matches('(');
    line.ends_with(['.', '!', '?']) && !["e.g.", "i.e.", "etc.", "vs."].contains(&last)
}

/// Whether `line` starts in the middle of a sentence: with a plain word in small letters. A name such as `weft.sh`,
/// `npm/cli` or `macOS` may start a sentence, and so may code in backticks and what is in brackets.
fn goes_on(line: &str) -> bool {
    let first = line.split_whitespace().next().unwrap_or_default();
    let word = first.trim_end_matches([',', ';', ':', '.', ')']);
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && word.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == '\'')
}

#[cfg(test)]
#[path = "changelog_merges_tests.rs"]
mod tests;
