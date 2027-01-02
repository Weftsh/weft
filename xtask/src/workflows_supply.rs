//! What a workflow may run, and with whose keys (decision 0215). What the release signs runs as root on every
//! server and what deploy.yml ships holds every team's secrets, so:
//!
//! - every action is named by the commit it was read at, never by a tag its owner (or whoever takes their account)
//!   can move, with the version beside it for a person;
//! - no checkout leaves the job's token in `.git/config`, where every later step can read it;
//! - a workflow's own permissions read, and the few jobs that may change something are named in `WRITES`;
//! - nothing runs a pull request's code with this repository's word (`pull_request_target`);
//! - what is shipped (`SHIPS`) is built from no cache, which any job on main can write (it is built beside what checks
//!   it, so that costs nobody a wait), and with no action of ours, whose steps these rules would not see;
//! - in those workflows, a job that holds a key runs only GitHub's own actions and no command that runs what a
//!   dependency brought, and reads it from an environment, whose settings say which branch may use it.

use super::super::{commands, ends_yaml_block, indent, key_value, unquote};
use super::{Job, JobStep, jobs, steps};
use crate::scan::strip_hash_comments;

/// The workflows whose output runs somewhere: on every server, as the hosted control plane, or in every cloud session
/// that works on Weft.
pub(super) const SHIPS: &[&str] = &["release.yml", "deploy-build.yml", "deploy.yml", "warm.yml"];

/// Every permission to change something, by workflow and job. One more is a decision, not a line.
const WRITES: &[(&str, &str, &str)] = &[
    ("release.yml", "publish", "contents"),
    ("release.yml", "publish", "id-token"),
    ("release.yml", "publish", "attestations"),
    // Adds the Apple Silicon CLI, with signed sums of its own, to the Linux release (decision 0216).
    ("release.yml", "publish-macos", "contents"),
    ("release.yml", "publish-macos", "id-token"),
    ("release.yml", "publish-macos", "attestations"),
    // Says in an issue that a release has no Mac build, and closes it once it has. It checks nothing out (decision 0216).
    ("release.yml", "mac-report", "issues"),
    ("release.yml", "npm", "id-token"),
    // Starts the heavy suites at night, and says in an issue which failed. Neither job checks code out or runs any of
    // it (decision 0243).
    ("nightly.yml", "start", "actions"),
    ("heavy.yml", "report", "issues"),
    // Says in an issue that main failed on a Mac. It runs on main alone, and checks no code out (issue 1009).
    ("mac.yml", "mac-report", "issues"),
    // Starts the next run when no Mac took one of main, and says in an issue when six had none. It runs on main alone, one
    // script of main, and nothing that was compiled (decision 1011).
    ("mac.yml", "mac-again", "actions"),
    ("mac.yml", "mac-again", "issues"),
    // Puts a label on again whose agent did not start, and says in an issue when that does not help. It runs one script
    // of main, over what GitHub's API answers, and no pull request's code (decision 0255).
    ("factory-restarts.yml", "again", "issues"),
    ("factory-restarts.yml", "again", "pull-requests"),
    // Asks again for the CI run and the deploy that main's newest commit lost, and runs a red one's failed jobs again, once. It
    // runs one script of main, and nothing of the run that started it (decisions 0267 and 2195).
    ("main-again.yml", "again", "actions"),
    // Ends the runs that an older push of a pull request left. It runs one script of main, and nothing of the run that
    // started it (decision 2184).
    ("older-runs.yml", "end", "actions"),
    // Puts main's compiled dependencies up in a release of their own, attested. It runs one script of main, which names
    // no other release, and nothing of a dependency (decision 0253).
    ("warm.yml", "publish", "contents"),
    ("warm.yml", "publish", "id-token"),
    ("warm.yml", "publish", "attestations"),
];

/// Secrets by name only: the marketing site carries each of these in every page — a key its visitors'
/// browsers are given, and the X pixel's ID, which is a public name by design (decision 2578).
pub(super) const PUBLIC: &[&str] = &["WEFT_POSTHOG_KEY", "WEFT_X_PIXEL_ID"];

/// Programs that run what a dependency brought: its build script, its install script, its macros.
const RUNS_DEPENDENCIES: &[&str] =
    &["bunx", "bun", "cargo", "corepack", "go", "make", "npx", "pip", "pip3", "pnpm", "rustup", "uv", "yarn"];

/// The problems in the workflow `name`, each with its line.
pub(super) fn problems(name: &str, text: &str) -> Vec<(usize, String)> {
    let jobs = jobs(text);
    let mut found = unpinned(text);
    if SHIPS.contains(&name) {
        found.extend(uses_ours(text));
    }
    found.extend(steps::problems(name, text, &jobs));
    found.extend(triggers(text));
    found.extend(top_permissions(text));
    for job in &jobs {
        found.extend(job.steps.iter().filter_map(keeps_the_token));
        found.extend(writes(name, job));
        if SHIPS.contains(&name) {
            found.extend(job.steps.iter().filter_map(reads_a_cache));
            found.extend(holds_a_key(job));
        }
    }
    found
}

