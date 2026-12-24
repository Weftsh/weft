//! How `unnamed_files.rs` read a file at e75f9796, word for word but for each `pub(super)`: what #722 was blocked for, kept for the tests of
//! `hard_cases.rs`. A `mod` inside a string counted as one.

use crate::scan::strip_comments_preserving_newlines;

/// A `mod name;`, and what a `#[path]` above it says.
pub(super) struct Module {
    pub(super) name: String,
    pub(super) path: Option<String>,
}

/// Every module `text` names a file for. `cargo fmt` keeps a `mod` and each of its attributes on a line of its own.
pub(super) fn modules(text: &str) -> Vec<Module> {
    // Taking comments out of every file is most of what this check would take, and a `//` starts no `mod`.
    let stripped = text.contains("/*").then(|| strip_comments_preserving_newlines(text));
    let mut found = Vec::new();
    let mut path = None;
    for line in stripped.as_deref().unwrap_or(text).lines().map(str::trim) {
        if let Some(said) = line.strip_prefix("#[path = \"").and_then(|rest| rest.strip_suffix("\"]")) {
            path = Some(said.to_owned());
        } else if let Some(name) = module_name(line) {
            found.push(Module { name: name.to_owned(), path: path.take() });
        } else if !line.is_empty() && !line.starts_with("#[") && !line.starts_with("//") {
            path = None;
        }
    }
    found
}

/// `name` in `mod name;`, `pub mod name;` and `pub(crate) mod name;`.
fn module_name(line: &str) -> Option<&str> {
    let line = match line.strip_prefix("pub") {
        Some(rest) if rest.starts_with('(') => rest.split_once(')')?.1.trim_start(),
        Some(rest) => rest.trim_start(),
        None => line,
    };
    let (name, _) = line.strip_prefix("mod ")?.split_once(';')?;
    name.chars().all(|c| c.is_alphanumeric() || c == '_').then_some(name)
}
