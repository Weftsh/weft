//! Each decision has a number of its own, and each decision the repository cites is there. Two that share one leave
//! every "decision 0216" naming either, so a rule can be read as the wrong one. (0194 and 0216 were each taken twice in
//! December 2026, by pull requests open at once, and 0250 by three.) So a new one is not counted: it takes a number GitHub
//! gave.

use std::collections::BTreeMap;
use std::path::Path;

const FOLDER: &str = "docs/decisions/";
/// The last decision numbered by counting. Those up to it keep their numbers; it never goes up again.
const COUNTED: u32 = 270;
/// The first issue whose number a decision may take: a lower one reads as a counted decision, and one under 0240 would
/// escape the size `agent_reading.rs` holds decisions to.
const FROM_ISSUES: u32 = 400;
/// GitHub gives each number once, to issues and pull requests together.
const RULE: &str = "a new decision takes the number of its issue, or of its pull request when there is none or it is \
                    under 0400, so that two open pull requests never take the same one";
/// The files that cite decisions: words people read, and code.
const READ: [&str; 12] =
    [".rs", ".md", ".ts", ".tsx", ".mjs", ".astro", ".css", ".sh", ".yml", ".toml", ".tla", ".feature"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let read = |file: &String| (file.clone(), std::fs::read_to_string(root.join(file)).unwrap_or_default());
    let texts: Vec<_> =
        files.iter().filter(|file| READ.iter().any(|end| file.ends_with(end))).map(read).collect();
    problems(&texts, COUNTED)
}

fn problems(texts: &[(String, String)], counted: u32) -> Vec<String> {
    let mut problems = Vec::new();
    let mut taken: BTreeMap<&str, &str> = BTreeMap::new();
    for (file, text) in texts {
        let Some(name) = file.strip_prefix(FOLDER) else { continue };
        let Some(number) = number_of(name) else {
            problems.push(format!("{file}: name it by its number, four digits, a dash and its title"));
            continue;
        };
        if let Some(other) = taken.insert(number, name) {
            problems.push(format!(
                "{file}: {number} is {other}'s already: {RULE}, and that of its pull request too when its issue has a \
                 decision. Change what cites it"
            ));
        }
        if number.parse().is_ok_and(|number: u32| number > counted && number < FROM_ISSUES) {
            problems
                .push(format!("{file}: {number} is the next of a row that ended at {counted:04}: {RULE}"));
        }
        if !text.starts_with(&format!("# {number}")) {
            problems.push(format!("{file}: its first line does not open with `# {number}`"));
        }
    }
    for (file, text) in texts {
        let missing = cited(text).into_iter().filter(|(_, number)| !taken.contains_key(number.as_str()));
        problems.extend(missing.map(|(line, number)| {
            format!("{file}:{line}: cites decision {number}, which {FOLDER} does not have")
        }));
    }
    problems
}

/// The number a decision's file is named by.
fn number_of(name: &str) -> Option<&str> {
    let (number, title) = name.strip_suffix(".md")?.split_once('-')?;
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (is_number(number) && !title.is_empty() && title.chars().all(plain)).then_some(number)
}

fn is_number(word: &str) -> bool {
    word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit())
}

/// Each number `text` cites, with its line: the one after "decision", or those after "decisions" up to the first word
/// that is no part of a list, as in "decisions 0077, 0078 and 0204".
fn cited(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut listing = false;
    for (at, line) in text.lines().enumerate() {
        for word in line.split_whitespace() {
            let plain = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if matches!(plain, "decision" | "decisions" | "Decision" | "Decisions") {
                listing = true;
            } else if listing && is_number(plain) {
                found.push((at + 1, plain.to_owned()));
                listing = !word.ends_with([')', '.', ':', ';']);
            } else if !matches!(plain, "" | "and" | "or") {
                listing = false;
            }
        }
    }
    found
}

#[cfg(test)]
#[path = "decision_numbers_tests.rs"]
mod tests;
