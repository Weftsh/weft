//! The bool answer of a store's conditional write (`Result<bool, _>`: true = written, false = refused) must not be
//! thrown away. `Result` is `#[must_use]`, but `?` unwraps it to a plain `bool` that Rust lets you drop: a step then
//! acts as if the write happened (PR #1484 / #1459, `moving.rs` / `WhoDrains.tla` claim NoneAdrift). Match on the
//! answer: act on a refusal — look again, say so, or give it back — as `moving_drain` does after that fix.
//!
//! Method names come from `crates/ports`: every trait method whose only `Result` answer is `Result<bool, …>`. Names that
//! also answer `Result<(), _>` or another type under the same name are left out (they collide with ordinary writes). A
//! new conditional write on a port is covered when its answer is bool alone. Shipping code scanned: `crates/application`
//! (where ports are called). The control plane goes through application use cases that already match on the bool.
//!
//! A binding named `_…` (rustc does not warn) or an empty / comment-only `if` on the answer is the same discard: use a
//! real branch, or mark a deliberate drop with `// conditional-write-dropped: <reason>`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::Code;
use crate::scan::{blank_literals, strip_comments_preserving_newlines};

const PORTS: &str = "crates/ports/src/";
const APPLICATION: &str = "crates/application/src/";
/// On the call's line (trailing) or the line before: why the bool may be dropped. Prefer a match; this is for the rare
/// case a discard is deliberate. Same-line survives `without_comment_lines` (which blanks comment-only lines).
const ALLOW: &str = "conditional-write-dropped:";

const MESSAGE: &str = "drops the bool answer of a conditional write: match on it — act on a refusal (look again, \
                       say so, or give it back), as `moving_drain` does after #1484";

pub(super) fn shape(root: &Path, files: &[String], code: &[Code]) -> Vec<String> {
    let methods = methods_of(root, files);
    if methods.is_empty() {
        return vec![format!("{PORTS}: no trait method answering Result<bool, _> was found")];
    }
    let shipping = code.iter().filter(|(file, _)| ships(file));
    shipping.flat_map(|(file, text)| dropped(file, text, &methods)).collect()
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

/// Each discarded call of a conditional-write method in `text`, with its file and line.
fn dropped(file: &str, text: &str, methods: &BTreeSet<String>) -> Vec<String> {
    let code = blank_literals(&strip_comments_preserving_newlines(text));
    let allows = allowed_lines(text);
    let mut problems = Vec::new();
    for method in methods {
        let needle = format!(".{method}(");
        let mut from = 0;
        while let Some(at) = code[from..].find(&needle) {
            let at = from + at;
            from = at + 1;
            let Some(kind) = discard_of(&code, at, &needle) else { continue };
            let line = super::line_of(&code, at);
            if allows.contains(&line) {
                continue;
            }
            let _ = kind;
            problems.push(format!("{file}:{line}: `{method}` {MESSAGE}"));
        }
    }
    problems
}

/// How the call at `at` (on `.{method}(`) throws its bool away, if it does.
fn discard_of(code: &str, at: usize, needle: &str) -> Option<&'static str> {
    let call_open = at + needle.len() - 1;
    let after = after_call(&code[call_open..]);
    let after_at = call_open + (code[call_open..].len() - after.len());
    let rest = after.trim_start();
    let rest = rest.strip_prefix('.')?.trim_start();
    let rest = rest.strip_prefix("await")?.trim_start();
    if drop_call(code, at) {
        // `drop(x.await)` or `drop(x.await?)`: the next mark is the `drop(`'s closing `)`.
        let rest = rest.strip_prefix('?').unwrap_or(rest).trim_start();
        return rest.starts_with(')').then_some("drop");
    }
    if let Some(after_ok) = rest.strip_prefix(".ok()") {
        return after_ok.trim_start().starts_with(';').then_some("ok");
    }
    let rest = rest.strip_prefix('?').unwrap_or(rest).trim_start();
    let head = statement_head(code, at);

    // `if call.await? { … }` / `while call.await? { … }`: the body must do something.
    if rest.starts_with('{') && if_or_while(&flat(head)) {
        return empty_block(rest).then_some("empty_if");
    }
    if !rest.starts_with(';') {
        return None;
    }

    if underscore_binding(&flat(head)) {
        return Some("let_");
    }
    if let Some(name) = plain_binding(&flat(head)) {
        // `let ok = call.await?; if !ok { /* comment */ }` pretends to handle the refusal.
        let after_semi = after_semicolon(code, after_at);
        if follows_with_empty_if(after_semi, &name) {
            return Some("empty_if");
        }
        return None;
    }
    if uses_answer(&flat(head)) {
        return None;
    }
    Some("stmt")
}

