//! Static gate: a script or a step names the repository's own files itself, and never as what holds only while a variable
//! is unset (`${NAME:-$root/specs/tla}`). One left set in a shell then puts another file in place of what a check is held
//! to, and the check passes on it (issues 1473 and 1492). What only a trial needs is an option, which cannot be left set.

use std::path::{Component, Path};

use regex_lite::Regex;

use crate::scan::strip_hash_comments;

/// Up to where the default of a variable of the environment begins.
const DEFAULT: &str = r"\$\{([A-Z_][A-Z0-9_]*):?[-=]";
/// A variable that is set, and to what.
const SET: &str =
    r#"(?:^|[\s;&|(])([A-Za-z_][A-Za-z0-9_]*)=((?:"[^"\n]*"|'[^'\n]*'|\$\([^()\n]*\)|[^\s;"'])*)"#;
/// What our scripts call the repository's folder.
const ROOTS: [&str; 7] = ["$root/", "${root}/", "$ROOT/", "${ROOT}/", "$here/", "${here}/", "./"];
/// What they call the folder they are in, without its quotes. `here` is either, by the script.
const OWN_FOLDER: [&str; 4] = ["$here/", "${here}/", "$(dirname $0)/", "$(dirname ${BASH_SOURCE[0]})/"];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let (Ok(default), Ok(set)) = (Regex::new(DEFAULT), Regex::new(SET)) else {
        return vec![
            "xtask/src/own_files_by_name.rs: one of its patterns is no regular expression".to_owned(),
        ];
    };
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| scanned(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        let code = strip_hash_comments(&text);
        for found in default.captures_iter(&code) {
            let (Some(whole), Some(name)) = (found.get(0), found.get(1)) else { continue };
            let before = code.get(..whole.start()).unwrap_or_default();
            let value = unquoted(up_to_its_brace(code.get(whole.end()..).unwrap_or_default()));
            let Some(path) = own(&value, file, files).or_else(|| {
                let variable = variable(&value)?;
                set.captures_iter(before)
                    .filter(|set| set.get(1).is_some_and(|name| name.as_str() == variable))
                    .find_map(|set| own(&unquoted(set.get(2)?.as_str()), file, files))
            }) else {
                continue;
            };
            let line = 1 + before.matches('\n').count();
            problems.push(format!(
                "{file}:{line}: `{}` left set in a shell puts another file in place of `{path}` for every run, and the \
                 check passes on it. Name the path itself, and take another one as an option (`--try <file>`)",
                name.as_str()
            ));
        }
    }
    problems
}

fn scanned(file: &str) -> bool {
    file.ends_with(".sh") || file.starts_with(".githooks/") || crate::workflows::holds_steps(file)
}

/// What stands before the brace that closes the one `text` begins in.
fn up_to_its_brace(text: &str) -> &str {
    let mut open = 1;
    let end = text.find(|c| {
        match c {
            '{' => open += 1,
            '}' => open -= 1,
            _ => {}
        }
        open == 0
    });
    end.and_then(|end| text.get(..end)).unwrap_or_default()
}

fn unquoted(value: &str) -> String {
    value.replace(['"', '\''], "")
}

/// The file or folder of the repository that `value` names in `script`, if it is one of `files` or holds one.
fn own(value: &str, script: &str, files: &[String]) -> Option<String> {
    let after = |folders: &[&str]| folders.iter().find_map(|folder| value.strip_prefix(folder));
    let from_root = after(&ROOTS).unwrap_or(value).trim_end_matches('/').to_owned();
    let from_script = after(&OWN_FOLDER).and_then(|path| beside(script, path));
    [Some(from_root), from_script].into_iter().flatten().find(|path| {
        let holds = |file: &String| {
            file.strip_prefix(path.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        !path.is_empty() && files.iter().any(holds)
    })
}

/// `path` from the folder of `script`, as one from the repository's folder; none where its `..` leads above that.
fn beside(script: &str, path: &str) -> Option<String> {
    let mut folders: Vec<&str> = script.split('/').collect();
    folders.pop();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => folders.push(name.to_str()?),
            Component::ParentDir => {
                folders.pop()?;
            }
            _ => {}
        }
    }
    Some(folders.join("/"))
}

/// The name in `$name` or `${name}`, where `value` is nothing else.
fn variable(value: &str) -> Option<&str> {
    let name = value.strip_prefix('$')?;
    let name = name.strip_prefix('{').and_then(|name| name.strip_suffix('}')).unwrap_or(name);
    name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_').then_some(name)
}

#[cfg(test)]
#[path = "own_files_by_name_tests.rs"]
mod tests;
