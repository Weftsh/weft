//! The rule pack's look inside macros. To ast-grep what a macro is given is bare tokens, so a rule on a call finds it in
//! `let said = saved(..)` and passes over it in `assert_eq!(saved(..), LOGGED)`: eight rules had each to learn that by
//! itself, and two pull requests were sent back for one that had not. So the Rust files are read a second time with
//! those macros written as the calls they look like, `assert_eq (saved(..), LOGGED)`, each letter where it stood.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use serde_json::Value;

use crate::Result;
use crate::team_sql::rust::code_only;
use crate::temp_folder::TempFolder;

/// The macros of the standard library and `futures` whose arguments are all expressions, by the last part of the name.
/// `select!` and `json!` take what is no expression, so what stands in them is not read.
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
/// Takes an expression, then a pattern, which is no expression and is left out.
const MATCHES: &str = "matches";

/// A folder with the pack and the Rust files that have such a macro, each opened.
#[derive(Debug)]
pub(super) struct Opened {
    folder: TempFolder,
    /// Where in each file its macros' arguments are.
    given: HashMap<String, Vec<Range<usize>>>,
}

impl Opened {
    pub(super) fn of(root: &Path, files: &[String], pack: &str) -> Result<Self> {
        let mut made = Self { folder: TempFolder::made("macros")?, given: HashMap::new() };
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

    /// What `ast-grep scan --json=stream` printed here of what a macro is given, a line for each. The rest of a file is
    /// told by the first reading.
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

/// `text` with the macros above written as calls, and where their arguments are. Nothing where none is given more than
/// names and words. No letter moves, and all but the macros stays: a rule may look for something in the rest of the file.
fn opened(text: &str) -> Option<(String, Vec<Range<usize>>)> {
    let code = code_only(text);
    let bytes = code.as_bytes();
    let mut out = text.as_bytes().to_vec();
    let (mut given, mut left_out) = (Vec::new(), 0..0);
    for (bang, _) in code.match_indices('!') {
        let name = name_before(&code, bang);
        let traced = TRACED.contains(&name);
        let known = traced || name == MATCHES || OF_EXPRESSIONS.contains(&name);
        if !known || left_out.contains(&bang) {
            continue;
        }
        let after = code.get(bang + 1..).unwrap_or_default();
        let open = bang + 1 + after.len() - after.trim_start().len();
        // `panic! { .. }` too is left as it is.
        if bytes.get(open) == Some(&b'{') {
            continue;
        }
        let Some((close, mut top)) = arguments(bytes, open) else { continue };
        let mut end = close;
        if name == MATCHES {
            let Some(comma) = first_comma(bytes, &top) else { continue };
            left_out = comma..close;
            top.retain(|at| *at < comma);
            end = comma;
        }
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
        if name == MATCHES {
            (end..close).filter(|at| bytes.get(*at) != Some(&b'\n')).for_each(|at| put(at, b' '));
        }
        put(bang, b' ');
        // Every place in no bracket of its own, but for the one that opens it: there is no other bracket.
        if top.len() + 1 < end - open {
            given.push(open..end);
        }
    }
    if given.is_empty() {
        return None;
    }
    Some((String::from_utf8(out).ok()?, given))
}

/// The word that ends where `at` stands.
fn name_before(code: &str, at: usize) -> &str {
    let before = code.get(..at).unwrap_or_default();
    let start = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_').len();
    before.get(start..).unwrap_or_default()
}

/// Where the bracket that opens at `open` closes, and every place between that is in no bracket of its own.
pub(super) fn arguments(code: &[u8], open: usize) -> Option<(usize, Vec<usize>)> {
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

/// The first comma of `top`, the places in no bracket, that ends an argument: one in `collect::<Map<_, _>>` does not.
fn first_comma(code: &[u8], top: &[usize]) -> Option<usize> {
    let mut depth = 0_usize;
    top.iter().copied().find(|at| {
        let before = code.get(..*at).unwrap_or_default();
        match code.get(*at) {
            Some(b'<') if depth > 0 || before.ends_with(b"::") => depth += 1,
            Some(b'>') if !before.ends_with(b"-") => depth = depth.saturating_sub(1),
            Some(b',') => return depth == 0,
            _ => {}
        }
        false
    })
}

/// Whether `tracing`'s `%` or `?` stands at `at`, before a value: after `=`, a comma or the bracket, and not after one.
fn is_mark(code: &[u8], at: usize) -> bool {
    let before = code.get(..at).unwrap_or_default().iter().rev().find(|letter| !letter.is_ascii_whitespace());
    matches!(code.get(at), Some(b'%' | b'?')) && matches!(before, Some(b'=' | b',' | b'('))
}

#[cfg(test)]
#[path = "rule_pack_macros_tests.rs"]
mod tests;
