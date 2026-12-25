//! A release is made by main's own workflow, from the commit its first job took (decision 0215). `check` compares that
//! commit with main (`tools/lib/release-commit.sh`), only a run on main reaches the environment with Weft's key, and no
//! job after `check` goes by the commit GitHub started the run on, which is main's newest.

use super::super::super::key_value;
use super::super::unquote;
use super::Job;

const SCRIPT: &str = "tools/lib/release-commit.sh";
const TAKEN: &str = "${{ needs.check.outputs.commit }}";
const SECRET: &str = "secrets.WEFT_RELEASE_SIGNING_KEY";
/// The one way to hand the key to a step: whatever GitHub's settings give a run on another branch, it is not handed on.
const KEY: &str = "${{ github.ref == 'refs/heads/main' && secrets.WEFT_RELEASE_SIGNING_KEY || '' }}";
/// The one way to ask for the environment that holds the key.
const ON_MAIN: &str = "${{ github.ref == 'refs/heads/main' && 'release' || 'rehearsal' }}";

pub(super) fn problems(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    if !jobs.iter().any(|job| job.name == "check" && compares(job)) {
        found.push((
            1,
            format!(
                "release.yml's `check` job must run {SCRIPT}, or a release may be of a commit main never had"
            ),
        ));
    }
    // The two that try what is out are the run's own script on the release, and `workflows_try.rs` allows them nothing.
    for job in jobs.iter().filter(|job| !super::tried::JOBS.contains(&job.name.as_str())) {
        found.extend(environments(job));
        found.extend(keys(job));
        if job.name != "check" {
            found.extend(goes_by_another_commit(job));
        }
    }
    found
}

fn compares(job: &Job) -> bool {
    job.steps
        .iter()
        .any(|step| !step.continue_on_error && step.run.as_ref().is_some_and(|run| run.contains(SCRIPT)))
}

/// The job's lines that are no comment, each with its number in the file.
fn lines(job: &Job) -> impl Iterator<Item = (usize, &str)> {
    (job.line + 1..).zip(job.body.lines().map(str::trim)).filter(|(_, line)| !line.starts_with('#'))
}

fn environments(job: &Job) -> impl Iterator<Item = (usize, String)> {
    lines(job).filter_map(|(at, line)| {
        let (_, asked) = key_value(line).filter(|(key, _)| *key == "environment")?;
        (![ON_MAIN, "rehearsal"].contains(&unquote(asked).as_str())).then(|| {
            (
                at,
                format!(
                    "`{}` must say `environment: {ON_MAIN}`: a run on any other branch, a release's included, runs that \
                     branch's own copy of this file, and gets no key (decision 0215)",
                    job.name
                ),
            )
        })
    })
}

fn keys(job: &Job) -> impl Iterator<Item = (usize, String)> {
    lines(job).filter(|(_, line)| line.contains(SECRET)).filter_map(|(at, line)| {
        let handed = key_value(line).is_some_and(|(_, value)| value == KEY);
        (!handed).then(|| {
            (
                at,
                format!("`{}` must take the key as `{KEY}`: no run on another branch is handed it", job.name),
            )
        })
    })
}

fn goes_by_another_commit(job: &Job) -> Vec<(usize, String)> {
    let mut found: Vec<_> = lines(job)
        .filter(|(_, line)| line.contains("github.sha") || line.contains("GITHUB_SHA"))
        .map(|(at, _)| {
            (
                at,
                format!(
                    "`{}` goes by the run's own commit, main's newest: the one released is `{TAKEN}`",
                    job.name
                ),
            )
        })
        .collect();
    let checkouts = job
        .steps
        .iter()
        .filter(|step| step.uses.as_ref().is_some_and(|action| action.starts_with("actions/checkout@")));
    for step in checkouts {
        if !step.with.iter().any(|(key, value)| key == "ref" && value == TAKEN) {
            found.push((
                step.line,
                format!(
                    "`{}` must check out `ref: {TAKEN}`, the commit `check` took, not main's newest",
                    job.name
                ),
            ));
        }
    }
    if lines(job).any(|(_, line)| line.contains("needs.check."))
        && !job.needs.iter().any(|job| job == "check")
    {
        found.push((
            job.line,
            format!(
                "`{}` must need `check` itself to read what it took: GitHub gives nothing for a job that is not in \
                 `needs`, and a checkout of nothing is one of main's newest",
                job.name
            ),
        ));
    }
    found
}

#[cfg(test)]
#[path = "workflows_release_commit_tests.rs"]
mod tests;
