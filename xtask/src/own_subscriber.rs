//! Static gate: a test sets a subscriber of its own through `weft_testkit` (`heard_by`, `heard_while_kept`,
//! `heard_through`), and never with `tracing`'s own functions. While such a subscriber is the only one in the process, a
//! thread or a task without it that comes to a line first turns the line off for everybody (#2248).
//!
//! Each file is read alone, by its words. So a module called `subscriber` or `dispatcher` is taken for `tracing`'s, unless
//! its path begins at `crate`, `self` or `super`, and `.set_default()` with nothing between its brackets for
//! `SubscriberInitExt`'s, on whatever value. Not seen: a module that another file brings in under another name
//! (`use super::sub;`).

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};

/// What sets a subscriber, and what of `weft_testkit` to call for it.
const SETS: [(&str, &str); 3] =
    [("with_default", "heard_by"), ("set_default", "heard_while_kept"), ("with_subscriber", "heard_through")];
/// The modules of `tracing` with both a `with_default` and a `set_default`.
const MODULES: [&str; 2] = ["subscriber", "dispatcher"];
/// `weft_testkit` is what sets them, and the steps set theirs in a program of their own.
const MAY: [&str; 2] = ["crates/testkit/", "crates/features/src/steps/"];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| scanned(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        problems.extend(set_by_hand(&text).into_iter().map(|(line, sets, instead)| {
            format!(
                "{file}:{line}: with `{sets}` a line that another thread comes to first is lost to this subscriber: set \
                 it with `weft_testkit::{instead}`"
            )
        }));
    }
    problems
}

fn scanned(file: &str) -> bool {
    (file.starts_with("bins/") || file.starts_with("crates/"))
        && file.ends_with(".rs")
        && !MAY.iter().any(|folder| file.starts_with(folder))
}

/// Each place where `text` sets a subscriber by hand or brings in what does: its line, what it says, and what to say.
fn set_by_hand(text: &str) -> Vec<(usize, &'static str, &'static str)> {
    // Hardly a file has one of the words, and reading comments out of every one is most of what this would take.
    if !SETS.iter().any(|(sets, _)| text.contains(sets)) {
        return Vec::new();
    }
    let code = blank_literals(&strip_comments_preserving_newlines(text));
    let words = Words::of(&code);
    let paths = words.paths();
    // Every name the file has for one of `names`.
    let called = |names: &[&'static str]| -> Vec<&str> {
        let renamed = paths.iter().filter(|path| path.names.last().is_some_and(|last| names.contains(last)));
        names.iter().copied().chain(renamed.filter_map(|path| path.renamed)).collect()
    };
    let modules = called(&MODULES);
    let with_trait = [modules.clone(), called(&["SubscriberInitExt"])].concat();
    let of_futures = called(&["WithSubscriber"]);
    let all_of_one =
        paths.iter().any(|path| matches!(path.names.as_slice(), [.., of, "*"] if modules.contains(of)));

    let mut found = Vec::new();
    for path in &paths {
        let Some((sets, instead)) = SETS.iter().find(|(sets, _)| path.names.last() == Some(sets)) else {
            continue;
        };
        let has_it: &[&str] = match *sets {
            "with_default" => &modules,
            "set_default" => &with_trait,
            _ => &of_futures,
        };
        let by_hand = match path.names.as_slice() {
            [first, .., of, _] | [first @ of, _] => {
                let ours = ["crate", "self", "super"].contains(first)
                    && !path.names.iter().any(|name| name.starts_with("tracing"));
                has_it.contains(of) && !ours
            }
            _ => match (words.before(path.at, 2), words.before(path.at, 1)) {
                // `..with_default()` is no value's.
                (before, ".") if before != "." => match *sets {
                    "with_subscriber" => matches!(words.at(path.at + 1), "(" | "::"),
                    "set_default" => (words.at(path.at + 1), words.at(path.at + 2)) == ("(", ")"),
                    // `Targets::with_default` sets a level.
                    _ => false,
                },
                // `<S as SubscriberInitExt>::set_default`
                (">", "::") => has_it.contains(&words.before(path.at, 3)),
                (_, "fn") => false,
                _ => all_of_one && *sets != "with_subscriber" && words.at(path.at + 1) == "(",
            },
        };
        if by_hand {
            found.push((words.line(path.at), *sets, *instead));
        }
    }
    found
}

/// A path as a file says it, each one of a `use` with braces whole.
struct Said<'a> {
    names: Vec<&'a str>,
    /// Which of the words its last name is.
    at: usize,
    /// What stands after its `as`.
    renamed: Option<&'a str>,
}

/// Code as its words, its `::` and its other signs, each with its line.
struct Words<'a>(Vec<(usize, &'a str)>);

impl<'a> Words<'a> {
    fn of(code: &'a str) -> Self {
        let (mut found, mut line, mut rest) = (Vec::new(), 1, code);
        while let Some(first) = rest.chars().next() {
            let word = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            let sign = if rest.starts_with("::") { 2 } else { first.len_utf8() };
            let (token, after) = rest.split_at(if word > 0 { word } else { sign });
            if first == '\n' {
                line += 1;
            }
            if !first.is_whitespace() {
                found.push((line, token));
            }
            rest = after;
        }
        Self(found)
    }

    fn at(&self, at: usize) -> &'a str {
        self.0.get(at).map_or("", |(_, token)| token)
    }

    fn before(&self, at: usize, by: usize) -> &'a str {
        at.checked_sub(by).map_or("", |at| self.at(at))
    }

    fn line(&self, at: usize) -> usize {
        self.0.get(at).map_or(0, |(line, _)| *line)
    }

    fn paths(&self) -> Vec<Said<'a>> {
        let (mut said, mut at) = (Vec::new(), 0);
        while at < self.0.len() {
            at = if self.at(at).starts_with(is_word) { self.path(at, &[], &mut said) } else { at + 1 };
        }
        said
    }

    /// Reads the path whose next name is at `at`, after those `within`, and says where to read on.
    fn path(&self, mut at: usize, within: &[&'a str], said: &mut Vec<Said<'a>>) -> usize {
        let mut names = within.to_vec();
        names.push(self.at(at));
        while self.at(at + 1) == "::" {
            let next = self.at(at + 2);
            if next == "{" {
                at += 3;
                while !matches!(self.at(at), "}" | "") {
                    let named = self.at(at) == "*" || self.at(at).starts_with(is_word);
                    at = if named { self.path(at, &names, said) } else { at + 1 };
                }
                return at + 1;
            }
            if next != "*" && !next.starts_with(is_word) {
                break;
            }
            names.push(next);
            at += 2;
        }
        // `use tracing::subscriber::{self as sub}` names `tracing::subscriber`.
        if names.len() > 1 && names.last() == Some(&"self") {
            names.pop();
        }
        let renamed = (self.at(at + 1) == "as").then(|| self.at(at + 2));
        said.push(Said { names, at, renamed });
        at + 1
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
#[path = "own_subscriber_tests.rs"]
mod tests;
