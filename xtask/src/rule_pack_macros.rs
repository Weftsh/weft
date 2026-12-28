//! The rule pack's look inside macros. To ast-grep what a macro is given is bare tokens, so a rule on a call finds it in
//! `let said = saved(..)` and passes over it in `assert_eq!(saved(..), LOGGED)`: eight rules had each to learn that by
//! itself, and two pull requests were sent back for one that had not. So the Rust files are read a second time with
//! those macros written as the calls they look like, `assert_eq (saved(..), LOGGED)`, each letter where it stood.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Result;
use crate::team_sql::rust::code_only;

/// The macros of the standard library and `futures` whose arguments are all expressions, by the last part of the name.
/// `matches!`, `select!` and `json!` take what is no expression, so what stands in them is not read.
const OF_EXPRESSIONS: [&str; 24] = [
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "dbg",
    "eprint",
    "eprintln",
    "format",
    "format_args",
    "join",
    "panic",
    "print",
    "println",
    "todo",
    "try_join",
    "unimplemented",
    "unreachable",
    "vec",
    "write",
    "writeln",
    "anyhow",
    "bail",
];
/// `tracing`'s: expressions too, once `%` and `?` before a value and `target:` are gone.
const TRACED: [&str; 5] = ["error", "warn", "info", "debug", "trace"];

/// A folder with the pack and the Rust files that have such a macro, each opened: gone when dropped.
#[derive(Debug)]
pub(super) struct Opened {
    folder: PathBuf,
    /// Where in each file its macros' arguments are.
    given: HashMap<String, Vec<Range<usize>>>,
}

impl Opened {
    pub(super) fn of(root: &Path, files: &[String], pack: &str) -> Result<Self> {
        let folder = std::env::temp_dir().join(format!("weft-macros-{}", std::process::id()));
        let mut made = Self { folder, given: HashMap::new() };
        for file in files {
            let inside = file.starts_with(pack);
            if !inside && !file.ends_with(".rs") {
                continue;
            }
            // One that git lists and is gone from the tree holds nothing.
            let Ok(mut text) = std::fs::read_to_string(root.join(file)) else { continue };
            if !inside {
                let Some((opened, given)) = opened(&text) else { continue };
                text = opened;
                made.given.insert(file.clone(), given);
            }
            let path = made.folder.join(file);
            std::fs::create_dir_all(path.parent().unwrap_or(&made.folder))?;
            std::fs::write(path, text)?;
        }
        Ok(made)
    }

    pub(super) fn path(&self) -> &Path {
        &self.folder
    }

