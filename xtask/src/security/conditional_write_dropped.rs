//! The bool answer of a store's conditional write (`Result<bool, _>`: true = written, false = refused) must not be
//! thrown away. `Result` is `#[must_use]`, but `?` unwraps it to a plain `bool` that Rust lets you drop: a step then
//! acts as if the write happened (PR #1484 / #1459, `moving.rs` / `WhoDrains.tla` claim NoneAdrift). Match on the
//! answer: act on a refusal (look again, say so, or give it back), as `moving_drain` does after that fix.
//!
//! Method names come from `crates/ports`: every trait method whose only `Result` answer is `Result<bool, …>`. Names that
//! also answer `Result<(), _>` or another type under the same name are left out (they collide with ordinary writes). A
//! new conditional write on a port is covered when its answer is bool alone. Shipping code scanned: `crates/application`
//! (where ports are called). The control plane goes through application use cases that already match on the bool.
//!
//! A call is followed to the end of its statement: what is done to the answer after `.await`, and what the statement
//! does with what is left. Only a call awaited where it is made is followed, not a future kept for later.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::Code;
use crate::scan::{blank_literals, strip_comments_preserving_newlines};

const PORTS: &str = "crates/ports/src/";
const APPLICATION: &str = "crates/application/src/";
/// In a comment on a line of the statement, or among the comment lines right above it, with the reason after it: why this
/// refusal needs nothing done. Better than an empty `if`, which reads as if something were.
const ALLOW: &str = "conditional-write-dropped:";

const MESSAGE: &str = "drops the bool answer of a conditional write: match on it and act on a refusal (look again, \
                       say so, or give it back), as `moving_drain` does after #1484; where a refusal needs nothing, \
                       say why in a comment above it: `// conditional-write-dropped: <reason>`";

pub(super) fn shape(root: &Path, files: &[String], code: &[Code]) -> Vec<String> {
    let methods = methods_of(root, files);
    if methods.is_empty() {
        return vec![format!("{PORTS}: no trait method answering Result<bool, _> was found")];
    }
    let shipping = code.iter().filter(|(file, _)| ships(file));
    // `code` comes without its comment lines, and a marker is one: those are read from the file as it is written.
    let written = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    shipping.flat_map(|(file, text)| dropped(file, text, &written(file), &methods)).collect()
}

fn ships(file: &str) -> bool {
    file.starts_with(APPLICATION) && file.ends_with(".rs") && !file.ends_with("_tests.rs")
}

/// Trait methods in `crates/ports` whose every `Result` answer is `Result<bool, …>` (not also `Result<(), _>`).
fn methods_of(root: &Path, files: &[String]) -> BTreeSet<String> {
    let mut kinds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let ports = files.iter().filter(|file| file.starts_with(PORTS) && file.ends_with(".rs"));
    for file in ports {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        let code = blank_literals(&strip_comments_preserving_newlines(&text));
        for (name, inner) in results_of(&code) {
            kinds.entry(name).or_default().insert(inner);
        }
    }
    kinds
        .into_iter()
        .filter(|(_, found)| found.len() == 1 && found.contains("bool"))
        .map(|(name, _)| name)
        .collect()
}

/// Each `fn` name in `code` and the inner type of each `Result<…>` in its signature (through the next `fn`).
fn results_of(code: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = code;
    while let Some(at) = rest.find("fn ") {
        let after = &rest[at + 3..];
        let name_len = after.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(after.len());
        let name = after[..name_len].to_owned();
        let body = &after[name_len..];
        let next = body.find("fn ").unwrap_or(body.len());
        let window = &body[..next];
        for (inner_at, _) in window.match_indices("Result<") {
            let inner = &window[inner_at + "Result<".len()..];
            let end = inner.find([',', '>']).unwrap_or(inner.len());
            let kind = inner[..end].trim().to_owned();
            if !name.is_empty() && !kind.is_empty() {
                found.push((name.clone(), kind));
            }
        }
        rest = &body[next..];
    }
    found
}

