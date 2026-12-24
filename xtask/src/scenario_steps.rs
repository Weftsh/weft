//! The scenarios that use a step whose code a change adds or edits, so that they are run on a busy machine as well.
//!
//! A step is its words and its function, with the comments above them. It is compared with those its file had before,
//! as `scenarios.rs` compares scenarios. When anything else in a file of steps changed, such as a helper, each step of
//! the file may do something else now: those come after the steps that changed themselves.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

use regex_lite::Regex;

use crate::Result;
use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::scenarios::{Scenario, Step, all_run, git};

#[path = "scenario_step_words.rs"]
mod words;

use words::{constants, rust_words, typescript_words};

/// Who runs scenarios, and where their steps stand.
#[derive(Debug)]
struct Runner {
    name: &'static str,
    /// Which of the scenarios `scenarios.rs` lists are its own.
    dashboard: bool,
    steps: &'static str,
    /// What the steps use stands here, them included.
    beside: &'static str,
    extension: &'static str,
    tests: &'static str,
    /// How many scenarios a change to steps adds at most.
    most: usize,
}

const RUNNERS: [Runner; 2] = [
    Runner {
        name: "weft-features",
        dashboard: false,
        steps: "crates/features/src/steps/",
        beside: "crates/features/src/",
        extension: ".rs",
        tests: "_tests.rs",
        most: 12,
    },
    Runner {
        name: "the dashboard's tests",
        dashboard: true,
        steps: "web/dashboard/tests/steps/",
        beside: "web/dashboard/tests/",
        extension: ".ts",
        tests: ".test.ts",
        most: 4,
    },
];

impl Runner {
    fn has(&self, file: &str) -> bool {
        file.starts_with(self.beside) && file.ends_with(self.extension) && !file.ends_with(self.tests)
    }

    fn runs(&self, file: &str) -> bool {
        file.starts_with("specs/features/dashboard/") == self.dashboard
    }
}

/// What a file of steps holds.
#[derive(Debug, Default)]
struct Read {
    steps: Vec<Definition>,
    /// Its lines that are of no step.
    rest: Vec<String>,
}

#[derive(Debug)]
struct Definition {
    line: usize,
    /// As they are written.
    words: String,
    /// What a step must be to be this one: cucumber keeps a `given` and a `when` apart, and playwright-bdd does not.
    kind: Option<&'static str>,
    pattern: Regex,
    /// All its lines, from the comments above it to the end of its function.
    is: String,
}

impl Definition {
    fn is_of(&self, step: &Step) -> bool {
        self.kind.is_none_or(|kind| kind == step.kind) && self.pattern.is_match(&step.text)
    }
}

/// A step of the change, by the places in the list of all scenarios of those that use it.
#[derive(Debug)]
struct Changed {
    said: String,
    uses: Vec<usize>,
}

#[derive(Debug, Default)]
pub(crate) struct ForSteps {
    /// Each with its file.
    pub(crate) run: Vec<(String, Scenario)>,
    /// What is not run, in words.
    pub(crate) unrun: Vec<String>,
}

/// What the steps that `files` changed since the commit `began` add to the scenarios `named` already.
pub(crate) fn since(root: &Path, began: &str, files: &[String], named: &[String]) -> Result<ForSteps> {
    let mut found = ForSteps::default();
    let is_beside =
        |file: &&String| RUNNERS.iter().any(|runner| runner.has(file)) && root.join(file).exists();
    let files: Vec<&String> = files.iter().filter(is_beside).collect();
    if files.is_empty() {
        return Ok(found);
    }
    let all = all_run(root)?;
    for runner in &RUNNERS {
        // Those that changed themselves, and those that did for something else in their file.
        let mut changed = [Vec::new(), Vec::new()];
        for file in files.iter().filter(|file| runner.has(file)) {
            let now = std::fs::read_to_string(root.join(file)).map_err(|why| format!("{file}: {why}"))?;
            let now = if file.starts_with(runner.steps) { read(file, &now)? } else { Read::default() };
            if now.steps.is_empty() {
                found
                    .unrun
                    .push(format!("nothing is run for {file}: it holds no step, and steps may use it"));
                continue;
            }
            // One that could not be read before is new to this.
            let before = git(root, &["show", &format!("{began}:{file}")])?.unwrap_or_default();
            let before = read(file, &before).unwrap_or_default();
            for (step, itself) in differing(&before, now) {
                let used = |(_, (file, scenario)): &(usize, &(String, Scenario))| {
                    runner.runs(file) && scenario.steps.iter().any(|used| step.is_of(used))
                };
                let uses = all.iter().enumerate().filter(used).map(|(at, _)| at).collect();
                let said = format!("`{}` ({file}:{})", step.words, step.line);
                let [own, others] = &mut changed;
                if itself { own } else { others }.push(Changed { said, uses });
            }
        }
        let is_named =
            |(_, (file, scenario)): &(usize, &(String, Scenario))| named.contains(&scenario.named(file));
        let mut taken: BTreeSet<usize> = all.iter().enumerate().filter(is_named).map(|(at, _)| at).collect();
        let chosen = choose(&changed, runner.most, &mut taken);
        found.run.extend(chosen.iter().filter_map(|at| all.get(*at)).cloned());
        for Changed { said, uses } in changed.iter().flatten() {
            let left = uses.iter().filter(|at| !taken.contains(at)).count();
            if uses.is_empty() {
                found.unrun.push(format!("no scenario that {} run uses {said}", runner.name));
            } else if left > 0 {
                found.unrun.push(format!("left out: {left} of the {} scenarios that use {said}", uses.len()));
            }
        }
    }
    Ok(found)
}