    /// What `ast-grep scan --json=stream` printed here of what a macro is given, a line for each. The rest of a file was
    /// read as it is, and here some of it is blank: a map looks as if nothing ever took from it.
    pub(super) fn found(&self, stream: &str) -> Result<Vec<String>> {
        let mut found = Vec::new();
        for line in stream.lines().filter(|line| !line.trim().is_empty()) {
            let hit: Value = serde_json::from_str(line)?;
            let place =
                |of: &str| hit.pointer(of).and_then(Value::as_u64).and_then(|at| usize::try_from(at).ok());
            let word = |of: &str| hit.get(of).and_then(Value::as_str);
            let (Some(file), Some(rule), Some(from), Some(to), Some(row)) = (
                word("file"),
                word("ruleId"),
                place("/range/byteOffset/start"),
                place("/range/byteOffset/end"),
                place("/range/start/line"),
            ) else {
                return Err(
                    format!("ast-grep found something and does not say what, or where: {line}").into()
                );
            };
            let given = self.given.get(file).into_iter().flatten();
            if given.clone().any(|macros| from < macros.end && macros.start < to) {
                let (said, code) = (word("message").unwrap_or_default(), word("text").unwrap_or_default());
                found.push(format!("{file}:{}: {rule}: {said}\n    {code}", row + 1));
            }
        }
        Ok(found)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // What is left in the temporary folder harms nothing.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// `text` with the macros above written as calls, and where their arguments are. Nothing where none is given more than
/// names and words. No letter moves, and a function without such a macro is blank: reading them all again took twice
/// the time.
fn opened(text: &str) -> Option<(String, Vec<Range<usize>>)> {
    let code = code_only(text);
    let bytes = code.as_bytes();
    let mut out = text.as_bytes().to_vec();
    let mut given = Vec::new();
    for (bang, _) in code.match_indices('!') {
        let name = name_before(&code, bang);
        let traced = TRACED.contains(&name);
        if !traced && !OF_EXPRESSIONS.contains(&name) {
            continue;
        }
        let after = code.get(bang + 1..).unwrap_or_default();
        let open = bang + 1 + after.len() - after.trim_start().len();
        // `panic! { .. }` too is left as it is.
        if bytes.get(open) == Some(&b'{') {
            continue;
        }
        let Some((close, top)) = arguments(bytes, open) else { continue };
        let mut put = |at: usize, letter: u8| {
            if let Some(there) = out.get_mut(at) {
                *there = letter;
            }
        };
        if bytes.get(open) == Some(&b'[') {
            // `vec![0; 4]` is no list of arguments.
            if top.iter().any(|at| bytes.get(*at) == Some(&b';')) {
                continue;
            }
            put(open, b'(');
            put(close, b')');
        }
        if traced {
            top.iter().filter(|at| is_mark(bytes, **at)).for_each(|at| put(*at, b' '));
            let words = code.get(open + 1..close).unwrap_or_default();
            if words.trim_start().starts_with("target:") {
                let from = open + 1 + words.len() - words.trim_start().len();
                (from..from + "target:".len()).for_each(|at| put(at, b' '));
            }
        }
        put(bang, b' ');
        // Every place in no bracket of its own, but for the one that opens it: there is no other bracket.
        if top.len() + 1 < close - open {
            given.push(open..close);
        }
    }
    if given.is_empty() {
        return None;
    }
    for body in bodies(&code) {
        if !given.iter().any(|macros| body.contains(&macros.start)) {
            let blank = out.get_mut(body).unwrap_or_default();
            blank.iter_mut().filter(|letter| **letter != b'\n').for_each(|letter| *letter = b' ');
        }
    }
    Some((String::from_utf8(out).ok()?, given))
}

/// What stands between the braces of each function of `code` that is in no other.
fn bodies(code: &str) -> Vec<Range<usize>> {
    let bytes = code.as_bytes();
    let (mut bodies, mut past) = (Vec::new(), 0);
    for (at, _) in code.match_indices("fn ") {
        if at < past || !name_before(code, at).is_empty() {
            continue;
        }
        let mut depth = 0_usize;
        for (at, letter) in bytes.iter().enumerate().skip(at) {
            match letter {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth = depth.saturating_sub(1),
                b';' if depth == 0 => break,
                b'{' if depth == 0 => {
                    if let Some((close, _)) = arguments(bytes, at) {
                        bodies.push(at + 1..close);
                        past = close;
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    bodies
}

/// The word that ends where `at` stands.
fn name_before(code: &str, at: usize) -> &str {
    let before = code.get(..at).unwrap_or_default();
    let start = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_').len();
    before.get(start..).unwrap_or_default()
}

/// Where the bracket that opens at `open` closes, and every place between that is in no bracket of its own.
fn arguments(code: &[u8], open: usize) -> Option<(usize, Vec<usize>)> {
    if !matches!(code.get(open), Some(b'(' | b'[' | b'{')) {
        return None;
    }
    let (mut depth, mut top) = (0_usize, Vec::new());
    for (at, letter) in code.iter().enumerate().skip(open) {
        match letter {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 1 => top.push(at),
            _ => {}
        }
        if depth == 0 {
            return Some((at, top));
        }
    }
    None
}

/// Whether `tracing`'s `%` or `?` stands at `at`, before a value: after `=`, a comma or the bracket, and not after one.
fn is_mark(code: &[u8], at: usize) -> bool {
    let before = code.get(..at).unwrap_or_default().iter().rev().find(|letter| !letter.is_ascii_whitespace());
    matches!(code.get(at), Some(b'%' | b'?')) && matches!(before, Some(b'=' | b',' | b'('))
}

#[cfg(test)]
#[path = "rule_pack_macros_tests.rs"]
mod tests;
