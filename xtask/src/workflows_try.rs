//! What a release published is installed as a person installs it, on Linux and on a Mac, by two jobs of `release.yml`.
//! They run the program that was just built, so they hold nothing. And no job waits for them, so a release goes out as
//! fast as without them.

use super::super::supply::job_grants;
use super::Job;

const SCRIPT: &str = "tools/lib/try-release.sh";
const JOBS: [&str; 2] = ["try-linux", "try-macos"];

pub(super) fn problems(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for name in JOBS {
        match jobs.iter().find(|job| job.name == name && tries(job)) {
            Some(job) => found.extend(holds(job).map(|what| {
                (job.line, format!("`{name}` runs the program that was just built, so it must have {what}"))
            })),
            None => found.push((
                1,
                format!("release.yml must have a job `{name}` that runs {SCRIPT}, or nobody has installed what is out"),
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
    job.steps
        .iter()
        .any(|step| !step.continue_on_error && step.run.as_ref().is_some_and(|run| run.contains(SCRIPT)))
}

/// What a job has that this one must not, each as what it must have instead.
fn holds(job: &Job) -> impl Iterator<Item = &'static str> {
    let says = |word: &str| {
        job.body.lines().map(str::trim).any(|line| !line.starts_with('#') && line.contains(word))
    };
    let reads = [("contents".to_owned(), "read".to_owned())];
    [
        (says("secrets") || says("github.token"), "no line that reads a secret or a token"),
        (says("environment:"), "no `environment`, whose secrets it could read"),
        (job_grants(job) != reads, "`permissions:` of its own that say `contents: read` and no more"),
    ]
    .into_iter()
    .filter_map(|(has, instead)| has.then_some(instead))
}

#[cfg(test)]
#[path = "workflows_try_tests.rs"]
mod tests;