/// Each call in `text` of one of `methods` whose answer is thrown away, with its file and line. `written` is the file
/// with its comments, line for line.
fn dropped(file: &str, text: &str, written: &str, methods: &BTreeSet<String>) -> Vec<String> {
    let code = blank_literals(&strip_comments_preserving_newlines(text));
    let marked = marked_lines(written);
    let mut problems = Vec::new();
    for method in methods {
        for (at, _) in code.match_indices(&format!("{method}(")) {
            // `store.stand(`, or `ServerStore::stand(&store, `: not `understand(`, nor `fn stand(`.
            if !code[..at].ends_with(['.', ':']) {
                continue;
            }
            let head = Head::of(&code, at);
            if head.on_self() {
                continue;
            }
            let Some(end) = thrown_away(&code, at + method.len(), &head) else { continue };
            let first = super::line_of(&code, head.start);
            if (first..=super::line_of(&code, end)).any(|line| marked.contains(&line)) {
                continue;
            }
            problems.push(format!("{file}:{}: `{method}` {MESSAGE}", super::line_of(&code, at)));
        }
    }
    problems
}

/// Where the statement of the call whose `(` is at `open` ends, if it throws the call's answer away.
fn thrown_away(code: &str, open: usize, head: &Head) -> Option<usize> {
    let mut at = past(code, open);
    let mut awaited = false;
    loop {
        at = skip_space(code, at);
        let rest = &code[at..];
        if rest.starts_with('?') {
            at += 1;
            continue;
        }
        let Some(link) = rest.strip_prefix('.') else { break };
        let link = link.trim_start();
        let name = &link[..link.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(link.len())];
        at = code.len() - link.len() + name.len();
        if name == "await" {
            awaited = true;
            continue;
        }
        if !awaited || !code[at..].starts_with('(') {
            return None;
        }
        let end = past(code, at);
        let given = code[at + 1..end].trim_start();
        match name {
            // What is left still holds the bool.
            "map_err" | "inspect_err" | "or_else" | "ok" | "unwrap" | "expect" | "unwrap_or"
            | "unwrap_or_else" | "unwrap_or_default" => {}
            // Whether the store could be asked, not whether it wrote.
            "err" | "is_ok" | "is_err" | "and" => return Some(end),
            "map" | "and_then" if given.starts_with("|_") || given.starts_with("drop)") => return Some(end),
            _ => return None,
        }
        at = end;
    }
    let rest = &code[at..];
    let thrown = awaited
        && match rest.chars().next() {
            Some(';') => head.bare() || head.unread() || head.bound().is_some_and(|name| idle(rest, name)),
            Some(')') => head.in_drop,
            Some('{') if head.flat.starts_with("match ") => matched_as_any(&rest[..past(rest, 0)]),
            Some('{') => head.unread() || empty_branch(rest),
            _ => head.unread(),
        };
    thrown.then_some(at)
}

/// What stands in its statement before a call.
struct Head {
    /// Where the statement starts in the code.
    start: usize,
    /// Its text on one line, with nothing in its brackets.
    flat: String,
    /// The same with what is in its brackets: a pattern has the name it binds there.
    whole: String,
    /// The call is what `drop(` is given.
    in_drop: bool,
}

impl Head {
    fn of(code: &str, at: usize) -> Self {
        let (mut start, mut in_drop, mut flat) = (0, false, String::new());
        // Brackets open to the right of here, and the `<` of a type apart: a comma between those ends no match arm.
        let (mut open, mut types) = (0usize, 0usize);
        for (i, c) in code[..at].char_indices().rev() {
            let before = &code[..i];
            if open == 0 {
                let generic = !before.trim_end_matches('>').ends_with([' ', '\n', '=', '-']);
                let ends = match c {
                    ';' | '{' | '}' => true,
                    ',' => types == 0,
                    '>' => before.ends_with('='),
                    '(' | '[' => {
                        in_drop = c == '(' && before.ends_with("drop");
                        true
                    }
                    _ => false,
                };
                if ends {
                    start = if in_drop { i - "drop".len() } else { i + 1 };
                    break;
                }
                match c {
                    '>' if generic => types += 1,
                    '<' if generic => types = types.saturating_sub(1),
                    _ => {}
                }
            }
            match c {
                ')' | ']' | '}' => open += 1,
                '(' | '[' | '{' => open = open.saturating_sub(1),
                _ if open == 0 => flat.insert(0, c),
                _ => {}
            }
        }
        let start = skip_space(code, start);
        let one_line = |text: &str| {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            line.replace(" .", ".")
        };
        Self { start, flat: one_line(&flat), whole: one_line(&code[start.min(at)..at]), in_drop }
    }

