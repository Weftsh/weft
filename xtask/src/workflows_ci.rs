//! What CI's own workflow must keep for its required check to mean every gate passed (decisions 0208, 0215): the
//! `gates` job judges every other job; a job that may be skipped is skipped by the plan's word alone, which `gates`
//! reads too; every word it reads is one `cargo xtask plan` prints; and no run but this repository's own is taken for
//! main's.

use std::path::Path;

use super::super::unquote;
use super::downloads::own_key;
use super::{Job, JobStep};
use crate::legs;
use crate::scan::strip_hash_comments;

/// The outputs of the plan job that its own steps make, beside what `cargo xtask plan` prints.
const OF_THE_JOB: &str = "base";
/// What a leg's `env` gives as `BASE`: the commit the plan compared with.
const OF_THE_PLAN: &str = "${{ needs.plan.outputs.base }}";
/// The one script that asks GitHub for CI's runs on main.
const MAIN_RUNS: &str = "tools/lib/main-runs.sh";

pub(in super::super) fn problems(text: &str, jobs: &[Job]) -> Vec<(usize, String)> {
    let Some(gates) = jobs.iter().find(|j| j.name == "gates") else {
        return vec![(
            1,
            "ci.yml has no `gates` job: the required aggregator is missing (decision 0208)".into(),
        )];
    };
    // `own_key` ends a step at a comment set left of its keys, and what stands below it reads as not there (#2371).
    let plain = strip_hash_comments(text);
    let lines: Vec<&str> = plain.lines().collect();
    let mut found = Vec::new();
    let always =
        gates.if_condition.as_deref().is_some_and(|c| c.contains("always()") && c.contains("!cancelled()"));
    if !always {
        found.push((
            gates.line,
            "gates must set `if: always() && !cancelled()` so a skipped optional leg never skips the \
             required aggregator (decision 0208)"
                .into(),
        ));
    }
    for job in jobs.iter().filter(|j| j.name != "gates") {
        found.extend(unjudged(gates, job).map(|problem| (gates.line, problem)));
        found.extend(unplanned(gates, job));
        found.extend(unbased(job, &lines));
    }
    found.extend(unsaid(text));
    found
}

/// What `gates` does not look at of `job`.
fn unjudged(gates: &Job, job: &Job) -> impl Iterator<Item = String> {
    let name = &job.name;
    let missing = (!gates.needs.contains(name)).then(|| {
        format!(
            "gates.needs is missing `{name}`: every CI job must appear there so a new parallel leg \
             cannot bypass the required check (decision 0208)"
        )
    });
    let unread = (!gates.body.contains(&format!("needs.{name}.result"))).then(|| {
        format!(
            "gates does not check `needs.{name}.result`: every CI job's result must be judged so a \
             red parallel leg cannot stay green (decision 0208)"
        )
    });
    missing.into_iter().chain(unread)
}

/// A job skipped for a reason `gates` does not read: a skip and a plan that failed would look the same.
fn unplanned(gates: &Job, job: &Job) -> Option<(usize, String)> {
    let condition = job.if_condition.as_deref()?;
    let output =
        condition.strip_prefix("needs.plan.outputs.").and_then(|rest| rest.strip_suffix(" == 'true'"));
    match output {
        Some(output) if gates.body.contains(&format!("needs.plan.outputs.{output} ")) => None,
        Some(output) => Some((
            gates.line,
            format!(
                "gates lets `{}` be skipped and does not read `needs.plan.outputs.{output}`, which decides it: a plan \
                 that failed reads as one that had nothing to run (decision 0215)",
                job.name
            ),
        )),
        None => Some((
            job.line,
            format!(
                "`{}` runs `if: {condition}`: a leg runs always, or by one word of the plan, `if: \
                 needs.plan.outputs.<name> == 'true'`, which gates reads too (decision 0215)",
                job.name
            ),
        )),
    }
}

