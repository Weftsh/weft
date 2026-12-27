//! A release is held to what was walked by git's ids of all but the paths `tools/walk/walked.sh` names as never shipping
//! (decision 0237). While it listed what ships instead, two files compiled into the programs were not on the list, so a
//! change to one of them alone, such as to which `platform.json` a deploy refuses, passed as walked.

use std::path::Path;

const LIST: &str = "tools/walk/walked.sh";

pub(super) fn shape(root: &Path, code: &[super::Code]) -> Vec<String> {
    let Ok(script) = std::fs::read_to_string(root.join(LIST)) else {
        return vec![format!("{LIST} cannot be read")];
    };
    problems(&script, code)
}

fn problems(script: &str, code: &[super::Code]) -> Vec<String> {
    let list = script.lines().find_map(|line| line.strip_prefix("never=\"")?.strip_suffix('"'));
    let Some(list) = list else { return vec![format!("{LIST} has no line `never=\"...\"`")] };
    let left_out = |path: &str| {
        let at_root = path.split('/').next().unwrap_or_default();
        list.split_whitespace()
            .any(|name| name.strip_prefix('*').map_or(name == at_root, |end| at_root.ends_with(end)))
    };
    // A model is compiled into the tests that hold the code to it, which are not all named as tests.
    let shipping = code.iter().filter(|(file, _)| !file.ends_with("_conformance.rs"));
    let compiled_in = shipping.flat_map(|(file, text)| {
        let at = move |at| format!("{file}:{}", super::line_of(text, at));
        included(file, text).into_iter().map(move |(place, path)| (at(place), path))
    });
    let unasked = compiled_in.filter(|(_, path)| left_out(path)).map(|(at, path)| {
        format!("{at}: compiles in {path}, which `never` in {LIST} says never ships: a release would not ask whether it was walked")
    });
    unasked.collect()
}

/// Each file `text` compiles in, from the repo's root, after the byte of `text` it says so at. One that a comment or a
/// string names counts too.
pub(crate) fn included(file: &str, text: &str) -> Vec<(usize, String)> {
    let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
    let of_crate = file.split_once("/src/").map_or(folder, |(of_crate, _)| of_crate);
    let mut found = Vec::new();
    for name in ["include_str!(", "include_bytes!(", "include!("] {
        for (at, _) in text.match_indices(name) {
            let argument = text.get(at + name.len()..).unwrap_or_default().trim_start();
            let built = argument.starts_with("concat!(");
            let argument = argument.split(if built { "))" } else { ")" }).next().unwrap_or_default();
            // What a build writes is made from what is in the crate.
            if argument.contains("\"OUT_DIR\"") {
                continue;
            }
            let from = if argument.contains("\"CARGO_MANIFEST_DIR\"") { of_crate } else { folder };
            let said = argument.split('"').skip(1).step_by(2).filter(|part| *part != "CARGO_MANIFEST_DIR");
            found.push((at, joined(from, &said.collect::<String>())));
        }
    }
    found
}

fn joined(from: &str, path: &str) -> String {
    let mut parts: Vec<&str> = from.split('/').collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
#[path = "shipped_and_walked_tests.rs"]
mod tests;