    /// `self.fail_over(`: the use case's own, of a port method's name. A port is a field of it.
    fn on_self(&self) -> bool {
        let before = self.whole.strip_suffix("self.").or_else(|| self.whole.strip_suffix("Self::"));
        before.is_some_and(|before| !before.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.'))
    }

    /// Nothing but what the method is called on: the statement is the call.
    fn bare(&self) -> bool {
        !self.in_drop && !self.flat.contains(' ')
    }

    /// The pattern of the `let` that takes the answer, if one does, without its type.
    fn pattern(&self) -> Option<&str> {
        let mut rest = self.whole.as_str();
        for word in ["else ", "if ", "while "] {
            rest = rest.strip_prefix(word).unwrap_or(rest);
        }
        let taken = rest.strip_prefix("let ").or_else(|| Some(rest.rsplit_once("&& let ")?.1))?;
        let pattern = taken.split_once(" =")?.0;
        Some(pattern.split_once(": ").map_or(pattern, |(pattern, _)| pattern))
    }

    /// Given to `_`, or to a pattern that names no bool: `_moved`, `Ok(_)`, `Err(error)`.
    fn unread(&self) -> bool {
        self.flat.starts_with("_ = ")
            || self.pattern().is_some_and(|pattern| {
                let mut words = pattern.split(|c: char| !c.is_alphanumeric() && c != '_');
                let names =
                    |word: &str| word.starts_with(char::is_lowercase) && word != "mut" && word != "ref";
                pattern.starts_with("Err(") || !words.any(names)
            })
    }

    /// The one name the answer is bound to.
    fn bound(&self) -> Option<&str> {
        let name = self.pattern()?.trim_start_matches("mut ");
        name.chars().all(|c| c.is_alphanumeric() || c == '_').then_some(name)
    }
}

/// Whether `rest` of the function reads `name` in an `if` that does nothing.
fn idle(rest: &str, name: &str) -> bool {
    let rest = &rest[..rest.find("fn ").unwrap_or(rest.len())];
    [format!("if {name} {{"), format!("if !{name} {{")].iter().any(|branch| {
        rest.match_indices(branch.as_str()).any(|(at, _)| empty_branch(&rest[at + branch.len() - 1..]))
    })
}

/// Whether the `{` that starts `rest` closes on nothing, with no `else`.
fn empty_branch(rest: &str) -> bool {
    let body = rest[1..].trim_start();
    body.strip_prefix('}').is_some_and(|after| !after.trim_start().starts_with("else"))
}

/// Whether the arms in `block` take any answer for the same.
fn matched_as_any(block: &str) -> bool {
    let (mut open, mut arms) = (0usize, String::new());
    for c in block.chars().filter(|c| !c.is_whitespace()) {
        open += usize::from(c == '{');
        if open == 1 {
            arms.push(c);
        }
        open -= usize::from(c == '}');
    }
    let any =
        arms.split("Ok(_").skip(1).any(|arm| arm.split_once(')').is_some_and(|(_, to)| to.starts_with("=>")));
    any && !arms.contains("Ok(true)") && !arms.contains("Ok(false)")
}

/// Past the bracket that closes the one at `open`.
fn past(code: &str, open: usize) -> usize {
    let mut depth = 0usize;
    for (at, c) in code[open..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return open + at + 1;
                }
            }
            _ => {}
        }
    }
    code.len()
}

fn skip_space(code: &str, at: usize) -> usize {
    code.len() - code[at..].trim_start().len()
}

/// The lines a marker speaks for: its own, and where it stands among comment lines, the first line of code under them.
fn marked_lines(written: &str) -> BTreeSet<usize> {
    let code = strip_comments_preserving_newlines(written);
    let mut lines = BTreeSet::new();
    let mut above = false;
    for (number, (line, code)) in written.lines().zip(code.lines()).enumerate() {
        // In a comment, not in a string, and with a reason.
        let reason = line.split_once(ALLOW).is_some_and(|(_, why)| !why.trim().is_empty());
        let marked = reason && !code.contains(ALLOW);
        let comment = line.trim_start().starts_with("//");
        if marked || (above && !comment) {
            lines.insert(number + 1);
        }
        above = comment && (above || marked);
    }
    lines
}

#[cfg(test)]
#[path = "conditional_write_dropped_tests.rs"]
mod tests;
