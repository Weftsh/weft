//! What tells people an app's address must not give the form from before decision 0195, `<project>.<domain>`, which
//! reaches no app: the installer's last words, the agent skill and the API's descriptions still did after the hosts
//! had a scope. `CHANGELOG.md`, `docs/decisions/` and `docs/e2e.md` record the past and are not read.

use std::path::{Path, PathBuf};

/// Read whole, folders within them too. Of `docs/`, only the Markdown files right in it.
const FOLDERS: [&str; 3] = ["crates/contracts/src", "install", "skills"];
const README: &str = "README.md";
const DOCS: &str = "docs";
/// Runs that were walked by hand, each with the addresses of its day.
const WALKED: &str = "e2e.md";
const PROJECT: &str = "<project>.";
const BRANCH: &str = "<branch>--";
/// The names a project has with no scope: inside its private networks (decision 0167), and on a person's own machine
/// under `weft dev` (decision 0033).
const WITHOUT_A_SCOPE: [&str; 2] = ["internal", "localhost"];

pub(super) fn shape(root: &Path) -> Vec<String> {
    let files = match files(root) {
        Ok(files) => files,
        Err(error) => return vec![format!("what tells people an app's address cannot be read: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let file = path.strip_prefix(root).unwrap_or(&path).display();
        let text = match std::fs::read(&path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) => {
                problems.push(format!("{file}: cannot read: {error}"));
                continue;
            }
        };
        for (number, line) in (1..).zip(text.lines()) {
            problems.extend(unscoped_in(line).into_iter().map(|address| {
                let scoped = address.replacen(PROJECT, "<project>-<scope>.", 1);
                format!("{file}:{number}: no app answers at `{address}`: write `{scoped}` (decision 0195)")
            }));
        }
    }
    problems
}

fn files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = vec![root.join(README)];
    for entry in std::fs::read_dir(root.join(DOCS))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "md") && !path.ends_with(WALKED) {
            files.push(path);
        }
    }
    let mut folders: Vec<PathBuf> = FOLDERS.iter().map(|folder| root.join(folder)).collect();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() { folders.push(path) } else { files.push(path) }
        }
    }
    files.sort();
    Ok(files)
}

/// Each address on a line that has the project and no scope, with its branch when it has one.
fn unscoped_in(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (at, _) in line.match_indices(PROJECT) {
        let (before, rest) = line.split_at(at);
        let domain = domain_length(&rest[PROJECT.len()..]);
        let name = &rest[PROJECT.len()..PROJECT.len() + domain];
        if domain == 0 || WITHOUT_A_SCOPE.contains(&name) {
            continue;
        }
        let start = if before.ends_with(BRANCH) { at - BRANCH.len() } else { at };
        found.push(&line[start..at + PROJECT.len() + domain]);
    }
    found
}

/// How much of `text`, right after `<project>.`, is a domain: names, shell variables and placeholders with dots between
/// them. A dot with none of those after it ends a sentence.
fn domain_length(text: &str) -> usize {
    let mut length = 0;
    loop {
        let label = label_length(&text[length..]);
        if label == 0 {
            return length.saturating_sub(1);
        }
        length += label;
        if !text[length..].starts_with('.') {
            return length;
        }
        length += 1;
    }
}

fn label_length(text: &str) -> usize {
    let closed = |mark: char| text.find(mark).map_or(0, |end| end + 1);
    if text.starts_with('<') {
        return closed('>');
    }
    if text.starts_with("${") {
        return closed('}');
    }
    let word = text.strip_prefix('$').unwrap_or(text);
    let end = word.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(word.len());
    if end == 0 { 0 } else { text.len() - word.len() + end }
}

#[cfg(test)]
#[path = "tool_hosts_docs_tests.rs"]
mod tests;