/// The value of a line's `uses:`, whether or not the line starts the step.
pub(super) fn uses(line: &str) -> Option<&str> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    line.strip_prefix("- ").unwrap_or(line).trim_start().strip_prefix("uses:").map(str::trim)
}

/// Whether an action is named by a whole commit, with the version it is beside it: `owner/repo@<40 hex> # v1.2.3`.
fn is_pinned(action: &str) -> bool {
    let Some((name, version)) = action.split_once(" # ") else { return false };
    let Some((_, commit)) = name.trim().split_once('@') else { return false };
    let numbers = version.trim().strip_prefix('v').unwrap_or_default();
    commit.len() == 40
        && commit.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && numbers.split('.').count() == 3
        && numbers.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

pub(super) fn unpinned(text: &str) -> Vec<(usize, String)> {
    (1..)
        .zip(text.lines())
        .filter_map(|(at, line)| Some((at, uses(line)?)))
        .filter(|(_, action)| !action.starts_with("./") && !is_pinned(action))
        .map(|(at, action)| {
            (
                at,
                format!(
                    "`uses: {action}` names an action by something its owner can move: name the commit, with its \
                     version beside it (`tools/pin-actions.sh {action}` prints the line; decision 0215)"
                ),
            )
        })
        .collect()
}

/// The steps of an action of ours, or of a workflow another one calls, are not among those the rules for `SHIPS` read.
fn uses_ours(text: &str) -> Vec<(usize, String)> {
    (1..)
        .zip(text.lines())
        .filter_map(|(at, line)| Some((at, uses(line)?)))
        .filter(|(_, action)| action.starts_with("./"))
        .map(|(at, action)| {
            (
                at,
                format!(
                    "`uses: {action}` hides steps from the rules for what is shipped (no cache, no key beside a \
                     dependency): write them in this workflow (decision 0215)"
                ),
            )
        })
        .collect()
}

fn triggers(text: &str) -> Vec<(usize, String)> {
    (1..)
        .zip(strip_hash_comments(text).lines())
        .filter(|(_, line)| {
            line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|word| word == "pull_request_target")
        })
        .map(|(at, _)| {
            (
                at,
                "`pull_request_target` runs with this repository's secrets and may run a stranger's code: use \
                 `pull_request` (decision 0215)"
                    .to_owned(),
            )
        })
        .collect()
}

/// The permissions under a `permissions:` line at `depth` columns: its line, then each `name: level` below it, or
/// the one word beside it (`write-all`).
fn granted(lines: &[&str], depth: usize) -> Option<(usize, Vec<(String, String)>)> {
    let at = lines.iter().position(|line| {
        indent(line) == depth && key_value(line.trim()).is_some_and(|(key, _)| key == "permissions")
    })?;
    let plain = |text: &str| unquote(strip_hash_comments(text).trim());
    let beside = key_value(lines.get(at)?.trim()).map(|(_, value)| plain(value)).unwrap_or_default();
    if !beside.is_empty() && beside != "{}" {
        return Some((at, vec![(String::new(), beside)]));
    }
    let below = lines
        .iter()
        .skip(at + 1)
        .take_while(|line| !ends_yaml_block(line, depth))
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| key_value(line).map(|(key, value)| (key.to_owned(), plain(value))))
        .collect();
    Some((at, below))
}

fn top_permissions(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let Some((at, granted)) = granted(&lines, 0) else {
        return vec![(
            1,
            "the workflow does not say its `permissions:`, so its jobs get the repository's default: name what it \
             reads, `contents: read` (decision 0215)"
                .to_owned(),
        )];
    };
    granted
        .into_iter()
        .filter(|(_, level)| level != "read" && level != "none")
        .map(|(what, level)| {
            (
                at + 1,
                format!(
                    "the whole workflow may `{what}: {level}`: grant it to the one job that needs it, and name that \
                     job in WRITES (xtask/src/workflows_supply.rs; decision 0215)"
                ),
            )
        })
        .collect()
}

/// What a job's own `permissions:` grant it: each name and its level, or the one word beside it under no name.
pub(super) fn job_grants(job: &Job) -> Vec<(String, String)> {
    let lines: Vec<&str> = job.body.lines().collect();
    // A comment may stand anywhere, its first column too.
    let said = |line: &&&str| !line.trim().is_empty() && !line.trim().starts_with('#');
    let depth = lines.iter().filter(said).map(|line| indent(line)).min();
    depth.and_then(|depth| granted(&lines, depth)).unwrap_or_default().1
}

