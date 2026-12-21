//! npm Trusted Publishing (OIDC) footguns: a job with `id-token: write` that runs `npm publish`
//! must not set `registry-url` / `cache` on setup-node, must not set `NODE_AUTH_TOKEN` /
//! `NPM_TOKEN`, and must not soft-pass publish (decision 0105).

use super::super::commands;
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

fn job_oidc_problems(job: &Job) -> Vec<(usize, String)> {
    if !job.id_token_write || !job.steps.iter().any(runs_npm_publish) {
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

/// Jobs that publish with npm over OIDC must not set registry-url/cache/token footguns (decision 0105).
pub(crate) fn npm_oidc_problems(text: &str) -> Vec<(usize, String)> {
    jobs(text).iter().flat_map(job_oidc_problems).collect()
}
