//! `weft jobs` (decision 0057): queue a background job for a project's production, and list its newest jobs.
//! `--json` gives the job or the list as the API answers it.

use std::path::Path;

use serde_json::Value;
use weft_contracts::{ApiError, EnqueueJob, JobList, JobView};
use weft_domain::{Outcome, PROJECT_VARIABLE};

use crate::Done;
use crate::args::JobsCommand;
use crate::client::{Client, segment};
use crate::link;
use crate::uptime::span;

/// What `weft jobs` did: the job it queued, for which project; or a project's jobs.
#[derive(Debug)]
pub(crate) enum JobsDone {
    Queued(String, JobView),
    Listed(JobList),
}

pub(crate) fn execute(
    client: &Client,
    command: JobsCommand,
    env: &dyn Fn(&str) -> Option<String>,
    folder: &Path,
) -> Result<Done, ApiError> {
    // A production app is told its project (`WEFT_PROJECT`) as it is told its key, so it need not name it.
    let named =
        |project: Option<String>| link::project_or_linked(project.or_else(|| env(PROJECT_VARIABLE)), folder);
    let path = |project: &str| format!("/v1/projects/{}/jobs", segment(project));
    let now = crate::now_millis();
    match command {
        JobsCommand::Enqueue { project, path: job_path, payload, delay, attempts } => {
            let project = named(project)?;
            let job = EnqueueJob { path: job_path, payload: payload.map(Value::String), delay, attempts };
            let queued: JobView = client.post(&path(&project), &job)?;
            Ok(Done::Jobs(JobsDone::Queued(project, queued), now))
        }
        JobsCommand::List { project } => {
            let project = named(project)?;
            client.get(&path(&project)).map(|list| Done::Jobs(JobsDone::Listed(list), now))
        }
    }
}

pub(crate) fn json(done: &JobsDone) -> serde_json::Result<String> {
    match done {
        JobsDone::Queued(_, job) => serde_json::to_string_pretty(job),
        JobsDone::Listed(list) => serde_json::to_string_pretty(list),
    }
}

pub(crate) fn text(done: &JobsDone, now: u64) -> String {
    match done {
        JobsDone::Queued(project, job) => {
            // Its delay, as the control plane counts it: from when it was queued, not from this machine's clock.
            let when = job.due.filter(|due| *due > job.created_at).map_or_else(
                || "as soon as its server takes it".to_owned(),
                |due| format!("in {}", span(due - job.created_at)),
            );
            format!(
                "Queued {}: {project}'s production gets POST {} {when}, and again until it answers 2xx, {} at most.",
                job.id,
                job.path,
                times(job.max_attempts)
            )
        }
        JobsDone::Listed(list) if list.jobs.is_empty() => format!(
            "{} has no background jobs yet. Queue one with `weft jobs enqueue {} --path /api/...`, or from its \
             production app with the WEFT_TOKEN it is given.",
            list.project, list.project
        ),
        JobsDone::Listed(list) => table(&list.jobs, now),
    }
}

fn times(n: u32) -> String {
    if n == 1 { "once".to_owned() } else { format!("{n} times") }
}

fn size(bytes: u64) -> String {
    match bytes {
        1 => "1 byte".to_owned(),
        0..1_024 => format!("{bytes} bytes"),
        _ => format!("{} KiB", bytes.div_ceil(1_024)),
    }
}

/// `waiting, due in 2 minutes`, `delivering`, `done`, `dead`.
fn state(job: &JobView, now: u64) -> String {
    match (job.state.as_str(), job.due) {
        ("waiting", Some(due)) if due > now => format!("waiting, due in {}", span(due - now)),
        ("waiting", _) => "waiting, due now".to_owned(),
        (other, _) => other.to_owned(),
    }
}

/// How the last delivery went and when, as the domain says it: `answered 200, 3 minutes ago`,
/// `no answer: connection refused, 1 minute ago`.
fn last(job: &JobView, now: u64) -> String {
    job.last.as_ref().map_or_else(String::new, |last| {
        let outcome = last
            .status
            .map_or_else(|| Outcome::Unanswered(last.why.clone().unwrap_or_default()), Outcome::Answered);
        format!("{}, {} ago", outcome.describe(), span(now.saturating_sub(last.at)))
    })
}

fn table(jobs: &[JobView], now: u64) -> String {
    let rows: Vec<[String; 6]> = jobs
        .iter()
        .map(|job| {
            let tries = format!("{} of {}", job.attempts, job.max_attempts);
            [job.id.clone(), state(job, now), tries, size(job.size), job.path.clone(), last(job, now)]
        })
        .collect();
    let header = ["ID", "STATE", "DELIVERIES", "SIZE", "PATH", "LAST DELIVERY"].map(str::to_owned);
    let widths: Vec<usize> = (0..6)
        .map(|column| {
            std::iter::once(&header)
                .chain(&rows)
                .map(|row| row.get(column).map_or(0, String::len))
                .max()
                .unwrap_or(0)
        })
        .collect();
    std::iter::once(&header)
        .chain(&rows)
        .map(|row| {
            let cells = row.iter().zip(&widths).map(|(cell, width)| format!("{cell:<width$}"));
            cells.collect::<Vec<_>>().join("  ").trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