fn drop_call(code: &str, at: usize) -> bool {
    // `drop(self.store.stand(..).await)`: the head reaches from the previous statement to the `.stand`.
    let head = flat(statement_head(code, at));
    head.starts_with("drop(") || head.starts_with("drop (")
}

/// What stands between the previous statement end and the call at `at`.
fn statement_head(code: &str, at: usize) -> &str {
    let before = &code[..at];
    let ends = [before.rfind(';'), before.rfind('{'), before.rfind('}')];
    let start = ends.into_iter().flatten().max().map_or(0, |i| i + 1);
    before[start..].trim()
}

fn flat(head: &str) -> String {
    head.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `let _ =`, `let _moved =`, `let mut _moved =` — rustc does not warn on `_`-prefixed names.
fn underscore_binding(flat: &str) -> bool {
    let rest = flat.strip_prefix("let ").map(|r| r.strip_prefix("mut ").unwrap_or(r));
    rest.is_some_and(|r| r.starts_with('_'))
}

/// The name in `let name =` / `let mut name =`, when it is not `_…`.
fn plain_binding(flat: &str) -> Option<String> {
    let rest = flat.strip_prefix("let ")?;
    let rest = rest.strip_prefix("mut ").unwrap_or(rest);
    if rest.starts_with('_') {
        return None;
    }
    let name_len = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
    let name = &rest[..name_len];
    (!name.is_empty() && rest[name_len..].trim_start().starts_with('=')).then(|| name.to_owned())
}

/// Whether `head` already uses the call's answer (bound, branched on, returned, or combined).
fn uses_answer(flat: &str) -> bool {
    if flat.starts_with("let ") {
        // Underscore bindings are discards; plain bindings are checked for an empty-if follow-up separately.
        return !underscore_binding(flat);
    }
    for word in ["if ", "while ", "match ", "return "] {
        if flat.contains(word) || flat.starts_with(word.trim()) {
            return true;
        }
    }
    flat.contains("&&")
        || flat.contains("||")
        || flat.contains("|=")
        || flat.contains("&=")
        || flat.ends_with('=')
        || flat.contains(" = ")
        || flat.ends_with('!')
}

fn if_or_while(flat: &str) -> bool {
    flat.starts_with("if ") || flat.starts_with("while ") || flat.contains(" if ") || flat.contains(" while ")
}

/// Text after the first `;` that follows `from` in `code`.
fn after_semicolon(code: &str, from: usize) -> &str {
    let rest = &code[from..];
    let at = rest.find(';').map(|i| i + 1).unwrap_or(rest.len());
    &rest[at..]
}

/// Whether `after` begins with `if name` / `if !name` whose body is empty (comments already stripped from `code`).
fn follows_with_empty_if(after: &str, name: &str) -> bool {
    let Some(rest) = after.trim_start().strip_prefix("if ") else { return false };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('!').unwrap_or(rest).trim_start();
    if !rest.starts_with(name) {
        return false;
    }
    let after_name = &rest[name.len()..];
    if after_name.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return false;
    }
    let body = after_name.trim_start();
    body.starts_with('{') && empty_block(body)
}

/// Whether `{ … }` holds no statement (whitespace only; comments are already blanked in `code`).
fn empty_block(block: &str) -> bool {
    let Some(rest) = block.strip_prefix('{') else { return false };
    let mut open = 1usize;
    for (at, c) in rest.char_indices() {
        match c {
            '{' => open += 1,
            '}' => {
                open -= 1;
                if open == 0 {
                    return rest[..at].chars().all(char::is_whitespace);
                }
            }
            _ => {}
        }
    }
    false
}

/// The byte after the `)` that closes the call whose `(` starts `rest`.
fn after_call(rest: &str) -> &str {
    let mut open = 0usize;
    for (at, c) in rest.char_indices() {
        match c {
            '(' => open += 1,
            ')' => {
                open -= 1;
                if open == 0 {
                    return &rest[at + 1..];
                }
            }
            _ => {}
        }
    }
    rest
}

/// Lines allowed to drop: a trailing `// conditional-write-dropped: …` on the call, or that comment on the line above.
fn allowed_lines(text: &str) -> BTreeSet<usize> {
    let mut lines = BTreeSet::new();
    for (number, line) in text.lines().enumerate() {
        let n = number + 1;
        if !line.contains(ALLOW) {
            continue;
        }
        if line.trim_start().starts_with("//") {
            lines.insert(n + 1);
        } else {
            lines.insert(n);
        }
    }
    lines
}

#[cfg(test)]
#[path = "conditional_write_dropped_tests.rs"]
mod tests;
