//! What a workflow's steps may lose or share without anyone seeing (decision 0215):
//!
//! - a command that fails in the middle of a pipe, or whose answer goes straight into a job's outputs, fails its step:
//!   every workflow runs its scripts with `bash -eo pipefail`, and no line that writes `$GITHUB_OUTPUT` or
//!   `$GITHUB_ENV` runs a command (`echo "site=$(...)"` writes `site=` when the command fails, and the leg it decides
//!   is skipped);
//! - a secret is handed to the step that uses it, never to a whole job, where every action and every dependency's build
//!   script can read it;
//! - what a release or a deploy is built from says Weft's release key, without which a control plane installs agents
//!   that take no release;
//! - what builds a deploy starts for exactly the changes CI starts for.

use super::super::{commands, indent, key_value, unquote};
use super::Job;
use super::supply::{PUBLIC, SHIPS, secrets_in};

/// The workflow that builds what deploy.yml ships, beside CI.
const DEPLOY_BUILD: &str = "deploy-build.yml";
/// The variable the agents' and the control plane's build reads Weft's release key from.
const RELEASE_KEY: &str = "WEFT_RELEASE_PUBLIC_KEY";

pub(super) fn problems(name: &str, text: &str, jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = shells(text);
    found.extend(loses_a_failure(text));
    found.extend(shares_a_secret(text, jobs));
    if SHIPS.contains(&name) {
        found.extend(jobs.iter().filter_map(built_without_the_key));
    }
    found
}

fn shells(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let shell =
        |line: &str| key_value(line.trim()).filter(|(key, _)| *key == "shell").map(|(_, v)| unquote(v));
    let default = lines
        .iter()
        .skip_while(|line| line.trim_end() != "defaults:")
        .skip(1)
        .take_while(|line| line.trim().is_empty() || indent(line) > 0)
        .find_map(|line| shell(line));
    let mut found = Vec::new();
    if default.as_deref() != Some("bash") {
        found.push((
            1,
            "the workflow's steps run with no `pipefail`, so a command that fails before the last of a pipe passes: \
             say `defaults: run: shell: bash` at its top (decision 0215)"
                .to_owned(),
        ));
    }
    found.extend((1..).zip(&lines).filter_map(|(at, line)| {
        let named = shell(line).filter(|named| named != "bash")?;
        Some((at, format!("`shell: {named}` runs a step with no `pipefail`: use `bash` (decision 0215)")))
    }));
    found
}

fn loses_a_failure(text: &str) -> Vec<(usize, String)> {
    (1..)
        .zip(text.lines())
        .filter(|(_, line)| {
            let line = line.trim();
            !line.starts_with('#')
                && (line.contains("GITHUB_OUTPUT") || line.contains("GITHUB_ENV"))
                && (line.contains("$(") || line.contains('`'))
        })
        .map(|(at, _)| {
            (
                at,
                "keeps the answer of a command that may have failed: the step goes on with nothing in its place. Put \
                 it in a variable on a line of its own first, `x=$(...)`, which fails the step (decision 0215)"
                    .to_owned(),
            )
        })
        .collect()
}

fn shares_a_secret(text: &str, jobs: &[Job]) -> Vec<(usize, String)> {
    let secret = |value: &str| secrets_in(value).any(|name| !PUBLIC.contains(&name));
    let why = "a secret in the environment of every step, each action's and each dependency's build script among \
               them: hand it to the step that uses it (decision 0215)";
    let mut found: Vec<(usize, String)> = (1..)
        .zip(text.lines())
        .take_while(|(_, line)| line.trim_end() != "jobs:")
        .filter(|(_, line)| !line.trim().starts_with('#') && secret(line))
        .map(|(at, _)| (at, why.to_owned()))
        .collect();
    for job in jobs {
        found.extend(
            job.env
                .iter()
                .filter(|(_, value)| secret(value))
                .map(|(key, _)| (job.line, format!("job `{}` puts `{key}`, {why}", job.name))),
        );
    }
    found
}

/// The step of a job that builds Weft's programs with no release key to build in.
fn built_without_the_key(job: &Job) -> Option<(usize, String)> {
    let has = |env: &[(String, String)]| env.iter().any(|(key, _)| key == RELEASE_KEY);
    let step = job.steps.iter().find(|step| {
        !has(&step.env)
            && step.run.as_deref().is_some_and(|run| {
                commands(run).iter().any(|words| {
                    let mut words = words.iter().skip_while(|word| word.contains('='));
                    words.next().is_some_and(|word| word == "cargo")
                        && words.next().is_some_and(|word| word == "build")
                })
            })
    })?;
    (!has(&job.env)).then(|| {
        (
            step.line,
            format!(
                "job `{}` builds what is shipped without {RELEASE_KEY}, so what it builds checks no release and \
                 installs agents that take none (decisions 0069 and 0215)",
                job.name
            ),
        )
    })
}

/// The changes a workflow starts for on a push: every line under `on: push:`.
fn pushes(text: &str) -> Vec<String> {
    let on: Vec<&str> = text
        .lines()
        .skip_while(|line| line.trim_end() != "on:")
        .skip(1)
        .take_while(|line| line.is_empty() || indent(line) > 0)
        .collect();
    on.iter()
        .skip_while(|line| line.trim_end() != "  push:")
        .skip(1)
        .take_while(|line| line.trim().is_empty() || indent(line) > 2)
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// Whether the build a deploy ships starts for exactly the pushes CI starts for, between the workflows as they are.
pub(crate) fn deploys_what_ci_passes(files: &[(String, String)]) -> Option<String> {
    let text = |name: &str| files.iter().find(|(file, _)| file == name).map(|(_, text)| text.as_str());
    let (build, ci) = (text(DEPLOY_BUILD)?, text(super::super::CI_YML)?);
    (pushes(build) != pushes(ci)).then(|| {
        format!(
            "{}/{DEPLOY_BUILD}: starts for other pushes than ci.yml does, so a commit CI passes would have no build \
             to deploy: give both the same `on: push:` (decision 0215)",
            super::super::DIR
        )
    })
}

#[cfg(test)]
#[path = "workflows_steps_tests.rs"]
mod tests;
