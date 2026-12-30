//! An action of this repository (`.github/actions/<name>`) holds steps a workflow would else hold itself, so it is held
//! to what a workflow's steps are: actions named by their commit, checkouts that keep no token, scripts that lose no
//! failure, releases that come from a cache first, pnpm from `web/`, and no bash script started with `sh` (decision
//! 0215). What differs: a `run` in an action says its own `shell: bash`, as an action has no `defaults:`. And a
//! workflow, or another action, names only one that is there, where these rules read it.

use std::path::Path;

use super::super::{ACTIONS as DIR, base, problems as pnpm_problems, sh_scripts, unquote};
use super::downloads::{own_key, uncached};
use super::supply::{keeps_the_token, unpinned, uses};
use super::{JobStep, ends_yaml_block, parse_job_body, steps};
use crate::scan::strip_hash_comments;

/// The names GitHub looks for in an action's folder.
const FILES: [&str; 2] = ["action.yml", "action.yaml"];

/// What is wrong with the actions in `DIR`, and with what names one in them and in `workflows` (each a name and a text).
pub(crate) fn shape(root: &Path, workflows: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    let mut texts: Vec<(String, String)> = workflows
        .iter()
        .map(|(name, text)| (format!("{}/{name}", super::super::DIR), text.clone()))
        .collect();
    for file in files(root) {
        match std::fs::read_to_string(root.join(&file)) {
            Ok(text) => {
                found
                    .extend(problems(root, &text).into_iter().map(|(at, why)| format!("{file}:{at}: {why}")));
                texts.push((file, text));
            }
            Err(error) => found.push(format!("{file} cannot be read: {error}")),
        }
    }
    for (file, text) in &texts {
        found.extend(not_there(root, text).into_iter().map(|(at, why)| format!("{file}:{at}: {why}")));
    }
    found
}

/// The file of each action, by its path in the repository. A repository with none has no such folder.
fn files(root: &Path) -> Vec<String> {
    let folders = std::fs::read_dir(root.join(DIR)).into_iter().flatten().flatten();
    let mut files: Vec<String> = folders
        .map(|folder| folder.file_name().to_string_lossy().into_owned())
        .flat_map(|name| FILES.map(|file| format!("{DIR}/{name}/{file}")))
        .filter(|file| root.join(file).is_file())
        .collect();
    files.sort();
    files
}

fn problems(root: &Path, text: &str) -> Vec<(usize, String)> {
    let own = steps_of(text);
    if own.is_empty() {
        let why = "this action has no steps `cargo xtask check` can read, so nothing holds what it runs: write \
                   `using: composite` and its `steps:`, each step deeper than that line (decision 0215)";
        return vec![(1, why.to_owned())];
    }
    let mut found = unpinned(text);
    found.extend(own.iter().filter_map(keeps_the_token));
    found.extend(no_bash(text, &own));
    found.extend(uncached(text, &own, &[]));
    found.extend(steps::loses_a_failure(text));
    found.extend(steps::reads_no_step(text, &own));
    found.extend(pnpm_problems(text));
    found.extend(sh_scripts::problems(root, text));
    found.extend(base::problems(text));
    found
}

/// The steps under an action's `runs:`, which stand there as they do in a job.
pub(crate) fn steps_of(text: &str) -> Vec<JobStep> {
    let lines: Vec<&str> = text.lines().collect();
    let Some(at) = lines.iter().position(|line| line.trim_end() == "runs:") else { return Vec::new() };
    let body: Vec<&str> =
        lines.iter().skip(at + 1).take_while(|line| !ends_yaml_block(line, 0)).copied().collect();
    parse_job_body("runs".to_owned(), at + 1, &body).steps
}

fn no_bash(text: &str, own: &[JobStep]) -> Vec<(usize, String)> {
    let text = strip_hash_comments(text);
    let lines: Vec<&str> = text.lines().collect();
    own.iter()
        .filter(|step| step.run.is_some())
        .filter(|step| own_key(step, &lines, "shell").map(unquote).as_deref() != Some("bash"))
        .map(|step| {
            let why = "a `run` in an action has no shell but the one it names, and only `shell: bash` has `pipefail`: \
                       say that on this step (decision 0215)";
            (step.line, why.to_owned())
        })
        .collect()
}

/// Each `uses: ./...` that names no action of ours. A whole workflow of ours is read as one, and GitHub looks for it.
fn not_there(root: &Path, text: &str) -> Vec<(usize, String)> {
    let is_there = |action: &str| {
        action.strip_prefix("./.github/actions/").is_some_and(|name| {
            let name = name.trim_end_matches('/');
            !name.contains('/') && FILES.iter().any(|file| root.join(DIR).join(name).join(file).is_file())
        })
    };
    (1..)
        .zip(strip_hash_comments(text).lines())
        .filter_map(|(at, line)| Some((at, uses(line)?)))
        .filter(|(_, action)| action.starts_with("./") && !action.starts_with("./.github/workflows/"))
        .filter(|(_, action)| !is_there(action))
        .map(|(at, action)| {
            (at, format!("`uses: {action}` names no action there is: ours are `./{DIR}/<name>`, each with an action.yml"))
        })
        .collect()
}
