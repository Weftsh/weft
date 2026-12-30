//! Static gate: every `.rs` file under a crate's `src` is named by a `mod`. Rust ignores one that is not without a word,
//! so its tests never run and nobody is told: four tests of promotion codes at checkout had never run (#700). The tests
//! in other languages are held to what runs them beside it (`test_files.rs`).

use std::collections::HashSet;
use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let sources: Vec<(&str, String)> = files
        .iter()
        .filter(|file| file.ends_with(".rs") && file.contains("/src/"))
        .filter_map(|file| Some((file.as_str(), std::fs::read_to_string(root.join(file)).ok()?)))
        .collect();
    let mut problems = crate::test_files::shape(root, files);
    problems.extend(unnamed(&sources).into_iter().map(|file| {
        format!(
            "{file}: no `mod` names this file, so Rust never compiles it and its tests never run: name it in the module \
             it belongs to, or delete it"
        )
    }));
    problems
}

/// The files of `sources`, each with its text, that no `mod` in another of them names.
fn unnamed<'a>(sources: &[(&'a str, String)]) -> Vec<&'a str> {
    let there: HashSet<&str> = sources.iter().map(|(file, _)| *file).collect();
    let named: HashSet<String> = sources
        .iter()
        .flat_map(|(file, text)| {
            let there = &there;
            modules(text).into_iter().filter_map(move |module| {
                module.places(file).into_iter().find(|place| there.contains(place.as_str()))
            })
        })
        .collect();
    sources
        .iter()
        .map(|(file, _)| *file)
        .filter(|file| !named.contains(*file) && !found_without_a_mod(file))
        .collect()
}

/// Cargo finds a crate's root and those of its binaries itself (`src/bin/<name>.rs` and `src/bin/<name>/main.rs`), and
/// `xtask/build.rs` names each check in `xtask/src/security/`.
fn found_without_a_mod(file: &str) -> bool {
    file.ends_with("/src/lib.rs")
        || file.ends_with("/src/main.rs")
        || file.split_once("/src/bin/").is_some_and(|(_, below)| match below.split_once('/') {
            Some((_, inside)) => inside == "main.rs",
            None => true,
        })
        || (file.starts_with("xtask/src/security/") && !file.ends_with("_tests.rs"))
}

/// A `mod name;`, and what a `#[path]` above it says.
pub(crate) struct Module {
    pub(crate) name: String,
    pub(crate) path: Option<String>,
    /// The line it is on, counted from nought.
    pub(crate) line: usize,
    /// It stands in a `mod tests { .. }`, whose name is a folder on the way to its file.
    pub(crate) inline: bool,
}

impl Module {
    /// Where its file may be when `file` names it, the likelier first. A file that a `#[path]` names itself looks for
    /// its modules beside it, any other but a root in the folder of its own name: which of the two it is, is not known
    /// here.
    fn places(&self, file: &str) -> Vec<String> {
        let (dir, own) = file.rsplit_once('/').unwrap_or(("", file));
        if let Some(path) = &self.path {
            return vec![joined(dir, path)];
        }
        let own = own.trim_end_matches(".rs");
        let name = &self.name;
        [
            format!("{own}/{name}.rs"),
            format!("{own}/{name}/mod.rs"),
            format!("{name}.rs"),
            format!("{name}/mod.rs"),
        ]
        .iter()
        .map(|place| joined(dir, place))
        .collect()
    }
}

/// Every module `text` names a file for. `cargo fmt` keeps a `mod` and each of its attributes on a line of its own.
pub(crate) fn modules(text: &str) -> Vec<Module> {
    let mut found = Vec::new();
    // Reading comments out of every file is most of what this check would take, and most files name no module.
    if !text.lines().any(|line| line.contains("mod ") && line.contains(';')) {
        return found;
    }
    let said = strip_comments_preserving_newlines(text);
    // What a string holds names nothing, but for the path of an attribute that is code itself.
    let code = blank_literals(&said);
    let mut path = None;
    for (at, (whole, said)) in code.lines().zip(said.lines().map(str::trim)).enumerate() {
        let line = whole.trim();
        if line.starts_with("#[path = ") {
            path = said.split('"').nth(1).map(str::to_owned);
        } else if let Some(name) = module_name(line) {
            let inline = whole.starts_with(char::is_whitespace);
            found.push(Module { name: name.to_owned(), path: path.take(), line: at, inline });
        } else if !line.is_empty() && !line.starts_with("#[") {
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

/// `path` as seen from `dir`, with each `..` in it followed.
fn joined(dir: &str, path: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').collect();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
#[path = "unnamed_files_tests.rs"]
mod tests;
