//! npm Trusted Publishing (OIDC) footguns: a job with `id-token: write` that runs `npm publish`
//! must not set `registry-url` / `cache` on setup-node, must not set `NODE_AUTH_TOKEN` /
//! `NPM_TOKEN`, and must not soft-pass publish (decision 0105).

use super::super::{commands, indent, key_value};
use super::{Job, JobStep, jobs};

fn is_setup_node(uses: &str) -> bool {
    let uses = uses.split('@').next().unwrap_or(uses);
    uses == "actions/setup-node" || uses.ends_with("/setup-node")
}

fn runs_npm_publish(step: &JobStep) -> bool {
    let Some(script) = &step.run else { return false };
    commands(script).into_iter().any(|words| {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let mut rest = words.iter().skip_while(|w| w.contains('=') && !w.starts_with('-'));
        matches!(rest.next().copied(), Some("npm")) && rest.next().copied() == Some("publish")
    })
}

fn soft_passes_npm_publish(script: &str) -> bool {
    script.lines().any(|line| {
        let line = line.trim();
        !line.starts_with('#')
            && line.contains("npm")
            && line.contains("publish")
            && (line.contains("|| true") || line.contains("||true"))
    })
}

fn forbidden_token_env(name: &str) -> bool {
    matches!(name, "NODE_AUTH_TOKEN" | "NPM_TOKEN")
}

fn token_problem(job: &str, key: &str) -> String {
    format!(
        "job `{job}`: must not set `{key}` on an OIDC npm publish job — Trusted Publishing \
         uses the Actions identity, not a long-lived token (decision 0105)"
    )
}

fn setup_node_problems(job: &str, step: &JobStep) -> Vec<(usize, String)> {
    let Some(uses) = &step.uses else { return Vec::new() };
    if !is_setup_node(uses) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (key, _) in &step.with {
        if key == "registry-url" {
            found.push((
                step.line,
                format!(
                    "job `{job}`: actions/setup-node must not set `registry-url:` on an OIDC npm \
                     publish job — it writes an empty `_authToken=${{NODE_AUTH_TOKEN}}` that \
                     breaks Trusted Publishing (ENEEDAUTH/E404; decision 0105)"
                ),
            ));
        }
        if key == "cache" {
            found.push((
                step.line,
                format!(
                    "job `{job}`: actions/setup-node must not set `cache:` on an OIDC npm publish \
                     job — a poisonable npm cache must not sit on publish (decision 0105)"
                ),
            ));
        }
    }
    found
}

fn publish_soft_problems(job: &str, step: &JobStep) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    if step.continue_on_error {
        found.push((
            step.line,
            format!(
                "job `{job}`: `npm publish` must not set `continue-on-error: true` — a Trusted \
                 Publishing failure must stay hard-red (decision 0105)"
            ),
        ));
    }
    if step.run.as_deref().is_some_and(soft_passes_npm_publish) {
        found.push((
            step.line,
            format!(
                "job `{job}`: `npm publish` must not be soft-passed with `|| true` — a Trusted \
                 Publishing failure must stay hard-red (decision 0105)"
            ),
        ));
    }
    found
}

fn publishes_with_oidc(job: &Job) -> bool {
    job.id_token_write && job.steps.iter().any(runs_npm_publish)
}

fn job_oidc_problems(job: &Job) -> Vec<(usize, String)> {
    if !publishes_with_oidc(job) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (key, _) in &job.env {
        if forbidden_token_env(key) {
            found.push((job.line, token_problem(&job.name, key)));
        }
    }
    for step in &job.steps {
        found.extend(setup_node_problems(&job.name, step));
        for (key, _) in &step.env {
            if forbidden_token_env(key) {
                found.push((step.line, token_problem(&job.name, key)));
            }
        }
        if runs_npm_publish(step) {
            found.extend(publish_soft_problems(&job.name, step));
        }
    }
    found
}

/// Indent-0 `env:` keys (before or after `jobs:`). Job/step `env:` is read elsewhere.
fn workflow_env_keys(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if line.trim() != "env:" || indent(line) != 0 {
            continue;
        }
        while let Some(next) = lines.get(at) {
            let trimmed = next.trim();
            // A column-0 `#` comment is still inside this block (valid YAML); only a real
            // top-level key ends it.
            if !trimmed.is_empty() && indent(next) == 0 && !trimmed.starts_with('#') {
                break;
            }
            at += 1;
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((key, _)) = key_value(trimmed) {
                out.push((at, key.to_owned()));
            }
        }
    }
    out
}

fn workflow_token_problems(text: &str, jobs: &[Job]) -> Vec<(usize, String)> {
    if !jobs.iter().any(publishes_with_oidc) {
        return Vec::new();
    }
    workflow_env_keys(text)
        .into_iter()
        .filter(|(_, key)| forbidden_token_env(key))
        .map(|(line, key)| {
            (
                line,
                format!(
                    "workflow `env:` must not set `{key}` when a job publishes with npm over OIDC — \
                     Trusted Publishing uses the Actions identity, not a long-lived token \
                     (decision 0105)"
                ),
            )
        })
        .collect()
}

/// Jobs that publish with npm over OIDC must not set registry-url/cache/token footguns (decision 0105).
pub(crate) fn npm_oidc_problems(text: &str) -> Vec<(usize, String)> {
    let jobs = jobs(text);
    let mut found: Vec<_> = jobs.iter().flat_map(job_oidc_problems).collect();
    found.extend(workflow_token_problems(text, &jobs));
    found
}