/// What a job may change, by its own `permissions:`.
fn job_writes(job: &Job) -> Vec<String> {
    job_grants(job)
        .into_iter()
        .filter(|(_, level)| level != "read" && level != "none")
        .map(|(what, level)| if what.is_empty() { level } else { what })
        .collect()
}

fn writes(name: &str, job: &Job) -> Vec<(usize, String)> {
    job_writes(job)
        .into_iter()
        .filter(|what| !WRITES.contains(&(name, job.name.as_str(), what.as_str())))
        .map(|what| {
            (
                job.line,
                format!(
                    "job `{}` may write `{what}`, which WRITES does not name (xtask/src/workflows_supply.rs; \
                     decision 0215)",
                    job.name
                ),
            )
        })
        .collect()
}

/// An action's `owner/repo/path`, without its commit.
fn action(step: &JobStep) -> &str {
    step.uses.as_deref().and_then(|uses| uses.split('@').next()).unwrap_or_default().trim()
}

pub(super) fn keeps_the_token(step: &JobStep) -> Option<(usize, String)> {
    let drops = step.with.iter().any(|(key, value)| key == "persist-credentials" && value == "false");
    (action(step) == "actions/checkout" && !drops).then(|| {
        (
            step.line,
            "actions/checkout leaves the job's token in .git/config for every later step: set \
             `persist-credentials: false` (decision 0215)"
                .to_owned(),
        )
    })
}

fn reads_a_cache(step: &JobStep) -> Option<(usize, String)> {
    let name = action(step);
    let caches = name.to_ascii_lowercase().contains("cache")
        || (name.starts_with("actions/setup-")
            && step.with.iter().any(|(key, value)| key == "cache" && value != "false"));
    caches.then(|| {
        (
            step.line,
            format!(
                "`{name}` puts a cache into what is shipped, and any job on main can write one, tests and all: build \
                 it from nothing (decision 0215)"
            ),
        )
    })
}

/// The secrets a line reads, by name: every one of them, `toJSON(secrets)` and `secrets['X']`, under a name none has.
pub(super) fn secrets_in(line: &str) -> impl Iterator<Item = &str> {
    let all = line.contains("secrets[") || line.contains("secrets)");
    let named = line.split("secrets.").skip(1).map(|rest| {
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
        rest.get(..end).unwrap_or_default()
    });
    named.chain(all.then_some("*"))
}

/// Whether a job's body reads a secret that is one.
fn reads_a_secret(job: &Job) -> bool {
    job.body
        .lines()
        .filter(|line| !line.trim().starts_with('#'))
        .any(|line| secrets_in(line).any(|name| !PUBLIC.contains(&name)))
}

/// The first command of a step that runs what a dependency brought.
fn runs_a_dependency(step: &JobStep) -> Option<String> {
    commands(step.run.as_deref()?).into_iter().find_map(|words| {
        let mut words = words.iter().map(String::as_str).skip_while(|word| {
            matches!(*word, "sudo" | "env" | "then" | "do" | "if" | "!")
                || (word.contains('=') && !word.starts_with('-'))
        });
        let program = words.next()?.trim_start_matches(['(', '{']).rsplit('/').next()?;
        let runs = RUNS_DEPENDENCIES.contains(&program)
            || (program == "npm" && !matches!(words.next(), Some("publish" | "version" | "--version")));
        runs.then(|| program.to_owned())
    })
}

fn holds_a_key(job: &Job) -> Vec<(usize, String)> {
    let secret = reads_a_secret(job);
    if !secret && job_writes(job).is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    // A job's own keys stand behind four columns: deeper, it is a line of a script or an action's input.
    let named = job
        .body
        .lines()
        .any(|line| indent(line) == 4 && key_value(line.trim()).is_some_and(|(key, _)| key == "environment"));
    if secret && !named {
        found.push((
            job.line,
            format!(
                "job `{}` reads a secret with no `environment:`, whose settings say which branch may: keep the secret \
                 in one (decision 0215)",
                job.name
            ),
        ));
    }
    for step in &job.steps {
        let action = action(step);
        if !action.is_empty() && !action.starts_with("actions/") {
            found.push((
                step.line,
                format!(
                    "job `{}` holds a key and runs `{action}`, which is not GitHub's own: do that in a job that holds \
                     none and hand its result on (decision 0215)",
                    job.name
                ),
            ));
        }
        if let Some(program) = runs_a_dependency(step) {
            found.push((
                step.line,
                format!(
                    "job `{}` holds a key and runs `{program}`, which runs what a dependency brought: do that in a job \
                     that holds none and hand its result on (decision 0215)",
                    job.name
                ),
            ));
        }
    }
    found
}

#[cfg(test)]
#[path = "workflows_supply_tests.rs"]
mod tests;