/// A leg that does not compare with the commit the plan compared with: it would leave gates out, or to other legs that
/// were never started for them, and be green (#1377, #2341). It does not see a `BASE` that a script sets, in its own
/// lines or through `$GITHUB_ENV`.
fn unbased(job: &Job, lines: &[&str]) -> Option<(usize, String)> {
    let mut asks = job.steps.iter().filter_map(|step| step.run.as_deref());
    let leg = asks.clone().any(|run| run.contains("cargo xtask ci"));
    // Without the plan in its `needs`, what the job reads of it is empty, and GitHub says nothing.
    let given = job.needs.iter().any(|name| name == "plan")
        && job.env.iter().any(|(key, value)| key == "BASE" && value == OF_THE_PLAN)
        && !job.steps.iter().any(|step| may_set_base(step, lines));
    let asked = asks.any(|run| run.contains("cargo xtask ci --base \"$BASE\" "));
    (leg && !(given && asked)).then(|| {
        (
            job.line,
            format!(
                "`{}` does not run its gates from the base the plan found: it needs `needs: plan`, `BASE: \
                 {OF_THE_PLAN}` in the job's own `env` and in no step's, each step's `env` with a line for each name, \
                 and `cargo xtask ci --base \"$BASE\" --leg <name>`, or it leaves gates out and is green",
                job.name
            ),
        )
    })
}

/// Whether a step's own `env`, which wins over its job's, gives `BASE`, or is written so that this cannot tell: all on
/// the line of the key, or taken from elsewhere (`<<`). `lines` are the workflow's, without comments.
fn may_set_base(step: &JobStep, lines: &[&str]) -> bool {
    let on_its_line = own_key(step, lines, "env").is_some_and(|v| !v.is_empty());
    on_its_line || step.env.iter().any(|(key, _)| matches!(unquote(key).as_str(), "BASE" | "<<"))
}

/// Every output of the plan the workflow reads that nothing sets: GitHub reads it as empty, which is no `true`.
fn unsaid(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (at, line) in (1..).zip(text.lines()) {
        for read in ["needs.plan.outputs.", "steps.want.outputs."] {
            for (start, _) in line.match_indices(read) {
                let name: String = line
                    .get(start + read.len()..)
                    .unwrap_or_default()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                let declared = text.contains(&format!("\n      {name}: ${{{{ steps."));
                let printed = name == OF_THE_JOB || legs::OUTPUTS.contains(&name.as_str());
                if !declared || !printed {
                    found.push((
                        at,
                        format!(
                            "reads `{read}{name}`, which {}: it is always empty, and what it decides never runs \
                             (decision 0215)",
                            if printed { "the plan job does not declare" } else { "`cargo xtask plan` does not print" }
                        ),
                    ));
                }
            }
        }
    }
    found
}

/// Every file but `MAIN_RUNS` that asks GitHub for the runs on main: a fork's branch called main is among them.
pub(crate) fn trusts_a_forks_run(root: &Path, files: &[String]) -> Vec<String> {
    let runs_things = |file: &&String| {
        [".github/", ".githooks/", "tools/"].iter().any(|dir| file.starts_with(dir))
            && file.as_str() != MAIN_RUNS
    };
    let mut found = Vec::new();
    for file in files.iter().filter(runs_things) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        found.extend((1..).zip(text.lines()).filter(|(_, line)| asks_for_mains_runs(line)).map(|(at, _)| {
            format!(
                "{file}:{at}: asks GitHub for the runs on `main`, which lists a pull request from any fork whose \
                 branch has that name: ask {MAIN_RUNS} (decision 0215)"
            )
        }));
    }
    found
}

fn asks_for_mains_runs(line: &str) -> bool {
    !line.trim_start().starts_with('#')
        && line.contains("branch=main")
        && (line.contains("runs?") || line.contains("/runs"))
}

#[cfg(test)]
#[path = "workflows_ci_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "workflows_shake_tests.rs"]
mod shake_tests;

#[cfg(test)]
#[path = "workflows_leg_env_tests.rs"]
mod leg_env_tests;
