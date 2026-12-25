//! What a release published is installed as a person installs it, on Linux and on a Mac, by two jobs of `release.yml`.
//! They run the program that was just built, so they hold nothing. And no job waits for them, so a release goes out as
//! fast as without them.

use super::super::supply::job_grants;
use super::Job;

const SCRIPT: &str = "tools/lib/try-release.sh";
pub(super) const JOBS: [&str; 2] = ["try-linux", "try-macos"];

pub(super) fn problems(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for name in JOBS {
        match jobs.iter().find(|job| job.name == name && tries(job)) {
            Some(job) => found.extend(holds(job).map(|what| {
                (job.line, format!("`{name}` runs the program that was just built, so it must have {what}"))
            })),
            None => found.push((
                1,
                format!(
                    "release.yml must have a job `{name}` that runs {SCRIPT} and is red when that fails (no \
                     `continue-on-error`, nothing beside the version and `--latest`), or nobody has installed what is out"
                ),
            )),
        }
    }
    for job in jobs {
        for needed in job.needs.iter().filter(|needed| JOBS.contains(&needed.as_str())) {
            found.push((
                job.line,
                format!(
                    "`{}` must not need `{needed}`: what a release publishes waits for no trial of it",
                    job.name
                ),
            ));
        }
    }
    found
}

/// Whether a step of the job runs the script, and the job is red when that fails.
fn tries(job: &Job) -> bool {
    !says(job, "continue-on-error")
        && job.steps.iter().filter_map(|step| step.run.as_deref()).any(fails_with_it)
}

/// Whether these commands run the script and end as it ends: its line is the call alone, or that behind a `case`
/// pattern, and nothing around it takes a failure for a success (`||`, `set +e`).
fn fails_with_it(run: &str) -> bool {
    let mut calls = run.lines().filter(|line| line.contains(SCRIPT)).peekable();
    calls.peek().is_some() && calls.all(is_the_call) && !run.contains("||") && !run.contains("set +e")
}

fn is_the_call(line: &str) -> bool {
    let line = line.trim().trim_end_matches(";;").trim_end();
    line.split_once(SCRIPT).is_some_and(|(before, given)| {
        (before == "bash " || before.ends_with(") bash "))
            && matches!(given, " \"$VERSION\"" | " \"$VERSION\" --latest")
    })
}

/// Whether a line of the job that is no comment holds the word.
fn says(job: &Job, word: &str) -> bool {
    job.body.lines().map(str::trim).any(|line| !line.starts_with('#') && line.contains(word))
}

/// What a job has that this one must not, each as what it must have instead.
fn holds(job: &Job) -> impl Iterator<Item = &'static str> {
    let reads = [("contents".to_owned(), "read".to_owned())];
    [
        (says(job, "secrets") || says(job, "github.token"), "no line that reads a secret or a token"),
        (says(job, "environment:"), "no `environment`, whose secrets it could read"),
        (job_grants(job) != reads, "`permissions:` of its own that say `contents: read` and no more"),
    ]
    .into_iter()
    .filter_map(|(has, instead)| has.then_some(instead))
}

#[cfg(test)]
#[path = "workflows_try_tests.rs"]
mod tests;