/// The steps of `now` that a change since `before` reaches, each with whether it changed itself.
fn differing(before: &Read, now: Read) -> Vec<(Definition, bool)> {
    let all = before.rest != now.rest;
    let had: BTreeSet<&str> = before.steps.iter().map(|step| step.is.as_str()).collect();
    let steps = now.steps.into_iter().map(|step| {
        let itself = !had.contains(step.is.as_str());
        (step, itself)
    });
    steps.filter(|(_, itself)| all || *itself).collect()
}

/// At most `most` scenarios that are not `taken` yet, which they are then. The first group has all of its own before the
/// next has one, and in a group each step has one before any has a second.
fn choose(groups: &[Vec<Changed>], most: usize, taken: &mut BTreeSet<usize>) -> Vec<usize> {
    let mut chosen = Vec::new();
    for group in groups {
        let rounds = group.iter().map(|step| step.uses.len()).max().unwrap_or(0);
        for round in 1..=rounds {
            for step in group {
                let has = step.uses.iter().filter(|at| taken.contains(at)).count();
                let next = step.uses.iter().find(|at| !taken.contains(at));
                if let Some(next) = next.filter(|_| has < round && chosen.len() < most) {
                    taken.insert(*next);
                    chosen.push(*next);
                }
            }
        }
    }
    chosen
}

const RUST: [(&str, &str); 3] = [("#[given(", "given"), ("#[when(", "when"), ("#[then(", "then")];
const TYPESCRIPT: [&str; 3] = ["Given(", "When(", "Then("];

/// The steps of a file by the layout rustfmt and Prettier give it: one begins and ends at the start of a line.
fn read(file: &str, text: &str) -> Result<Read> {
    let is_rust = file.ends_with(".rs");
    // In Rust a text of several lines may hold anything at the start of one.
    let code =
        if is_rust { blank_literals(&strip_comments_preserving_newlines(text)) } else { text.to_owned() };
    let code: Vec<&str> = code.lines().collect();
    let lines: Vec<&str> = text.lines().collect();
    let texts = if is_rust { BTreeMap::new() } else { constants(text) };
    let begins = |line: &str| -> Option<(&'static str, Option<&'static str>)> {
        if is_rust {
            RUST.iter().find(|(word, _)| line.starts_with(word)).map(|(word, kind)| (*word, Some(*kind)))
        } else {
            TYPESCRIPT.iter().find(|word| line.starts_with(**word)).map(|word| (*word, None))
        }
    };
    let ends = |line: &str| match is_rust {
        true => line == "}" || (line.ends_with("{}") && !line.starts_with(' ')),
        false => line.ends_with(");") && !line.starts_with(' '),
    };
    let mut found = Read::default();
    let mut next = 0;
    while let Some(line) = code.get(next) {
        if begins(line).is_none() {
            found.rest.extend(lines.get(next).filter(|line| !line.trim().is_empty()).map(|&l| l.to_owned()));
            next += 1;
            continue;
        }
        let refused = |at: usize, why: &str| {
            format!(
                "{file}:{}: {why}. Write it as the steps beside it are, or teach xtask/src/scenario_steps.rs this way",
                at + 1
            )
        };
        let long = code.iter().skip(next).position(|line| ends(line));
        let block: Range<usize> = next..next + long.ok_or_else(|| refused(next, "this step has no end"))? + 1;
        // Cut short, a change to the rest of it would pass for one beside the steps.
        let after = code.iter().skip(block.end).find(|line| !line.trim().is_empty());
        if after.is_some_and(|line| line.starts_with([' ', '}', ')'])) {
            return Err(refused(block.end, "this goes on after the step above it seemed to end").into());
        }
        let mut above = Vec::new();
        while let Some(line) = found.rest.pop_if(|line| is_above(line)) {
            // An empty line between them was not kept: only what stands right above is the step's.
            if lines.get(next.wrapping_sub(above.len() + 1)) != Some(&line.as_str()) {
                found.rest.push(line);
                break;
            }
            above.push(line);
        }
        above.reverse();
        above.extend(lines.get(block.clone()).unwrap_or_default().iter().map(|&line| line.to_owned()));
        let is = above.join("\n");
        for at in block.clone() {
            let Some((word, kind)) = code.get(at).and_then(|line| begins(line)) else { continue };
            let from = lines.get(at..block.end).unwrap_or_default().join("\n");
            let from = from.strip_prefix(word).unwrap_or_default();
            let words = if is_rust { rust_words(from) } else { typescript_words(from, &texts) };
            let words = words.ok_or_else(|| refused(at, "the words of this step cannot be read"))?;
            let pattern = Regex::new(&words.pattern).map_err(|why| refused(at, &why.to_string()))?;
            let (line, words, is) = (at + 1, words.written, is.clone());
            found.steps.push(Definition { line, words, kind, pattern, is });
        }
        next = block.end;
    }
    Ok(found)
}

/// Whether a line, right above a step, is of it: a comment, or another attribute of its function.
fn is_above(line: &str) -> bool {
    ["//", "/*", "*", "#["].iter().any(|begin| line.trim_start().starts_with(begin))
}

#[cfg(test)]
#[path = "scenario_steps_tests.rs"]
mod tests;
