//! Each crate asks for the parts of tokio its code uses. Cargo turns a dependency's features on for every crate one
//! command builds, so one a crate forgot works in every gate, all of which build the workspace, and the program does
//! not compile where it is built alone: as a release is, on the day it is needed.

use std::collections::BTreeMap;
use std::path::Path;

use super::{Code, line_of};
use crate::scan::strip_toml_comments;

/// What code says of tokio, and the feature that has it there.
const PARTS: [(&str, &str); 19] = [
    ("fs", "fs"),
    ("join!", "macros"),
    ("main", "macros"),
    ("select!", "macros"),
    ("try_join!", "macros"),
    ("net", "net"),
    ("process", "process"),
    ("runtime", "rt"),
    ("spawn", "rt"),
    ("task", "rt"),
    ("task_local!", "rt"),
    ("signal", "signal"),
    ("sync", "sync"),
    ("time", "time"),
    ("io::AsyncBufReadExt", "io-util"),
    ("io::AsyncReadExt", "io-util"),
    ("io::AsyncWriteExt", "io-util"),
    ("io::copy", "io-util"),
    ("io::copy_bidirectional", "io-util"),
];

pub(super) fn shape(root: &Path, code: &[Code]) -> Vec<String> {
    let manifest = |folder: &str| std::fs::read_to_string(root.join(folder).join("Cargo.toml")).ok();
    let shared = manifest("").and_then(|text| features(&text, "workspace.dependencies"));
    let shared = shared.unwrap_or_default();
    // Each crate's features, or none where only its tests have tokio: what of it is read here, only they build.
    let mut asked: BTreeMap<&str, Option<Vec<String>>> = BTreeMap::new();
    let mut problems: BTreeMap<(&str, &str), String> = BTreeMap::new();
    for (file, text) in code.iter().filter(|(file, _)| file.ends_with(".rs")) {
        let Some((folder, _)) = file.split_once("/src/") else { continue };
        let asked = asked.entry(folder).or_insert_with(|| {
            let own = features(&manifest(folder)?, "dependencies")?;
            Some(shared.iter().cloned().chain(own).collect())
        });
        for (feature, problem) in asked.iter().flat_map(|asked| unasked(file, text, asked, folder)) {
            problems.entry((folder, feature)).or_insert(problem);
        }
    }
    problems.into_values().collect()
}

/// The first use in `text` of each feature of tokio's that is not among those `asked` for.
fn unasked(file: &str, text: &str, asked: &[String], folder: &str) -> BTreeMap<&'static str, String> {
    let mut missing = BTreeMap::new();
    for (at, part) in used(text) {
        let Some((_, feature)) = PARTS.into_iter().find(|(name, _)| *name == part) else { continue };
        let has = |given: &String| {
            given == feature || given == "full" || (feature == "rt" && given == "rt-multi-thread")
        };
        if !asked.iter().any(has) {
            missing.entry(feature).or_insert_with(|| {
                format!(
                    "{file}:{}: tokio's `{part}` is there only with its feature `{feature}`, which \
                     {folder}/Cargo.toml does not ask for: another crate brings it today, and none may where this is \
                     built alone, as for a release",
                    line_of(text, at)
                )
            });
        }
    }
    missing
}

/// Where `text` names a part of tokio, and which, as `PARTS` names them: `tokio::sync::watch` and
/// `use tokio::{sync::watch, time}` alike.
fn used(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (at, said) in text.match_indices("tokio::") {
        if text.get(..at).is_some_and(|before| before.ends_with(is_of_a_name)) {
            continue;
        }
        let after = text.get(at + said.len()..).unwrap_or_default();
        found.extend(parts(after).into_iter().map(|part| (at, part)));
    }
    found
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// The parts named by a path that goes on as `path` after `tokio::`, each by its first name, or for `io`, which holds
/// some of its own whatever is asked for, by both of its first.
fn parts(path: &str) -> Vec<String> {
    each(path)
        .into_iter()
        .flat_map(|part| match part.strip_prefix("io::") {
            Some(inside) => each(inside).into_iter().map(|name| format!("io::{}", first(name))).collect(),
            None => vec![first(part)],
        })
        .collect()
}

/// The paths a group in braces lists, or the one path there is.
fn each(path: &str) -> Vec<&str> {
    let Some(group) = path.strip_prefix('{') else { return vec![path] };
    let (mut paths, mut from, mut depth) = (Vec::new(), 0, 0_usize);
    for (at, letter) in group.char_indices() {
        let ends = depth == 0 && matches!(letter, ',' | '}');
        if ends {
            paths.push(group.get(from..at).unwrap_or_default().trim());
            from = at + 1;
        }
        match letter {
            '}' if depth == 0 => break,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
    }
    paths
}

/// The first name of `path`, a macro's with its `!`.
fn first(path: &str) -> String {
    let name: String = path.chars().take_while(|letter| is_of_a_name(*letter)).collect();
    if path.get(name.len()..).is_some_and(|rest| rest.starts_with('!')) { format!("{name}!") } else { name }
}

/// The features `section` of a manifest asks of tokio; none where it does not have it.
fn features(manifest: &str, section: &str) -> Option<Vec<String>> {
    let mut within = false;
    let mut said = String::new();
    for line in strip_toml_comments(manifest).lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']'))
            && said.is_empty()
        {
            within = name == section;
        } else if within && (!said.is_empty() || line.starts_with("tokio ") || line.starts_with("tokio.")) {
            said.push_str(line);
            if said.matches('[').count() == said.matches(']').count() {
                break;
            }
        }
    }
    if said.is_empty() {
        return None;
    }
    let listed = said.split_once("features").and_then(|(_, rest)| rest.split_once('['));
    let listed = listed.and_then(|(_, rest)| rest.split_once(']')).map(|(listed, _)| listed);
    Some(listed.unwrap_or_default().split(',').map(|name| name.trim().trim_matches('"').to_owned()).collect())
}

#[cfg(test)]
#[path = "tokio_features_tests.rs"]
mod tests;
